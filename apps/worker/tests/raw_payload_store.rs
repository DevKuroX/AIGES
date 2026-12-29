//! P0A-11 (A-07, AUD-P0-DATA-12) integration tests:
//! - Criterion 1: decompressed payload bytes match DB `sha256_hex` for Exness + Binance (JSON & ZIP)
//! - Criterion 2: rebuilt DB has identical canonical digest (`aiges-worker rebuild-from-raw`)
//! - Criterion 3: crash between file write and DB commit resumes without duplicates or dangling refs
//! - Criterion 4: single-byte file corruption or missing file fails rebuild and names the page
//! - Criterion 5: dummy account ID never appears unmasked in DB or raw file names
//! - Bab 4 #1: in-memory DB without explicit `data_dir` fails closed on backfill

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use aiges_data::providers::binance::{
    binance_spot_listing_id, parse_archive_kline_csv_line, parse_rest_kline_array,
    BinanceClientError, BinanceKlinePage, BinanceKlineSource, BinanceSourceKind, TimestampUnit,
};
use aiges_data::providers::exness::{
    exness_listing_id, exness_registration_from_condition, normalize_and_validate_exness_page,
    ExnessBarConditions, ExnessCandlePage, ExnessCandleSource, ExnessClientError,
};
use aiges_domain::{
    utc_from_text, Clock, DataOriginClass, DataQuality, FixedClock, JobScope, JobType, NewJob,
};
use aiges_storage::{
    encode_single_entry_zip_deflate, read_and_verify_raw_payload, sha256_hex_bytes,
    write_raw_payload_file, SqliteMarketStore,
};
use aiges_worker::runner::binance_job::run_binance_backfill_with_source;
use aiges_worker::runner::{
    finish_job_result, run_backfill_with_source, BackfillProviderBarsParams,
};
use serde_json::{json, Value};

fn eur_cond() -> Value {
    json!({
        "point_digits": 5,
        "category": "Majors",
        "base_currency": "EUR",
        "quote_currency": "USD"
    })
}

