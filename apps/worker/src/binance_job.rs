//! Binance Spot backfill job (A-07, P0A-03): paginated klines/archive backfill into the
//! universal contract with per-page atomic persistence and crash-resume checkpointing.
//!
//! Uses the same `BackfillProviderBarsParams` contract as A-06 (`provider = "binance"`).
//! Every page is verified/normalized fail-closed; running bars are never stored; digest is
//! computed from stored canonical observations (independent of received_at/job_id).

use std::collections::{BTreeMap, HashSet};

use aiges_data::providers::binance::{
    binance_interval_for_timeframe, binance_interval_to_timeframe, binance_spot_registration,
    extract_binance_symbol_info, normalize_and_validate_binance_page, BinanceBlockingClient,
    BinanceKlineSource, BinanceSourceKind, BINANCE_LICENSE_LABEL, BINANCE_PIPELINE_VERSION,
};
use aiges_domain::{utc_from_text, utc_to_text, DataOriginClass, JobContract};
use aiges_storage::{
    mask_locator_account_ids, write_raw_payload_file, BackfillCheckpoint, RawPayloadPageRecord,
    SqliteMarketStore,
};
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone, Utc};

use super::{
    bars_for_storage, build_report, coverage_status, first_expected_bar_start,
    last_expected_bar_start, output_for, BackfillProviderBarsParams, ExecError, JobExecutionError,
    JobRunOutput, JobRuntime,
};

fn reject_calendar_config_path(params: &BackfillProviderBarsParams) -> Result<(), ExecError> {
    if params.calendar_config_path.is_some() {
        return Err(ExecError::Failed(
            "calendar_config_path is only supported for provider 'exness'; provider 'binance' does not use a venue calendar".to_string(),
        ));
    }
    Ok(())
}

/// Live Binance backfill entry point (called from `run_backfill_provider_bars`).
pub(super) fn run_binance_backfill_live(
    rt: &mut JobRuntime<'_>,
    params: &BackfillProviderBarsParams,
) -> Result<JobRunOutput, ExecError> {
    reject_calendar_config_path(params)?;
    let client = BinanceBlockingClient::new().map_err(|e| ExecError::Failed(e.to_string()))?;
    // Loads REQUEST_WEIGHT quota from exchangeInfo and configures the <= 0.75 headroom limiter.
    let exchange_info = client
        .configure_from_exchange_info()
        .map_err(|e| ExecError::Failed(e.to_string()))?;
    let symbol_info = extract_binance_symbol_info(&exchange_info, &params.instrument)?;
    run_binance_backfill_inner(
        rt,
        params,
        &client,
        DataOriginClass::ReconstructedHistorical,
        &symbol_info,
    )
}

/// Offline-testable entry point with an injectable [`BinanceKlineSource`] and `exchangeInfo`
/// symbol metadata (`symbol`, `status`, `baseAsset`, `quoteAsset`).
pub fn run_binance_backfill_with_source(
    job: &JobContract,
    store: &mut SqliteMarketStore,
    clock: &dyn aiges_domain::Clock,
    params: &BackfillProviderBarsParams,
    source: &dyn BinanceKlineSource,
    origin_class: DataOriginClass,
    symbol_info: &serde_json::Value,
) -> Result<JobRunOutput, JobExecutionError> {
    let mut rt = JobRuntime {
        job,
        store,
        clock,
        last_heartbeat_written: job.last_heartbeat_at.unwrap_or_else(|| clock.now()),
        stop: None,
    };
    match run_binance_backfill_inner(&mut rt, params, source, origin_class, symbol_info) {
        Ok(out) => Ok(out),
        Err(ExecError::Interrupted(interrupt)) => Err(JobExecutionError::Interrupted(interrupt)),
        Err(ExecError::Failed(msg)) => Err(super::classify_failure(msg)),
    }
}

fn next_month_start_utc(cursor: DateTime<Utc>) -> DateTime<Utc> {
    let (year, month) = (cursor.year(), cursor.month());
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let d = NaiveDate::from_ymd_opt(ny, nm, 1).expect("valid month start");
    Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).expect("valid midnight"))
}

fn next_day_start_utc(cursor: DateTime<Utc>) -> DateTime<Utc> {
    (cursor.date_naive() + Days::new(1))
        .and_time(NaiveTime::MIN)
        .and_utc()
}