fn binance_info(symbol: &str, base: &str, quote: &str) -> Value {
    json!({
        "symbol": symbol,
        "status": "TRADING",
        "baseAsset": base,
        "quoteAsset": quote
    })
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn submit_and_claim(
    store: &mut SqliteMarketStore,
    key: &str,
    params: &BackfillProviderBarsParams,
    clock: &dyn Clock,
) -> aiges_domain::JobContract {
    let new_job = NewJob {
        job_type: JobType::BackfillProviderBars,
        scope: JobScope {
            market: if params.provider == "binance" {
                "crypto".to_string()
            } else {
                "forex".to_string()
            },
            instruments: vec![params.instrument.clone()],
            team: "research".to_string(),
            role: "backfill".to_string(),
            priority: 0,
            priority_reason: "P0A-11 integration test".to_string(),
            requester: "test".to_string(),
        },
        input_refs: vec![format!("provider:{}:fixture", params.provider)],
        idempotency_key: key.to_string(),
        payload: serde_json::to_value(params).unwrap(),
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

struct MultiPageExness {
    pages: Vec<Value>,
    account_id: String,
    fail_on_call: Option<usize>,
    calls: AtomicUsize,
}

impl MultiPageExness {
    fn new(pages: Vec<Value>, account_id: &str, fail_on_call: Option<usize>) -> Self {
        Self {
            pages,
            account_id: account_id.to_string(),
            fail_on_call,
            calls: AtomicUsize::new(0),
        }
    }
}

impl ExnessCandleSource for MultiPageExness {
    fn fetch_candles_page(
        &self,
        instrument: &str,
        timeframe: &str,
        from_iso_z: &str,
        count: u32,
    ) -> Result<ExnessCandlePage, ExnessClientError> {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_on_call == Some(idx) {
            return Err(ExnessClientError::Api {
                status: 503,
                endpoint: "getCandleHistory".to_string(),
                message: "simulated crash on page".to_string(),
            });
        }
        let body = self
            .pages
            .get(idx)
            .cloned()
            .unwrap_or_else(|| json!({ "candles": [] }));
        let raw_bytes = serde_json::to_vec(&body).unwrap();
        Ok(ExnessCandlePage {
            path_and_query: format!(
                "/v1/market-data/accounts/{}/candles?instrument={instrument}&timeframe={timeframe}&from={from_iso_z}&count={count}&price_type=both",
                self.account_id
            ),
            raw_bytes,
            json: body,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

struct ScriptedBinanceSource {
    pages: Vec<BinanceKlinePage>,
    calls: AtomicUsize,
}

impl ScriptedBinanceSource {
    fn new(pages: Vec<BinanceKlinePage>) -> Self {
        Self {
            pages,
            calls: AtomicUsize::new(0),
        }
    }
}

impl BinanceKlineSource for ScriptedBinanceSource {
    fn fetch_klines_page(
        &self,
        _symbol: &str,
        _interval: &str,
        _start_time_ms: i64,
        _limit: u32,
    ) -> Result<BinanceKlinePage, BinanceClientError> {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.pages.get(idx).cloned().unwrap_or(BinanceKlinePage {
            source_locator: "https://api.binance.com/api/v3/klines?empty=1".to_string(),
            source_kind: BinanceSourceKind::RestKlines,
            raw_bytes: b"[]".to_vec(),
            bars: vec![],
            requests_made: 1,
            rate_limit_429_count: 0,
        }))
    }
}

fn rest_kline_json(open_ms: i64, close_price: &str) -> Value {
    json!([
        open_ms,
        close_price,
        close_price,
        close_price,
        close_price,
        "10.5",
        open_ms + 3_599_999,
        "1050.0",
        12,
        "5.0",
        "500.0",
        "0"
    ])
}

fn build_rest_page(locator: &str, items: Vec<Value>) -> BinanceKlinePage {
    let arr = Value::Array(items.clone());
    let raw_bytes = serde_json::to_vec(&arr).unwrap();
    let bars = items
        .iter()
        .map(|v| parse_rest_kline_array(v).unwrap())
        .collect();
    BinanceKlinePage {
        source_locator: locator.to_string(),
        source_kind: BinanceSourceKind::RestKlines,
        raw_bytes,
        bars,
        requests_made: 1,
        rate_limit_429_count: 0,
    }
}

fn build_zip_page(
    locator: &str,
    kind: BinanceSourceKind,
    csv_filename: &str,
    rows: &[(i64, &str)],
    unit: TimestampUnit,
) -> BinanceKlinePage {
    let mut csv = String::new();
    let mut bars = Vec::new();
    for (open_ms, price) in rows {
        let (o_raw, c_raw) = match unit {
            TimestampUnit::Milliseconds => (*open_ms, *open_ms + 3_599_999),
            TimestampUnit::Microseconds => (*open_ms * 1000, (*open_ms + 3_599_999) * 1000),
        };
        let line =
            format!("{o_raw},{price},{price},{price},{price},12.5,{c_raw},1250.0,15,6,600,0");
        bars.push(parse_archive_kline_csv_line(&line, unit).unwrap());
        csv.push_str(&line);
        csv.push('\n');
    }
    let raw_bytes = encode_single_entry_zip_deflate(csv_filename, csv.as_bytes());
    BinanceKlinePage {
        source_locator: locator.to_string(),
        source_kind: kind,
        raw_bytes,
        bars,
        requests_made: 1,
        rate_limit_429_count: 0,
    }
}

fn collect_all_paths(root: &Path, out: &mut Vec<String>) {
    if !root.exists() {
        return;
    }
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        out.push(path.to_string_lossy().into_owned());
        if path.is_dir() {
            collect_all_paths(&path, out);
        }
    }
}

/// Criteria 1 & 2 (also catches M3): Exness JSON + Binance REST JSON + Binance Monthly/Daily ZIP
/// all store verified gzip raw payloads whose decompressed SHA-256 equals DB records, and
/// `aiges-worker rebuild-from-raw` builds a fresh DB with an identical canonical digest using the
/// original `received_at` (running bars skipped at original `received_at` remain skipped on rebuild).
#[test]
fn exness_and_binance_json_and_zip_raw_payloads_verify_sha256_and_rebuild_identically() {
    let src_dir = tempfile::tempdir().unwrap();
    let src_db = src_dir.path().join("source.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();

    // 1. Exness H1 backfill with 2 pages + a running bar at received_at = 2026-12-14T02:30:00Z.
    //    If rebuild mistakenly uses Utc::now() (M3), bar 02:00..03:00 would be emitted and digest
    //    would NOT match source_db.
    let ex_params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T02:00:00Z".to_string(),
        count_per_page: 2,
        calendar_config_path: None,
    };
    let ex_clock = FixedClock::new(utc_from_text("2026-12-14T02:30:00Z").unwrap());
    let ex_job = submit_and_claim(&mut store, "p0a11-exness-1", &ex_params, &ex_clock);
    let ex_pages = vec![
        json!({
            "candles": [
                {
                    "time": "2026-12-14T00:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04950", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04960", "close": "1.05060"},
                    "volume": 100
                },
                {
                    "time": "2026-12-14T01:00:00Z",
                    "bid": {"open": "1.05050", "high": "1.05200", "low": "1.05000", "close": "1.05150"},
                    "ask": {"open": "1.05062", "high": "1.05212", "low": "1.05012", "close": "1.05162"},
                    "volume": 150
                }
            ]
        }),
        json!({
            "candles": [
                {
                    "time": "2026-12-14T02:00:00Z",
                    "bid": {"open": "1.05150", "high": "1.05300", "low": "1.05100", "close": "1.05250"},
                    "ask": {"open": "1.05165", "high": "1.05315", "low": "1.05115", "close": "1.05265"},
                    "volume": 180
                }
            ]
        }),
    ];
    let ex_src = MultiPageExness::new(ex_pages, "***0001", None);
    let ex_cond = eur_cond();
    let ex_out = run_backfill_with_source(
        &ex_job,
        &mut store,
        &ex_clock,
        &ex_params,
        &ex_src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &ex_cond,
    )
    .unwrap();
    finish_job_result(&mut store, &ex_job, Ok(ex_out), &ex_clock).unwrap();

    // 2. Binance REST JSON backfill (also containing a running bar at received_at = 2024-06-01T01:30:00Z).
    let bn_rest_params = BackfillProviderBarsParams {
        provider: "binance".to_string(),
        instrument: "ETHUSDT".to_string(),
        timeframe: "1h".to_string(),
        from: "2024-06-01T00:00:00Z".to_string(),
        to: "2024-06-01T01:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let bn_rest_clock = FixedClock::new(utc_from_text("2024-06-01T01:30:00Z").unwrap());
    let bn_rest_job = submit_and_claim(
        &mut store,
        "p0a11-binance-rest",
        &bn_rest_params,
        &bn_rest_clock,
    );
    let t_rest = utc_from_text("2024-06-01T00:00:00Z")
        .unwrap()
        .timestamp_millis();
    let bn_rest_src = ScriptedBinanceSource::new(vec![build_rest_page(
        "https://api.binance.com/api/v3/klines?symbol=ETHUSDT&interval=1h",
        vec![
            rest_kline_json(t_rest, "3500.25"),
            rest_kline_json(t_rest + 3_600_000, "3510.75"),
        ],
    )]);
    let bn_rest_out = run_binance_backfill_with_source(
        &bn_rest_job,
        &mut store,
        &bn_rest_clock,
        &bn_rest_params,
        &bn_rest_src,
        DataOriginClass::SyntheticFixture,
        &binance_info("ETHUSDT", "ETH", "USDT"),
    )
    .unwrap();
    finish_job_result(&mut store, &bn_rest_job, Ok(bn_rest_out), &bn_rest_clock).unwrap();

    // 3. Binance Monthly Archive ZIP (ms timestamps in 2024) + Daily Archive ZIP (us timestamps in 2025).
    let bn_zip_params = BackfillProviderBarsParams {
        provider: "binance".to_string(),
        instrument: "BTCUSDT".to_string(),
        timeframe: "1h".to_string(),
        from: "2024-12-31T23:00:00Z".to_string(),
        to: "2025-01-01T01:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let bn_zip_clock = FixedClock::new(utc_from_text("2025-01-02T00:00:00Z").unwrap());
    let bn_zip_job = submit_and_claim(
        &mut store,
        "p0a11-binance-zip",
        &bn_zip_params,
        &bn_zip_clock,
    );
    let t_dec31 = utc_from_text("2024-12-31T23:00:00Z")
        .unwrap()
        .timestamp_millis();
    let t_jan01 = utc_from_text("2025-01-01T00:00:00Z")
        .unwrap()
        .timestamp_millis();
    let bn_zip_src = ScriptedBinanceSource::new(vec![
        build_zip_page(
            "https://data.binance.vision/data/spot/monthly/klines/BTCUSDT/1h/BTCUSDT-1h-2024-12.zip",
            BinanceSourceKind::MonthlyArchive,
            "BTCUSDT-1h-2024-12.csv",
            &[(t_dec31, "93500.10")],
            TimestampUnit::Milliseconds,
        ),
        build_zip_page(
            "https://data.binance.vision/data/spot/daily/klines/BTCUSDT/1h/BTCUSDT-1h-2025-01-01.zip",
            BinanceSourceKind::DailyArchive,
            "BTCUSDT-1h-2025-01-01.csv",
            &[
                (t_jan01, "93600.20"),
                (t_jan01 + 3_600_000, "93700.30"),
            ],
            TimestampUnit::Microseconds,
        ),
    ]);
    let bn_zip_out = run_binance_backfill_with_source(
        &bn_zip_job,
        &mut store,
        &bn_zip_clock,
        &bn_zip_params,
        &bn_zip_src,
        DataOriginClass::SyntheticFixture,
        &binance_info("BTCUSDT", "BTC", "USDT"),
    )
    .unwrap();
    finish_job_result(&mut store, &bn_zip_job, Ok(bn_zip_out), &bn_zip_clock).unwrap();

    // Criterion 1: verify every stored page's decompressed bytes match DB sha256_hex.
    let pages = store.list_raw_payload_pages().unwrap();
    assert_eq!(pages.len(), 5, "expected 2 exness + 1 rest + 2 zip pages");
    for page in &pages {
        let plain =
            read_and_verify_raw_payload(src_dir.path(), &page.relative_path, &page.payload_sha256)
                .unwrap();
        assert_eq!(sha256_hex_bytes(&plain), page.payload_sha256);
        assert_eq!(plain.len() as u64, page.uncompressed_bytes);
    }
    let src_digest = store.intraday_db_canonical_digest().unwrap();
    drop(store);

    // Criterion 2: rebuild a brand-new DB via the real `aiges-worker rebuild-from-raw` CLI.
    let dst_dir = tempfile::tempdir().unwrap();
    let dst_db = dst_dir.path().join("rebuilt.sqlite");
    let out = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&src_db)
        .args(["--target-db"])
        .arg(&dst_db)
        .output()
        .expect("rebuild-from-raw must execute");
    assert!(
        out.status.success(),
        "rebuild-from-raw failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let summary: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(summary["pages_replayed"], 5);
    assert_eq!(summary["digest_exact_match"], true);
    assert_eq!(summary["source_db_digest_sha256"], src_digest);
    assert_eq!(summary["target_db_digest_sha256"], src_digest);

    // Verify exact observation counts in rebuilt DB match source DB.
    let rebuilt = SqliteMarketStore::open(&dst_db).unwrap();
    let (_, eur_id) = exness_listing_id("EURUSD").unwrap();
    let (_, eth_id) = binance_spot_listing_id("ETHUSDT").unwrap();
    let (_, btc_id) = binance_spot_listing_id("BTCUSDT").unwrap();
    // EURUSD: 2 closed bars (00:00, 01:00) x bid/ask = 4; running bar 02:00 MUST stay skipped!
    assert_eq!(
        rebuilt
            .intraday_bars_summary(&eur_id, "EURUSD", "H1")
            .unwrap()
            .observation_rows_total,
        4
    );
    // ETHUSDT: 1 closed bar (00:00); running bar 01:00 MUST stay skipped!
    assert_eq!(
        rebuilt
            .intraday_bars_summary(&eth_id, "ETHUSDT", "H1")
            .unwrap()
            .observation_rows_total,
        1
    );
    // BTCUSDT: 1 monthly ZIP bar + 2 daily ZIP bars = 3.
    assert_eq!(
        rebuilt
            .intraday_bars_summary(&btc_id, "BTCUSDT", "H1")
            .unwrap()
            .observation_rows_total,
        3
    );

    // Refuses to overwrite existing target DB.
    let second = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&src_db)
        .args(["--target-db"])
        .arg(&dst_db)
        .output()
        .unwrap();
    assert!(!second.status.success());
    assert!(String::from_utf8_lossy(&second.stderr).contains("already exists"));
}

/// Criterion 3 (catches M1):
/// (a) If raw payload file write fails, NO DB rows (bars, raw_payload_pages, checkpoints) are
///     committed — catching M1 (saving file after DB commit).
/// (b) If process dies AFTER writing the `.gz` file and BEFORE DB commit, re-running verifies the
///     existing `.gz` file without overwriting, leaves 0 duplicates and 0 dangling refs, and
///     rebuilds with an identical digest.
#[test]
fn crash_between_file_write_and_db_commit_resumes_cleanly_without_duplicates_or_dangling_refs() {
    // Part A (catches M1): obstruct `<data_dir>/raw` with a regular file so file save fails.
    {
        let blocked_dir = tempfile::tempdir().unwrap();
        let blocked_db = blocked_dir.path().join("blocked.sqlite");
        let mut store = SqliteMarketStore::open(&blocked_db).unwrap();
        fs::write(blocked_dir.path().join("raw"), b"not-a-directory").unwrap();

        let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
        let params = BackfillProviderBarsParams {
            provider: "exness".to_string(),
            instrument: "EURUSD".to_string(),
            timeframe: "H1".to_string(),
            from: "2026-12-14T00:00:00Z".to_string(),
            to: "2026-12-14T00:00:00Z".to_string(),
            count_per_page: 2,
            calendar_config_path: None,
        };
        let job = submit_and_claim(&mut store, "m1-exness", &params, &clock);
        let page0 = json!({
            "candles": [{
                "time": "2026-12-14T00:00:00Z",
                "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04950", "close": "1.05050"},
                "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04960", "close": "1.05060"},
                "volume": 100
            }]
        });
        let src = MultiPageExness::new(vec![page0], "***0001", None);
        let err = run_backfill_with_source(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &eur_cond(),
        )
        .expect_err("file save failure must abort before normalization/DB commit");
        assert!(!format!("{err:?}").is_empty());

        let (_, eur_id) = exness_listing_id("EURUSD").unwrap();
        assert_eq!(
            store
                .intraday_bars_summary(&eur_id, "EURUSD", "H1")
                .unwrap()
                .observation_rows_total,
            0,
            "M1 violated: bars were committed even though raw payload write failed"
        );
        assert_eq!(store.list_raw_payload_pages().unwrap().len(), 0);
        assert_eq!(store.list_raw_payloads().unwrap().len(), 0);
        assert!(store
            .load_backfill_checkpoint(&job.job_id)
            .unwrap()
            .is_none());

        // Also prove M1 for Binance path (`binance_job.rs`): file write fails before DB commit.
        let bn_params = BackfillProviderBarsParams {
            provider: "binance".to_string(),
            instrument: "BTCUSDT".to_string(),
            timeframe: "1h".to_string(),
            from: "2024-06-01T00:00:00Z".to_string(),
            to: "2024-06-01T00:00:00Z".to_string(),
            count_per_page: 2,
            calendar_config_path: None,
        };
        let bn_job = submit_and_claim(&mut store, "m1-binance", &bn_params, &clock);
        let t0 = utc_from_text("2024-06-01T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let bn_src = ScriptedBinanceSource::new(vec![build_rest_page(
            "https://api.binance.com/api/v3/klines?symbol=BTCUSDT&interval=1h",
            vec![rest_kline_json(t0, "70000.0")],
        )]);
        let bn_err = run_binance_backfill_with_source(
            &bn_job,
            &mut store,
            &clock,
            &bn_params,
            &bn_src,
            DataOriginClass::SyntheticFixture,
            &binance_info("BTCUSDT", "BTC", "USDT"),
        )
        .expect_err("Binance file save failure must abort before normalization/DB commit");
        assert!(!format!("{bn_err:?}").is_empty());
        let (_, btc_id) = binance_spot_listing_id("BTCUSDT").unwrap();
        assert_eq!(
            store
                .intraday_bars_summary(&btc_id, "BTCUSDT", "H1")
                .unwrap()
                .observation_rows_total,
            0,
            "M1 violated for Binance: bars committed despite raw payload write failure"
        );
        assert_eq!(store.list_raw_payload_pages().unwrap().len(), 0);
        assert_eq!(store.list_raw_payloads().unwrap().len(), 0);
    }

    // Part B (Criterion 3): simulate kill AFTER file write and BEFORE DB commit, then crash on
    // page 2, then resume on same job_id, then rebuild DB and verify identical digest.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("crash.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T02:00:00Z").unwrap());
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T02:00:00Z".to_string(),
        count_per_page: 2,
        calendar_config_path: None,
    };
    let page0 = json!({
        "candles": [
            {
                "time": "2026-12-14T00:00:00Z",
                "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04950", "close": "1.05050"},
                "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04960", "close": "1.05060"},
                "volume": 100
            },
            {
                "time": "2026-12-14T01:00:00Z",
                "bid": {"open": "1.05050", "high": "1.05200", "low": "1.05000", "close": "1.05150"},
                "ask": {"open": "1.05062", "high": "1.05212", "low": "1.05012", "close": "1.05162"},
                "volume": 150
            }
        ]
    });
    let page1 = json!({
        "candles": [{
            "time": "2026-12-14T02:00:00Z",
            "bid": {"open": "1.05150", "high": "1.05300", "low": "1.05100", "close": "1.05250"},
            "ask": {"open": "1.05165", "high": "1.05315", "low": "1.05115", "close": "1.05265"},
            "volume": 180
        }]
    });

    // Simulate death right after page0's `.gz` file was written and renamed, BEFORE SQLite commit.
    let pre_raw = write_raw_payload_file(
        dir.path(),
        "exness",
        &serde_json::to_vec(&page0).unwrap(),
        clock.now(),
    )
    .unwrap();
    assert_eq!(store.list_raw_payload_pages().unwrap().len(), 0);

    // Attempt 1: verifies pre-existing page0 file (no overwrite), commits page 1, then crashes on page 2.
    let job = submit_and_claim(&mut store, "crash-resume-raw", &params, &clock);
    let src1 = MultiPageExness::new(vec![page0.clone(), page1.clone()], "***0001", Some(1));
    let err = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src1,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_cond(),
    )
    .expect_err("simulated crash on page 2 must fail attempt 1");
    assert!(format!("{err:?}").contains("simulated crash"));
    assert_eq!(store.list_raw_payload_pages().unwrap().len(), 1);
    assert_eq!(
        store.list_raw_payload_pages().unwrap()[0].payload_sha256,
        pre_raw.payload_sha256
    );

    // Attempt 2: resume from checkpoint (page 2 only) -> 0 duplicates, 2 pages total.
    let src2 = MultiPageExness::new(vec![page1, json!({"candles": []})], "***0001", None);
    let res = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src2,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_cond(),
    )
    .unwrap();
    let res_json: Value = serde_json::from_str(&res.output_json).unwrap();
    assert_eq!(res_json["resumed_from_checkpoint"], true);
    assert_eq!(res_json["observations_duplicate_ignored"], 0);
    finish_job_result(&mut store, &job, Ok(res), &clock).unwrap();

    let pages = store.list_raw_payload_pages().unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].page_seq, 1);
    assert_eq!(pages[1].page_seq, 2);
    for p in &pages {
        assert!(
            dir.path().join(&p.relative_path).exists(),
            "no dangling reference allowed: {}",
            p.relative_path
        );
    }
    let src_digest = store.intraday_db_canonical_digest().unwrap();
    drop(store);

    // Rebuild from raw payloads via real binary -> identical digest.
    let dst_dir = tempfile::tempdir().unwrap();
    let dst_db = dst_dir.path().join("rebuilt.sqlite");
    let out = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&db)
        .args(["--target-db"])
        .arg(&dst_db)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "rebuild failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let summary: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(summary["digest_exact_match"], true);
    assert_eq!(summary["target_db_digest_sha256"], src_digest);
}

/// Criterion 4 (catches M2): flipping 1 byte of the raw payload (both corrupt gzip byte AND valid
/// re-gzipped 1-byte-altered plaintext so M2 cannot hide behind gzip CRC) or deleting the file
/// causes `rebuild-from-raw` to fail closed and name the failing page.
#[test]
fn corrupted_single_byte_or_missing_payload_file_fails_rebuild_and_names_page() {
    let src_dir = tempfile::tempdir().unwrap();
    let src_db = src_dir.path().join("src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T00:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let job = submit_and_claim(&mut store, "corrupt-test", &params, &clock);
    let body = json!({
        "candles": [{
            "time": "2026-12-14T00:00:00Z",
            "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04950", "close": "1.05050"},
            "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04960", "close": "1.05060"},
            "volume": 100
        }]
    });
    let src = MultiPageExness::new(vec![body.clone()], "***0001", None);
    let res = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_cond(),
    )
    .unwrap();
    finish_job_result(&mut store, &job, Ok(res), &clock).unwrap();

    let page = store.list_raw_payload_pages().unwrap().remove(0);
    let gz_path = src_dir.path().join(&page.relative_path);
    let orig_gz = fs::read(&gz_path).unwrap();
    drop(store);

    // 1. Corrupt 1 byte directly in the `.gz` file -> rebuild must fail and name job_id + page_seq.
    let mut bad_gz = orig_gz.clone();
    let mid = bad_gz.len() / 2;
    bad_gz[mid] ^= 0x01;
    fs::write(&gz_path, &bad_gz).unwrap();
    let dst_dir1 = tempfile::tempdir().unwrap();
    let dst_db1 = dst_dir1.path().join("rebuilt1.sqlite");
    let out1 = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&src_db)
        .args(["--target-db"])
        .arg(&dst_db1)
        .output()
        .unwrap();
    assert!(
        !out1.status.success(),
        "1-byte corrupted .gz must fail rebuild"
    );
    let err1 = String::from_utf8_lossy(&out1.stderr);
    assert!(
        err1.contains(page.job_id.as_str()) && err1.contains("page_seq=1"),
        "error must name failing page: {err1}"
    );
    assert!(
        !dst_db1.exists(),
        "failed rebuild must not leave partial target DB"
    );

    // 2. Valid gzip whose plaintext differs by 1 byte -> specifically catches M2 (skipped SHA-256).
    let tampered_body = json!({
        "candles": [{
            "time": "2026-12-14T00:00:00Z",
            "bid": {"open": "1.05001", "high": "1.05100", "low": "1.04950", "close": "1.05050"},
            "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04960", "close": "1.05060"},
            "volume": 100
        }]
    });
    let tmp_alt = tempfile::tempdir().unwrap();
    let tampered_rec = write_raw_payload_file(
        tmp_alt.path(),
        "exness",
        &serde_json::to_vec(&tampered_body).unwrap(),
        clock.now(),
    )
    .unwrap();
    let tampered_gz = fs::read(tmp_alt.path().join(&tampered_rec.relative_path)).unwrap();
    fs::write(&gz_path, &tampered_gz).unwrap();

    let dst_dir2 = tempfile::tempdir().unwrap();
    let dst_db2 = dst_dir2.path().join("rebuilt2.sqlite");
    let out2 = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&src_db)
        .args(["--target-db"])
        .arg(&dst_db2)
        .output()
        .unwrap();
    assert!(
        !out2.status.success(),
        "valid gzip with 1-byte altered plaintext must fail SHA-256 check (M2)"
    );
    let err2 = String::from_utf8_lossy(&out2.stderr);
    assert!(
        err2.contains("hash mismatch")
            && err2.contains(page.job_id.as_str())
            && err2.contains("page_seq=1"),
        "error must report hash mismatch and failing page: {err2}"
    );
    assert!(!dst_db2.exists());

    // 3. Missing file -> rebuild fails and names page.
    fs::remove_file(&gz_path).unwrap();
    let dst_dir3 = tempfile::tempdir().unwrap();
    let dst_db3 = dst_dir3.path().join("rebuilt3.sqlite");
    let out3 = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&src_db)
        .args(["--target-db"])
        .arg(&dst_db3)
        .output()
        .unwrap();
    assert!(
        !out3.status.success(),
        "missing payload file must fail rebuild"
    );
    let err3 = String::from_utf8_lossy(&out3.stderr);
    assert!(
        err3.contains("missing raw payload file")
            && err3.contains(page.job_id.as_str())
            && err3.contains("page_seq=1"),
        "error must report missing file and failing page: {err3}"
    );
}