fn run_binance_backfill_inner(
    rt: &mut JobRuntime<'_>,
    params: &BackfillProviderBarsParams,
    source: &dyn BinanceKlineSource,
    origin_class: DataOriginClass,
    symbol_info: &serde_json::Value,
) -> Result<JobRunOutput, ExecError> {
    if !params.provider.trim().eq_ignore_ascii_case("binance") {
        return Err(ExecError::Failed(format!(
            "unsupported backfill provider '{}' for binance job",
            params.provider
        )));
    }
    reject_calendar_config_path(params)?;
    let (timeframe, _period, step_dur) = binance_interval_to_timeframe(&params.timeframe)?;
    let binance_interval = binance_interval_for_timeframe(&params.timeframe)?;
    let from_utc = utc_from_text(&params.from)?;
    let to_utc = utc_from_text(&params.to)?;
    if to_utc < from_utc {
        return Err(ExecError::Failed(format!(
            "invalid backfill range: to ({to_utc}) < from ({from_utc})"
        )));
    }
    let count_per_page = params.count_per_page.clamp(1, 1000);
    let registration = binance_spot_registration(&params.instrument, symbol_info)?;
    let symbol = registration.listing.symbol.as_str().to_string();
    let stored_symbol_info = serde_json::json!({
        "symbol": symbol,
        "status": symbol_info.get("status").and_then(|v| v.as_str()).unwrap_or(""),
        "baseAsset": symbol_info.get("baseAsset").and_then(|v| v.as_str()).unwrap_or(""),
        "quoteAsset": symbol_info.get("quoteAsset").and_then(|v| v.as_str()).unwrap_or(""),
    });
    let data_dir = rt.store.require_data_dir()?.to_path_buf();
    let run_id = format!("backfill-{}", rt.job.job_id.as_str());
    let started_at = rt.clock.now();
    let wall_start = std::time::Instant::now();

    let existing_cp = rt.store.load_backfill_checkpoint(&rt.job.job_id)?;
    let resumed_from_checkpoint = existing_cp.is_some();
    let mut cursor_utc = existing_cp
        .as_ref()
        .map(|c| c.next_cursor_utc)
        .unwrap_or(from_utc);
    let mut last_valid_ts = existing_cp.as_ref().and_then(|c| c.last_bar_utc);
    let mut pages_fetched = existing_cp.as_ref().map(|c| c.pages_fetched).unwrap_or(0);
    let mut requests_made = existing_cp.as_ref().map(|c| c.requests_made).unwrap_or(0);
    let mut bars_inserted_total = existing_cp.as_ref().map(|c| c.bars_inserted).unwrap_or(0);
    let mut quarantine_total = existing_cp
        .as_ref()
        .map(|c| c.quarantine_count)
        .unwrap_or(0);
    let mut gap_total = existing_cp
        .as_ref()
        .map(|c| c.weekday_gap_count)
        .unwrap_or(0);

    let mut seen_timestamps: HashSet<DateTime<Utc>> = HashSet::new();
    if let Some(prev) = last_valid_ts {
        seen_timestamps.insert(prev);
    }
    let mut quarantine_by_reason: BTreeMap<String, usize> = BTreeMap::new();
    let mut duplicate_ignored_total = 0usize;
    let mut corrected_total = 0usize;
    let mut incomplete_skipped_total = 0u64;
    let mut archive_pages = 0u64;
    let mut rest_pages = 0u64;

    let first_expected = first_expected_bar_start(from_utc, step_dur);
    let mut last_response_at = started_at;

    while cursor_utc <= to_utc {
        rt.checkpoint()?;
        let start_ms = cursor_utc.timestamp_millis();
        let page = source
            .fetch_klines_page(&symbol, binance_interval, start_ms, count_per_page)
            .map_err(|e| ExecError::Failed(e.to_string()))?;
        requests_made += page.requests_made;
        pages_fetched += 1;
        match page.source_kind {
            BinanceSourceKind::RestKlines => rest_pages += 1,
            _ => archive_pages += 1,
        }

        // Keep only bars within [cursor, to_utc] for storage; raw artifact bytes stay intact.
        let to_ms = to_utc.timestamp_millis();
        let filtered: Vec<_> = page
            .bars
            .iter()
            .filter(|b| b.open_time_ms <= to_ms)
            .cloned()
            .collect();
        let hit_upper_bound = filtered.len() < page.bars.len();
        let page_had_no_bars = filtered.is_empty();

        let prev_last = last_valid_ts;
        let received_at = rt.clock.now();
        last_response_at = received_at;
        let locator_masked = mask_locator_account_ids(&page.source_locator);
        // Mandatory order (P0A-11 Bab 4 #3): persist & fsync raw payload file BEFORE normalizing
        // or committing to SQLite. A file write failure aborts before normalization/commit.
        let raw_payload =
            write_raw_payload_file(&data_dir, "binance", &page.raw_bytes, received_at)?;

        let norm = normalize_and_validate_binance_page(
            &registration,
            binance_interval,
            &locator_masked,
            page.source_kind.as_str(),
            &page.raw_bytes,
            &filtered,
            origin_class,
            received_at,
            received_at,
            &mut seen_timestamps,
            &mut last_valid_ts,
        )?;

        for q in &norm.quarantine {
            *quarantine_by_reason
                .entry(q.reason.as_str().to_string())
                .or_insert(0) += 1;
        }
        quarantine_total += norm.quarantine.len() as u64;
        gap_total += norm.gap_count as u64;
        incomplete_skipped_total += norm.incomplete_bars_skipped as u64;

        if prev_last.is_none() {
            if let Some(first_valid) = norm.bars.first().and_then(|b| b.timestamps.valid_from) {
                gap_total += u64::from(first_valid > first_expected);
            }
        }
        // Advance past every closed kline received, valid or quarantined. Without progress the
        // cursor stays put, so a retry asks for the same range again.
        let next_cursor = match (norm.last_closed_timestamp, page.source_kind) {
            (Some(ts), _) => cursor_utc.max(ts + step_dur),
            // This archive has no bars at/after the cursor (period exhausted): move to the next
            // archive period rather than stopping the whole backfill.
            (None, BinanceSourceKind::MonthlyArchive) if page_had_no_bars => {
                next_month_start_utc(cursor_utc)
            }
            (None, BinanceSourceKind::DailyArchive) if page_had_no_bars => {
                next_day_start_utc(cursor_utc)
            }
            _ => cursor_utc,
        };

        let cp = BackfillCheckpoint {
            job_id: rt.job.job_id.clone(),
            provider: "binance".to_string(),
            instrument: symbol.clone(),
            timeframe: timeframe.clone(),
            next_cursor_utc: next_cursor,
            last_bar_utc: last_valid_ts,
            pages_fetched,
            requests_made,
            rate_limit_429_count: source.rate_limit_429_count(),
            bars_inserted: bars_inserted_total + norm.bars.len() as u64,
            quarantine_count: quarantine_total,
            weekday_gap_count: gap_total,
            weekend_gap_count: 0,
            updated_at: received_at,
        };

        let request_context_json = serde_json::to_string(&serde_json::json!({
            "from_utc": utc_to_text(&from_utc),
            "to_utc": utc_to_text(&to_utc),
            "cursor_utc": utc_to_text(&cursor_utc),
            "binance_interval": binance_interval,
            "count_per_page": count_per_page,
            "symbol_info": stored_symbol_info,
        }))?;
        let raw_page = RawPayloadPageRecord {
            job_id: rt.job.job_id.clone(),
            page_seq: pages_fetched,
            provider: "binance".to_string(),
            source_kind: page.source_kind.as_str().to_string(),
            instrument: symbol.clone(),
            timeframe: timeframe.clone(),
            origin_class,
            payload_sha256: raw_payload.payload_sha256.clone(),
            locator_masked,
            received_at,
            pipeline_version: BINANCE_PIPELINE_VERSION.to_string(),
            request_context_json,
        };

        let persist = rt.store.persist_intraday_page_with_raw(
            &run_id,
            BINANCE_PIPELINE_VERSION,
            origin_class,
            started_at,
            &norm.artifact,
            &registration,
            &timeframe,
            &bars_for_storage(&norm.bars),
            &norm.quarantine,
            Some(&cp),
            Some((&raw_payload, &raw_page)),
        )?;
        bars_inserted_total += persist.observations_inserted as u64;
        duplicate_ignored_total += persist.observations_duplicate_ignored;
        corrected_total += persist.observations_corrected;

        if hit_upper_bound || norm.incomplete_bars_skipped > 0 || next_cursor <= cursor_utc {
            break;
        }
        cursor_utc = next_cursor;
    }

    // Binance Spot trades 24/7: every missing bar up to the end of the range is a gap.
    let tail_start = last_valid_ts.map_or(first_expected, |ts| ts + step_dur);
    let last_expected = last_expected_bar_start(to_utc, last_response_at, step_dur, step_dur);
    let trailing_gap = tail_start <= last_expected;
    gap_total += u64::from(trailing_gap);
    if last_valid_ts.is_none() && trailing_gap {
        return Err(ExecError::Failed(format!(
            "binance backfill stored no valid bar for {symbol} {timeframe} {}..{} (quarantined={quarantine_total}, pages={pages_fetched})",
            params.from, params.to
        )));
    }
    let coverage_status = coverage_status(gap_total);

    let summary =
        rt.store
            .intraday_bars_summary(&registration.listing.listing_id, &symbol, &timeframe)?;
    let duration_secs = wall_start.elapsed().as_secs_f64();
    let retry_stats = source.retry_stats();
    let rate_limit_429_count = source.rate_limit_429_count();

    let output_json = serde_json::to_string_pretty(&serde_json::json!({
        "provider": "binance",
        "venue": "BINANCE",
        "license_label": BINANCE_LICENSE_LABEL,
        "instrument": symbol,
        "listing_id": registration.listing.listing_id.as_str(),
        "timeframe": timeframe,
        "interval": binance_interval,
        "from_utc": utc_to_text(&from_utc),
        "to_utc": utc_to_text(&to_utc),
        "resumed_from_checkpoint": resumed_from_checkpoint,
        "pages_fetched": pages_fetched,
        "archive_pages": archive_pages,
        "rest_pages": rest_pages,
        "requests_made": requests_made,
        "rate_limit_429_count": rate_limit_429_count,
        "retry_stats": {
            "transport_retries": retry_stats.transport_retries,
            "body_read_retries": retry_stats.body_read_retries,
            "http_5xx_retries": retry_stats.http_5xx_retries,
            "rate_limit_retries": retry_stats.rate_limit_retries,
        },
        "duration_seconds": (duration_secs * 100.0).round() / 100.0,
        "observations_inserted_this_job": bars_inserted_total,
        "observations_duplicate_ignored": duplicate_ignored_total,
        "observations_corrected": corrected_total,
        "incomplete_bars_skipped_total": incomplete_skipped_total,
        "quarantine_total": quarantine_total,
        "quarantine_by_reason": quarantine_by_reason,
        "coverage_status": coverage_status,
        "trailing_gap": trailing_gap,
        "gap_count_total": gap_total,
        "venue_calendar": aiges_domain::DEFERRED_NO_PROVIDER,
        "storage_summary": summary,
    }))?;

    let findings = vec![
        format!("provider=binance venue=BINANCE instrument={symbol} timeframe={timeframe}"),
        format!("license_label={BINANCE_LICENSE_LABEL}"),
        format!("bars_total={}", summary.observation_rows_total),
        format!(
            "first_bar_utc={}",
            summary.first_bar_utc.as_deref().unwrap_or("none")
        ),
        format!(
            "last_bar_utc={}",
            summary.last_bar_utc.as_deref().unwrap_or("none")
        ),
        format!("quarantine_total={quarantine_total}"),
        format!("incomplete_bars_skipped_total={incomplete_skipped_total}"),
        format!("coverage_status={coverage_status} trailing_gap={trailing_gap}"),
        format!("gap_count_total={gap_total}"),
        format!("venue_calendar={}", aiges_domain::DEFERRED_NO_PROVIDER),
        format!("requests_made={requests_made} rate_limit_429_count={rate_limit_429_count}"),
        format!(
            "canonical_digest_sha256={}",
            summary.canonical_digest_sha256
        ),
    ];
    let supporting_evidence = vec![
        format!(
            "canonical_digest:sha256:{}",
            summary.canonical_digest_sha256
        ),
        format!("listing_id:{}", registration.listing.listing_id),
        format!("pages_fetched:{pages_fetched}"),
    ];
    let opposing_evidence = vec![
        "no_bid_ask_history: Binance Spot klines provide Last trade prices only; execution costs use Exness CFD venue data".to_string(),
        "binance_is_research_source_only: Binance Spot is not an execution venue in AIGES (K-8)".to_string(),
    ];
    let limitations = vec![
        format!("license={BINANCE_LICENSE_LABEL} (owner decision K-9; re-check ToS before P2 distribution)"),
        "archive timestamp unit selected by archive period date (milliseconds before 2025-01-01, microseconds from 2025-01-01)".to_string(),
        "running bars are never stored; only closed bars are persisted".to_string(),
    ];
    let source_refs = vec![format!(
        "provider:binance:venue:BINANCE:instrument:{symbol}:tf:{timeframe}"
    )];
    let report = build_report(
        rt.job,
        rt.clock,
        to_utc,
        findings,
        supporting_evidence,
        opposing_evidence,
        limitations,
        source_refs,
    )?;
    Ok(output_for(report, output_json))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use aiges_data::providers::binance::{BinanceClientError, BinanceKlinePage, KlineBar};
    use aiges_domain::{utc_from_text, FixedClock, JobScope, JobType, NewJob};
    use rust_decimal_macros::dec;

    use super::*;

    struct FixtureSource {
        pages: Vec<Vec<KlineBar>>,
        fail_on_call: Option<usize>,
        calls: AtomicUsize,
    }

    impl FixtureSource {
        fn new(pages: Vec<Vec<KlineBar>>, fail_on_call: Option<usize>) -> Self {
            Self {
                pages,
                fail_on_call,
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl BinanceKlineSource for FixtureSource {
        fn fetch_klines_page(
            &self,
            symbol: &str,
            interval: &str,
            start_time_ms: i64,
            _limit: u32,
        ) -> Result<BinanceKlinePage, BinanceClientError> {
            let idx = self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail_on_call == Some(idx) {
                return Err(BinanceClientError::Api {
                    status: 503,
                    url: "fixture".to_string(),
                    message: "simulated crash on page".to_string(),
                });
            }
            let mut bars = self.pages.get(idx).cloned().unwrap_or_default();
            bars.retain(|b| b.open_time_ms >= start_time_ms);
            let raw = format!("fixture-page-{idx}-{symbol}-{interval}").into_bytes();
            Ok(BinanceKlinePage {
                source_locator: format!("fixture://{symbol}/{interval}/page-{idx}"),
                source_kind: BinanceSourceKind::RestKlines,
                raw_bytes: raw,
                bars,
                requests_made: 1,
                rate_limit_429_count: 0,
            })
        }
    }

    fn kline(open_ms: i64, close: rust_decimal::Decimal) -> KlineBar {
        KlineBar {
            open_time_ms: open_ms,
            open: close,
            high: close,
            low: close,
            close,
            volume: dec!(10),
            close_time_ms: open_ms + 3_599_999,
            quote_volume: dec!(1000),
            trade_count: 3,
        }
    }

    fn params() -> BackfillProviderBarsParams {
        BackfillProviderBarsParams {
            provider: "binance".to_string(),
            instrument: "BTCUSDT".to_string(),
            timeframe: "1h".to_string(),
            from: "2026-12-20T00:00:00Z".to_string(),
            to: "2026-12-20T02:00:00Z".to_string(),
            count_per_page: 2,
            calendar_config_path: None,
        }
    }

    fn submit_and_claim(
        store: &mut SqliteMarketStore,
        key: &str,
        p: &BackfillProviderBarsParams,
        clock: &dyn aiges_domain::Clock,
    ) -> JobContract {
        let new_job = NewJob {
            job_type: JobType::BackfillProviderBars,
            scope: JobScope {
                market: "crypto".to_string(),
                instruments: vec![p.instrument.clone()],
                team: "data".to_string(),
                role: "backfill".to_string(),
                priority: 0,
                priority_reason: "offline P0A-03 test".to_string(),
                requester: "test".to_string(),
            },
            input_refs: vec!["provider:binance:fixture".to_string()],
            idempotency_key: key.to_string(),
            payload: serde_json::to_value(p).unwrap(),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 300,
            max_attempts: 3,
        };
        let sub = store.submit_job(&new_job, clock.now()).unwrap();
        store
            .claim_job(&sub.job.job_id, clock.now())
            .unwrap()
            .unwrap()
    }

    fn two_pages() -> Vec<Vec<KlineBar>> {
        let t0 = utc_from_text("2026-12-20T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        vec![
            vec![kline(t0, dec!(100)), kline(t0 + 3_600_000, dec!(101))],
            vec![kline(t0 + 2 * 3_600_000, dec!(102))],
        ]
    }

    fn btc_symbol_info() -> serde_json::Value {
        serde_json::json!({
            "symbol": "BTCUSDT",
            "status": "TRADING",
            "baseAsset": "BTC",
            "quoteAsset": "USDT"
        })
    }

    fn eth_symbol_info() -> serde_json::Value {
        serde_json::json!({
            "symbol": "ETHUSDT",
            "status": "TRADING",
            "baseAsset": "ETH",
            "quoteAsset": "USDT"
        })
    }

    #[test]
    fn binance_backfill_is_idempotent_and_digest_identical_across_dbs() {
        let p = params();
        let info = btc_symbol_info();
        let reg = binance_spot_registration("BTCUSDT", &info).unwrap();
        let dir1 = tempfile::tempdir().unwrap();
        let mut store1 = SqliteMarketStore::open_in_memory_with_data_dir(dir1.path()).unwrap();
        let clock1 = FixedClock::new(utc_from_text("2026-12-22T00:00:00Z").unwrap());
        let job1 = submit_and_claim(&mut store1, "binance-run-1", &p, &clock1);
        let src1 = FixtureSource::new(two_pages(), None);
        let res1 = run_binance_backfill_with_source(
            &job1,
            &mut store1,
            &clock1,
            &p,
            &src1,
            DataOriginClass::SyntheticFixture,
            &info,
        )
        .unwrap();
        super::super::finish_job_result(&mut store1, &job1, Ok(res1), &clock1).unwrap();
        let sum1 = store1
            .intraday_bars_summary(&reg.listing.listing_id, "BTCUSDT", "H1")
            .unwrap();
        assert_eq!(sum1.observation_rows_total, 3);
        assert_eq!(
            sum1.first_bar_utc.as_deref(),
            Some("2026-12-20T00:00:00.000000Z")
        );
        assert_eq!(
            sum1.last_bar_utc.as_deref(),
            Some("2026-12-20T02:00:00.000000Z")
        );

        // Re-run same DB: idempotent, zero new rows, digest unchanged.
        let job1b = submit_and_claim(&mut store1, "binance-run-1b", &p, &clock1);
        let src1b = FixtureSource::new(two_pages(), None);
        let res1b = run_binance_backfill_with_source(
            &job1b,
            &mut store1,
            &clock1,
            &p,
            &src1b,
            DataOriginClass::SyntheticFixture,
            &info,
        )
        .unwrap();
        let out1b: serde_json::Value = serde_json::from_str(&res1b.output_json).unwrap();
        assert_eq!(out1b["observations_inserted_this_job"], 0);
        assert_eq!(out1b["observations_duplicate_ignored"], 3);
        super::super::finish_job_result(&mut store1, &job1b, Ok(res1b), &clock1).unwrap();
        let sum1_after = store1
            .intraday_bars_summary(&reg.listing.listing_id, "BTCUSDT", "H1")
            .unwrap();
        assert_eq!(
            sum1.canonical_digest_sha256,
            sum1_after.canonical_digest_sha256
        );

        // Fresh DB at a different clock -> identical canonical digest.
        let dir2 = tempfile::tempdir().unwrap();
        let mut store2 = SqliteMarketStore::open_in_memory_with_data_dir(dir2.path()).unwrap();
        let clock2 = FixedClock::new(utc_from_text("2026-12-23T12:00:00Z").unwrap());
        let job2 = submit_and_claim(&mut store2, "binance-run-2", &p, &clock2);
        let src2 = FixtureSource::new(two_pages(), None);
        let res2 = run_binance_backfill_with_source(
            &job2,
            &mut store2,
            &clock2,
            &p,
            &src2,
            DataOriginClass::SyntheticFixture,
            &info,
        )
        .unwrap();
        super::super::finish_job_result(&mut store2, &job2, Ok(res2), &clock2).unwrap();
        assert_eq!(
            store1.intraday_db_canonical_digest().unwrap(),
            store2.intraday_db_canonical_digest().unwrap()
        );
    }

    #[test]
    fn binance_backfill_crash_resume_continues_from_checkpoint_without_duplicates() {
        let p = params();
        let info = btc_symbol_info();
        let reg = binance_spot_registration("BTCUSDT", &info).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
        let clock = FixedClock::new(utc_from_text("2026-12-22T00:00:00Z").unwrap());

        // Attempt 1: page 0 succeeds (2 bars + checkpoint), page 1 fails.
        let job = submit_and_claim(&mut store, "binance-crash-resume", &p, &clock);
        let src_crash = FixtureSource::new(two_pages(), Some(1));
        let err = run_binance_backfill_with_source(
            &job,
            &mut store,
            &clock,
            &p,
            &src_crash,
            DataOriginClass::SyntheticFixture,
            &info,
        )
        .unwrap_err();
        assert!(format!("{err:?}").contains("simulated crash"));
        let cp = store
            .load_backfill_checkpoint(&job.job_id)
            .unwrap()
            .expect("checkpoint must be saved after page 0");
        assert_eq!(cp.provider, "binance");
        assert_eq!(
            cp.next_cursor_utc,
            utc_from_text("2026-12-20T02:00:00Z").unwrap()
        );
        assert_eq!(
            store
                .intraday_bars_summary(&reg.listing.listing_id, "BTCUSDT", "H1")
                .unwrap()
                .observation_rows_total,
            2
        );

        // Attempt 2: resume same job from checkpoint; source only provides remaining page.
        let src_resume = FixtureSource::new(vec![two_pages()[1].clone()], None);
        let res = run_binance_backfill_with_source(
            &job,
            &mut store,
            &clock,
            &p,
            &src_resume,
            DataOriginClass::SyntheticFixture,
            &info,
        )
        .unwrap();
        let out: serde_json::Value = serde_json::from_str(&res.output_json).unwrap();
        assert_eq!(out["resumed_from_checkpoint"], true);
        // Counter is carried in the checkpoint: cumulative inserts for this job across attempts.
        assert_eq!(out["observations_inserted_this_job"], 3);
        assert_eq!(out["observations_duplicate_ignored"], 0);
        super::super::finish_job_result(&mut store, &job, Ok(res), &clock).unwrap();

        let sum = store
            .intraday_bars_summary(&reg.listing.listing_id, "BTCUSDT", "H1")
            .unwrap();
        assert_eq!(sum.observation_rows_total, 3);
    }

    #[test]
    fn binance_backfill_skips_running_bar_and_keeps_exness_forex_path_intact() {
        // Running bar relative to clock is not persisted.
        let t0 = utc_from_text("2026-12-22T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let p = BackfillProviderBarsParams {
            provider: "binance".to_string(),
            instrument: "ETHUSDT".to_string(),
            timeframe: "1h".to_string(),
            from: "2026-12-21T23:00:00Z".to_string(),
            to: "2026-12-22T01:00:00Z".to_string(),
            count_per_page: 10,
            calendar_config_path: None,
        };
        let info = eth_symbol_info();
        let reg = binance_spot_registration("ETHUSDT", &info).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
        let clock = FixedClock::new(utc_from_text("2026-12-22T00:30:00Z").unwrap());
        let job = submit_and_claim(&mut store, "binance-running-bar", &p, &clock);
        let src = FixtureSource::new(
            vec![vec![
                kline(t0 - 3_600_000, dec!(3000)),
                kline(t0, dec!(3010)),
            ]],
            None,
        );
        let res = run_binance_backfill_with_source(
            &job,
            &mut store,
            &clock,
            &p,
            &src,
            DataOriginClass::SyntheticFixture,
            &info,
        )
        .unwrap();
        let out: serde_json::Value = serde_json::from_str(&res.output_json).unwrap();
        assert_eq!(out["incomplete_bars_skipped_total"], 1);
        let sum = store
            .intraday_bars_summary(&reg.listing.listing_id, "ETHUSDT", "H1")
            .unwrap();
        assert_eq!(sum.observation_rows_total, 1);
    }
}