/// Criterion 5 (catches M4): a dummy full account number in the provider locator never appears
/// unmasked in `raw_payload_pages`, `raw_artifacts`, `quarantine_records`, the SQLite file bytes,
/// or any filename under `<data_dir>/raw/`.
#[test]
fn dummy_account_number_never_appears_in_db_or_filenames() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("masked.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let dummy_account = "9876543210";
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T01:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let job = submit_and_claim(&mut store, "mask-check", &params, &clock);
    // Include one valid candle + one crossed candle so quarantine_records is also exercised.
    let body = json!({
        "candles": [
            {
                "time": "2026-12-14T00:00:00Z",
                "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04950", "close": "1.05050"},
                "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04960", "close": "1.05060"},
                "volume": 100
            },
            {
                "time": "2026-12-14T01:00:00Z",
                "bid": {"open": "1.06000", "high": "1.06000", "low": "1.06000", "close": "1.06000"},
                "ask": {"open": "1.05000", "high": "1.05000", "low": "1.05000", "close": "1.05000"},
                "volume": 100
            }
        ]
    });
    let src = MultiPageExness::new(vec![body], dummy_account, None);
    let res = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***3210",
        &eur_cond(),
    )
    .unwrap();
    finish_job_result(&mut store, &job, Ok(res), &clock).unwrap();

    let pages = store.list_raw_payload_pages().unwrap();
    assert_eq!(pages.len(), 1);
    assert!(
        !pages[0].locator_masked.contains(dummy_account),
        "M4 violated: unmasked account leaked in locator_masked: {}",
        pages[0].locator_masked
    );
    assert!(pages[0].locator_masked.contains("***3210"));
    drop(store);

    // Check raw SQLite file bytes (+ WAL if present) do not contain the full dummy account number.
    for ext in ["", "-wal", "-shm"] {
        let mut p = db.as_os_str().to_os_string();
        p.push(ext);
        let path = std::path::PathBuf::from(p);
        if path.exists() {
            let bytes = fs::read(&path).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(
                !text.contains(dummy_account),
                "dummy account number leaked in DB file '{}'",
                path.display()
            );
        }
    }

    // Check filenames under `<data_dir>/raw/` do not contain the dummy account number.
    let mut paths = Vec::new();
    collect_all_paths(&dir.path().join("raw"), &mut paths);
    assert!(!paths.is_empty());
    for p in &paths {
        assert!(
            !p.contains(dummy_account),
            "dummy account number leaked in raw path '{p}'"
        );
    }
}

/// Bab 4 #1: backfill on an in-memory DB without an explicit `data_dir` must fail closed
/// instead of silently skipping raw payload persistence.
#[test]
fn in_memory_store_without_data_dir_fails_closed_for_exness_and_binance() {
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let mut store = SqliteMarketStore::open_in_memory().unwrap();

    let ex_params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T00:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let ex_job = submit_and_claim(&mut store, "inmem-ex", &ex_params, &clock);
    let ex_src = MultiPageExness::new(vec![json!({"candles": []})], "***0001", None);
    let ex_err = run_backfill_with_source(
        &ex_job,
        &mut store,
        &clock,
        &ex_params,
        &ex_src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_cond(),
    )
    .expect_err("in-memory store without data_dir must fail closed for Exness");
    assert!(
        format!("{ex_err:?}").contains("data_dir"),
        "expected data_dir error, got {ex_err:?}"
    );

    let bn_params = BackfillProviderBarsParams {
        provider: "binance".to_string(),
        instrument: "BTCUSDT".to_string(),
        timeframe: "1h".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T00:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let bn_job = submit_and_claim(&mut store, "inmem-bn", &bn_params, &clock);
    let bn_src = ScriptedBinanceSource::new(vec![]);
    let bn_err = run_binance_backfill_with_source(
        &bn_job,
        &mut store,
        &clock,
        &bn_params,
        &bn_src,
        DataOriginClass::SyntheticFixture,
        &binance_info("BTCUSDT", "BTC", "USDT"),
    )
    .expect_err("in-memory store without data_dir must fail closed for Binance");
    assert!(
        format!("{bn_err:?}").contains("data_dir"),
        "expected data_dir error, got {bn_err:?}"
    );
}

fn h1_candle(time: &str, close: &str) -> Value {
    json!({
        "time": time,
        "bid": {"open": "1.05000", "high": "1.05900", "low": "1.04000", "close": close},
        "ask": {"open": "1.05010", "high": "1.05910", "low": "1.04010", "close": "1.05500"},
        "volume": 100
    })
}

fn exness_backfill(store: &mut SqliteMarketStore, key: &str, from: &str, to: &str, body: Value) {
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: from.to_string(),
        to: to.to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let job = submit_and_claim(store, key, &params, &clock);
    let src = MultiPageExness::new(vec![body], "***0001", None);
    let out = run_backfill_with_source(
        &job,
        store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_cond(),
    )
    .unwrap();
    finish_job_result(store, &job, Ok(out), &clock).unwrap();
}

/// Stores one candle the way the worker did before migration 0011: no raw payload row.
fn persist_bar_without_raw(store: &mut SqliteMarketStore, candle: Value, quality: DataQuality) {
    let cond = eur_cond();
    let registration = exness_registration_from_condition("EURUSD", &cond).unwrap();
    let conditions = ExnessBarConditions::from_provider_condition(&registration, &cond).unwrap();
    let body = json!({"candles": [candle]});
    let received_at = utc_from_text("2026-12-20T01:00:00Z").unwrap();
    let mut page = normalize_and_validate_exness_page(
        &registration,
        &conditions,
        "H1",
        "legacy",
        &serde_json::to_vec(&body).unwrap(),
        &body,
        DataOriginClass::SyntheticFixture,
        received_at,
        &mut HashSet::new(),
        &mut None,
    )
    .unwrap();
    for bar in &mut page.bars {
        bar.timestamps.valid_to = bar.timestamps.available_at;
        bar.data_quality = quality;
    }
    store
        .persist_intraday_page(
            "legacy-run",
            "legacy",
            DataOriginClass::SyntheticFixture,
            received_at,
            &page.artifact,
            &registration,
            "H1",
            &page.bars,
            &page.quarantine,
            None,
        )
        .unwrap();
}

fn rebuild(source: &Path, target: &Path) -> std::process::Output {
    Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(source)
        .arg("--target-db")
        .arg(target)
        .output()
        .unwrap()
}

/// P0A-11-A1: a source that also holds bars without a raw payload (written before migration
/// 0011) cannot be rebuilt in full. That is a failure, not a success with a flag.
#[test]
fn rebuild_that_does_not_match_source_fails_and_removes_target() {
    let src_dir = tempfile::tempdir().unwrap();
    let src_db = src_dir.path().join("src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();

    // One bar (bid + ask) with a raw payload, one without.
    let (t0, t1) = ("2026-12-14T00:00:00Z", "2026-12-14T01:00:00Z");
    exness_backfill(
        &mut store,
        "with-raw",
        t0,
        t0,
        json!({"candles": [h1_candle(t0, "1.05050")]}),
    );
    persist_bar_without_raw(&mut store, h1_candle(t1, "1.05060"), DataQuality::Fresh);
    drop(store);

    let dst_dir = tempfile::tempdir().unwrap();
    let dst_db = dst_dir.path().join("rebuilt.sqlite");
    let out = rebuild(&src_db, &dst_db);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "mismatch must not exit 0: {err}");
    assert!(
        err.contains("does not match") && err.contains("source=4") && err.contains("rebuilt=2"),
        "error must give both bar counts: {err}"
    );
    assert!(!dst_db.exists(), "mismatching target must be removed");
}

/// P0A-11-A1: the current bars match, but an older version of one has no raw payload.
#[test]
fn rebuild_that_misses_an_older_bar_version_fails() {
    let dir = tempfile::tempdir().unwrap();
    let src_db = dir.path().join("src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();
    let t0 = "2026-12-14T00:00:00Z";
    persist_bar_without_raw(&mut store, h1_candle(t0, "1.05050"), DataQuality::Fresh);
    exness_backfill(
        &mut store,
        "corrected",
        t0,
        t0,
        json!({"candles": [h1_candle(t0, "1.05060")]}),
    );
    drop(store);

    let target = dir.path().join("out").join("rebuilt.sqlite");
    let out = rebuild(&src_db, &target);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "a missing version must not exit 0: {err}"
    );
    assert!(
        err.contains("source=2 bars (3 versions), rebuilt=2 bars (2 versions)"),
        "{err}"
    );
    assert!(!target.exists());
}

/// P0A-11-A1: equal bar counts, but a stored bar differs from what its raw payload gives.
#[test]
fn rebuild_with_equal_counts_but_other_content_fails() {
    let dir = tempfile::tempdir().unwrap();
    let src_db = dir.path().join("src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();
    let t0 = "2026-12-14T00:00:00Z";
    // Same prices, so the later page is a duplicate and the first label stays.
    persist_bar_without_raw(&mut store, h1_candle(t0, "1.05050"), DataQuality::Gap);
    exness_backfill(
        &mut store,
        "same-prices",
        t0,
        t0,
        json!({"candles": [h1_candle(t0, "1.05050")]}),
    );
    drop(store);
    let target = dir.path().join("out").join("rebuilt.sqlite");
    let out = rebuild(&src_db, &target);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success()
            && err.contains("source=2 bars (2 versions), rebuilt=2 bars (2 versions)"),
        "{err}"
    );
    assert!(!target.exists());
}

/// A leftover `-wal` beside the target path is not ours to delete.
#[test]
fn rebuild_refuses_leftover_target_files_and_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let src_db = dir.path().join("src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();
    let t0 = "2026-12-14T00:00:00Z";
    exness_backfill(
        &mut store,
        "k",
        t0,
        t0,
        json!({"candles": [h1_candle(t0, "1.05050")]}),
    );
    drop(store);
    let leftover = dir.path().join("rebuilt.sqlite-wal");
    fs::write(&leftover, b"keep").unwrap();
    let out = rebuild(&src_db, &dir.path().join("rebuilt.sqlite"));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && err.contains("already exists"),
        "{err}"
    );
    assert_eq!(fs::read(&leftover).unwrap(), b"keep");
}

/// P0A-11-A2: a mistyped source path creates nothing, and a good source is not modified.
#[test]
fn rebuild_never_creates_or_changes_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let typo = dir.path().join("typo").join("aiges.sqlite");
    let target = dir.path().join("out").join("rebuilt.sqlite");
    let out = rebuild(&typo, &target);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && err.contains("does not exist"),
        "{err}"
    );
    assert!(!typo.parent().unwrap().exists() && !target.parent().unwrap().exists());

    let src_db = dir.path().join("src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();
    let t0 = "2026-12-14T00:00:00Z";
    exness_backfill(
        &mut store,
        "k",
        t0,
        t0,
        json!({"candles": [h1_candle(t0, "1.05050")]}),
    );
    drop(store);
    let before = fs::read(&src_db).unwrap();
    let out = rebuild(&src_db, &target);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read(&src_db).unwrap(), before);
}

/// P0A-11-A3(d, e): bars the backfill left out of a page (after `to`, or past
/// `count_per_page`) stay out of the rebuild.
#[test]
fn rebuild_applies_the_same_page_limits_as_the_backfill() {
    let src_dir = tempfile::tempdir().unwrap();
    let src_db = src_dir.path().join("src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();
    let t0 = "2026-12-14T00:00:00Z";
    exness_backfill(
        &mut store,
        "to-limit",
        t0,
        t0,
        json!({"candles": [
            h1_candle(t0, "1.05050"),
            h1_candle("2026-12-14T01:00:00Z", "1.05060"),
        ]}),
    );

    let clock = FixedClock::new(utc_from_text("2025-01-03T00:00:00Z").unwrap());
    let params = BackfillProviderBarsParams {
        provider: "binance".to_string(),
        instrument: "BTCUSDT".to_string(),
        timeframe: "1h".to_string(),
        from: "2025-01-01T00:00:00Z".to_string(),
        to: "2025-01-01T02:00:00Z".to_string(),
        count_per_page: 2,
        calendar_config_path: None,
    };
    let start = utc_from_text(&params.from).unwrap().timestamp_millis();
    let rows: Vec<(i64, &str)> = ["1.0", "2.0", "3.0", "4.0"]
        .into_iter()
        .zip(0..)
        .map(|(price, i)| (start + i * 3_600_000, price))
        .collect();
    let archive = build_zip_page(
        "https://data.binance.vision/data/spot/daily/klines/BTCUSDT/1h/BTCUSDT-1h-2025-01-01.zip",
        BinanceSourceKind::DailyArchive,
        "BTCUSDT-1h-2025-01-01.csv",
        &rows,
        TimestampUnit::Microseconds,
    );
    // The client returns the whole ZIP as raw bytes but at most `count_per_page` bars.
    let pages = archive
        .bars
        .chunks(2)
        .map(|bars| BinanceKlinePage {
            bars: bars.to_vec(),
            ..archive.clone()
        })
        .collect();
    let job = submit_and_claim(&mut store, "count-limit", &params, &clock);
    let out = run_binance_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &ScriptedBinanceSource::new(pages),
        DataOriginClass::SyntheticFixture,
        &binance_info("BTCUSDT", "BTC", "USDT"),
    )
    .unwrap();
    finish_job_result(&mut store, &job, Ok(out), &clock).unwrap();
    assert_eq!(store.list_raw_payload_pages().unwrap().len(), 3);
    drop(store);

    let dst_dir = tempfile::tempdir().unwrap();
    let out = rebuild(&src_db, &dst_dir.path().join("rebuilt.sqlite"));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let summary: Value = serde_json::from_slice(&out.stdout).unwrap();
    // 1 EURUSD bar (bid + ask) and 3 of the 4 BTCUSDT bars, each replayed once.
    assert_eq!(summary["observations_inserted"], 5);
    assert_eq!(summary["observations_duplicate_ignored"], 0);
    assert_eq!(summary["quarantine_total"], 0);
}
