//! Batch P0A-22 integration tests: forex backfill must fail closed without a venue calendar,
//! crypto must keep working without one, job reports must name the calendar actually loaded,
//! raw pages must snapshot the per-instrument calendar, and `rebuild-from-raw` must keep
//! reproducing labels and remain able to read old pages whose `historical_calendar` is null.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use aiges_data::providers::exness::{
    exness_listing_id, exness_registration_from_condition, normalize_and_validate_exness_page,
    ExnessBarConditions, ExnessCandlePage, ExnessCandleSource, ExnessClientError,
    HistoricalGapCalendar, EXNESS_PIPELINE_VERSION,
};
use aiges_domain::{
    load_venue_holidays_config_from_str, utc_from_text, Clock, DataOriginClass, DataQuality,
    FixedClock, JobContract, JobId, JobScope, JobType, NewJob,
};
use aiges_storage::{write_raw_payload_file, RawPayloadPageRecord, SqliteMarketStore};
use aiges_worker::runner::{
    rebuild_db_from_raw_payloads, run_backfill_with_source, run_backfill_with_source_and_calendar,
    BackfillProviderBarsParams,
};
use serde_json::{json, Value};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn repo_calendar_cfg() -> aiges_domain::VenueHolidayConfig {
    load_venue_holidays_config_from_str(include_str!(
        "../../../config/venue_calendar.exness_v0_3.toml"
    ))
    .expect("repo calendar must load")
}

struct NoConfigGuard {
    old_cwd: PathBuf,
    old_manifest: Option<OsString>,
}

impl NoConfigGuard {
    fn new(cwd: &Path, manifest_dir: Option<&Path>) -> Self {
        let old_cwd = std::env::current_dir().unwrap();
        let old_manifest = std::env::var_os("CARGO_MANIFEST_DIR");
        std::env::set_current_dir(cwd).unwrap();
        match manifest_dir {
            Some(dir) => std::env::set_var("CARGO_MANIFEST_DIR", dir),
            None => std::env::remove_var("CARGO_MANIFEST_DIR"),
        }
        Self {
            old_cwd,
            old_manifest,
        }
    }
}

impl Drop for NoConfigGuard {
    fn drop(&mut self) {
        std::env::set_current_dir(&self.old_cwd).unwrap();
        match &self.old_manifest {
            Some(v) => std::env::set_var("CARGO_MANIFEST_DIR", v),
            None => std::env::remove_var("CARGO_MANIFEST_DIR"),
        }
    }
}

struct CountingSource {
    pages: Vec<Value>,
    calls: AtomicUsize,
}

impl CountingSource {
    fn new(pages: Vec<Value>) -> Self {
        Self {
            pages,
            calls: AtomicUsize::new(0),
        }
    }
}

impl ExnessCandleSource for CountingSource {
    fn fetch_candles_page(
        &self,
        instrument: &str,
        timeframe: &str,
        from_iso_z: &str,
        count: u32,
    ) -> Result<ExnessCandlePage, ExnessClientError> {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        let json = self
            .pages
            .get(idx)
            .cloned()
            .unwrap_or_else(|| json!({ "candles": [] }));
        Ok(ExnessCandlePage {
            path_and_query: format!(
                "/v1/market-data/accounts/0/candles?instrument={instrument}&timeframe={timeframe}&from={from_iso_z}&count={count}&price_type=both"
            ),
            raw_bytes: serde_json::to_vec(&json).unwrap(),
            json,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

fn candle(time: &str) -> Value {
    json!({
        "time": time,
        "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05050"},
        "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05060"},
        "volume": 100
    })
}

fn fx_condition() -> Value {
    json!({
        "category": "Majors",
        "base_currency": "EUR",
        "quote_currency": "USD",
        "point_digits": 5
    })
}

fn crypto_24_7_sessions() -> Value {
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    Value::Array(
        days.iter()
            .map(|d| {
                json!({
                    "trade_mode": "enabled",
                    "week_start_time": format!("{d}, 00:00:00"),
                    "week_end_time": format!("{d}, 23:59:59")
                })
            })
            .collect(),
    )
}

fn crypto_condition() -> Value {
    json!({
        "category": "Crypto",
        "base_currency": "BTC",
        "quote_currency": "USD",
        "point_digits": 2,
        "trade_sessions": crypto_24_7_sessions()
    })
}

fn submit_and_claim(
    store: &mut SqliteMarketStore,
    key: &str,
    params: &BackfillProviderBarsParams,
    clock: &dyn Clock,
) -> JobContract {
    let new_job = NewJob {
        job_type: JobType::BackfillProviderBars,
        scope: JobScope {
            market: "forex".to_string(),
            instruments: vec![params.instrument.clone()],
            team: "data".to_string(),
            role: "backfill".to_string(),
            priority: 0,
            priority_reason: "P0A-22 test".to_string(),
            requester: "test".to_string(),
        },
        input_refs: vec!["provider:exness:fixture".to_string()],
        idempotency_key: key.to_string(),
        payload: serde_json::to_value(params).unwrap(),
        scheduled_at: None,
        deadline: None,
        timeout_seconds: 300,
        max_attempts: 1,
    };
    let sub = store.submit_job(&new_job, clock.now()).unwrap();
    store
        .claim_job(&sub.job.job_id, clock.now())
        .unwrap()
        .unwrap()
}

fn fx_params() -> BackfillProviderBarsParams {
    BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-11T21:00:00Z".to_string(),
        to: "2026-12-14T01:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    }
}

fn weekend_candles() -> Vec<Value> {
    vec![json!({ "candles": [
        candle("2026-12-11T21:00:00Z"),
        candle("2026-12-13T22:00:00Z"),
        candle("2026-12-13T23:00:00Z"),
        candle("2026-12-14T00:00:00Z"),
        candle("2026-12-14T01:00:00Z"),
    ]})]
}

fn opening_bar_bid_quality(store: &SqliteMarketStore) -> DataQuality {
    let (_, lid) = exness_listing_id("EURUSD").unwrap();
    let rows = store.load_intraday_bars(&lid, "H1").unwrap();
    rows.iter()
        .find(|r| {
            r.period_start == "2026-12-13T22:00:00.000000Z" && r.price_basis.as_str() == "bid"
        })
        .expect("Sunday opening bar must exist")
        .data_quality
}

fn report_has(report: &aiges_domain::ReportContract, needle: &str) -> bool {
    report.findings.iter().any(|f| f == needle)
}

/// Normalizes a path for comparison across platforms: resolves Windows 8.3 short names and
/// `..` segments via the filesystem, strips the `\\?\` verbatim prefix, and unifies separators.
/// Nonexistent paths are resolved through their nearest existing ancestor.
fn resolved_path_key(path: &Path) -> String {
    let mut suffix: Vec<OsString> = Vec::new();
    let mut current = path.to_path_buf();
    let resolved = loop {
        if let Ok(canon) = std::fs::canonicalize(&current) {
            let mut joined = canon;
            for name in suffix.iter().rev() {
                joined.push(name);
            }
            break joined;
        }
        let parent = current.parent().map(Path::to_path_buf);
        let file_name = current.file_name().map(|n| n.to_os_string());
        match (parent, file_name) {
            (Some(parent), Some(name)) if parent != current => {
                suffix.push(name);
                current = parent;
            }
            _ => break path.to_path_buf(),
        }
    };
    let mut text = resolved.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.to_string();
    }
    let text = text.replace('\\', "/");
    if cfg!(windows) {
        text.to_ascii_lowercase()
    } else {
        text
    }
}

/// Collects single-quoted path segments from the missing-calendar error message.
fn quoted_error_segments(message: &str) -> Vec<String> {
    message
        .split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

fn error_names_path(message: &str, expected: &Path) -> bool {
    let expected_key = resolved_path_key(expected);
    quoted_error_segments(message)
        .iter()
        .any(|segment| resolved_path_key(Path::new(segment)) == expected_key)
}

/// Criterion 1 + mutation M1/M2: forex backfill without a reachable calendar fails before any
/// candle request and leaves no bars, raw pages, or checkpoint.
#[test]
fn criterion1_forex_without_calendar_fails_before_candle_request_and_leaves_no_data() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let no_config_cwd = tempfile::tempdir().unwrap();
    let _guard = NoConfigGuard::new(no_config_cwd.path(), None);

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("no_calendar.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = fx_params();
    let job = submit_and_claim(&mut store, "p0a22-no-cal", &params, &clock);
    let src = CountingSource::new(weekend_candles());
    let err = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
    )
    .expect_err("forex backfill must fail without a venue calendar");
    let msg = format!("{err:?}");
    assert!(
        error_names_path(
            &msg,
            &no_config_cwd
                .path()
                .join("config/venue_calendar.exness_v0_3.toml")
        ),
        "error must name the searched calendar path: {msg}"
    );
    assert!(
        error_names_path(&msg, no_config_cwd.path()),
        "error must name the working directory: {msg}"
    );
    assert_eq!(
        store.intraday_db_bar_counts().unwrap(),
        (0, 0),
        "no bars may be stored when calendar is missing (M2)"
    );
    assert!(
        store.list_raw_payload_pages().unwrap().is_empty(),
        "no raw page may be stored when calendar is missing (M2)"
    );
    assert!(
        store.list_raw_payloads().unwrap().is_empty(),
        "no raw payload may be stored when calendar is missing (M2)"
    );
    assert!(
        store
            .load_backfill_checkpoint(&job.job_id)
            .unwrap()
            .is_none(),
        "no checkpoint may be stored when calendar is missing (M2)"
    );
    let raw_dir = dir.path().join("raw");
    if raw_dir.exists() {
        assert!(
            std::fs::read_dir(&raw_dir).unwrap().next().is_none(),
            "raw directory must stay empty when calendar is missing"
        );
    }
    assert_eq!(
        src.calls.load(Ordering::SeqCst),
        0,
        "no candle request may be made before the calendar check (M1/M2)"
    );
}

/// Criterion 1: the missing-calendar error names every path tried, including the
/// `CARGO_MANIFEST_DIR` candidate, and the working directory.
#[test]
fn criterion1_missing_calendar_error_lists_all_tried_paths_and_working_directory() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cwd = tempfile::tempdir().unwrap();
    let manifest_root = tempfile::tempdir().unwrap();
    let manifest_dir = manifest_root.path().join("a").join("b");
    std::fs::create_dir_all(&manifest_dir).unwrap();
    let _guard = NoConfigGuard::new(cwd.path(), Some(&manifest_dir));

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("no_calendar_paths.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = fx_params();
    let job = submit_and_claim(&mut store, "p0a22-no-cal-paths", &params, &clock);
    let src = CountingSource::new(weekend_candles());
    let err = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
    )
    .expect_err("forex backfill must fail without a venue calendar");
    let msg = format!("{err:?}");
    assert!(
        error_names_path(&msg, cwd.path()),
        "error must name the working directory: {msg}"
    );
    assert!(
        error_names_path(
            &msg,
            &cwd.path().join("config/venue_calendar.exness_v0_3.toml")
        ),
        "error must list the cwd calendar candidate: {msg}"
    );
    assert!(
        error_names_path(
            &msg,
            &manifest_dir
                .join("../..")
                .join("config/venue_calendar.exness_v0_3.toml")
        ),
        "error must list the CARGO_MANIFEST_DIR calendar candidate: {msg}"
    );
    assert!(
        msg.contains("config/venue_calendar.exness_v0_3.toml"),
        "{msg}"
    );
    assert_eq!(src.calls.load(Ordering::SeqCst), 0);
}

/// Criterion 2 + mutation M3: crypto backfill still runs without any calendar file and reports
/// `not_applicable` for the calendar fields.
#[test]
fn criterion2_crypto_succeeds_without_calendar_file_and_reports_not_applicable() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let no_config_cwd = tempfile::tempdir().unwrap();
    let _guard = NoConfigGuard::new(no_config_cwd.path(), None);

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("crypto_no_calendar.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "BTCUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T01:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let job = submit_and_claim(&mut store, "p0a22-crypto-no-cal", &params, &clock);
    let src = CountingSource::new(vec![json!({ "candles": [
        {
            "time": "2026-12-14T00:00:00Z",
            "bid": {"open": "86000.00", "high": "86100.00", "low": "85900.00", "close": "86050.00"},
            "ask": {"open": "86010.00", "high": "86110.00", "low": "85910.00", "close": "86060.00"},
            "volume": 10
        }
    ]})]);
    let out = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &crypto_condition(),
    )
    .expect("crypto backfill must run without a venue calendar (M3)");
    assert!(report_has(
        &out.report,
        "venue_calendar_version=not_applicable"
    ));
    assert!(report_has(
        &out.report,
        "venue_calendar_sha256=not_applicable"
    ));
    let out_json: Value = serde_json::from_str(&out.output_json).unwrap();
    assert_eq!(out_json["venue_calendar_version"], "not_applicable");
    assert_eq!(out_json["venue_calendar_sha256"], "not_applicable");
    assert_eq!(store.intraday_db_bar_counts().unwrap(), (2, 2));
}

/// Criterion 3 + mutation M4: the report contains the version and SHA-256 of the calendar that
/// was actually loaded, not a constant/repo default.
#[test]
fn criterion3_report_records_loaded_calendar_version_and_sha256() {
    let cfg = repo_calendar_cfg();
    let mut custom = cfg.clone();
    custom.version = "exness_calendar_v0.3_custom_test".to_string();
    custom.sha256 = "f".repeat(64);

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("report_calendar.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = fx_params();
    let job = submit_and_claim(&mut store, "p0a22-report-cal", &params, &clock);
    let src = CountingSource::new(weekend_candles());
    let out = run_backfill_with_source_and_calendar(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
        Some(&custom),
    )
    .unwrap();
    let expected_version = format!("venue_calendar_version={}", custom.version);
    let expected_sha = format!("venue_calendar_sha256={}", custom.sha256);
    assert!(
        report_has(&out.report, &expected_version),
        "findings: {:?}",
        out.report.findings
    );
    assert!(
        report_has(&out.report, &expected_sha),
        "findings: {:?}",
        out.report.findings
    );
    assert_ne!(custom.sha256, cfg.sha256);
    let out_json: Value = serde_json::from_str(&out.output_json).unwrap();
    assert_eq!(out_json["venue_calendar_version"], custom.version);
    assert_eq!(out_json["venue_calendar_sha256"], custom.sha256);
}

/// Criterion 5: every forex raw page stores the per-instrument calendar snapshot from the
/// loaded config in `request_context_json`.
#[test]
fn criterion5_forex_raw_pages_store_instrument_calendar_snapshot() {
    let cfg = repo_calendar_cfg();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("raw_calendar.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = fx_params();
    let job = submit_and_claim(&mut store, "p0a22-raw-cal", &params, &clock);
    let src = CountingSource::new(weekend_candles());
    run_backfill_with_source_and_calendar(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
        Some(&cfg),
    )
    .unwrap();
    let pages = store.list_raw_payload_pages().unwrap();
    assert!(!pages.is_empty());
    let expected = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    for page in pages {
        let ctx: Value = serde_json::from_str(&page.request_context_json).unwrap();
        let saved = ctx
            .get("historical_calendar")
            .expect("historical_calendar key must exist");
        assert!(
            !saved.is_null(),
            "forex raw page must not store null calendar"
        );
        let parsed: HistoricalGapCalendar = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(parsed, expected);
    }
}

/// Criterion 7: rebuild-from-raw reproduces digest and every bar label of a new DB.
#[test]
fn criterion7_rebuild_from_raw_reproduces_digest_and_labels() {
    let cfg = repo_calendar_cfg();
    let src_dir = tempfile::tempdir().unwrap();
    let src_db = src_dir.path().join("src.sqlite");
    {
        let mut store = SqliteMarketStore::open(&src_db).unwrap();
        let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
        let params = fx_params();
        let job = submit_and_claim(&mut store, "p0a22-rebuild-src", &params, &clock);
        let src = CountingSource::new(weekend_candles());
        run_backfill_with_source_and_calendar(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &fx_condition(),
            Some(&cfg),
        )
        .unwrap();
        assert_eq!(opening_bar_bid_quality(&store), DataQuality::Fresh);
    }
    let dst_dir = tempfile::tempdir().unwrap();
    let dst_db = dst_dir.path().join("rebuilt.sqlite");
    let summary =
        rebuild_db_from_raw_payloads(&src_db, &dst_db, None).expect("rebuild must succeed");
    assert!(summary.digest_exact_match);

    let src_store = SqliteMarketStore::open_existing_read_only(&src_db).unwrap();
    let dst_store = SqliteMarketStore::open_existing_read_only(&dst_db).unwrap();
    assert_eq!(
        src_store.intraday_db_canonical_digest().unwrap(),
        dst_store.intraday_db_canonical_digest().unwrap()
    );
    assert_eq!(
        src_store.intraday_db_market_data_digest().unwrap(),
        dst_store.intraday_db_market_data_digest().unwrap()
    );
    let (_, lid) = exness_listing_id("EURUSD").unwrap();
    let src_rows = src_store.load_intraday_bars(&lid, "H1").unwrap();
    let dst_rows = dst_store.load_intraday_bars(&lid, "H1").unwrap();
    let key = |r: &aiges_storage::StoredIntradayRow| {
        (
            r.period_start.clone(),
            r.price_basis.as_str().to_string(),
            r.data_quality,
        )
    };
    let src_labels: Vec<_> = src_rows.iter().map(key).collect();
    let dst_labels: Vec<_> = dst_rows.iter().map(key).collect();
    assert_eq!(src_labels, dst_labels);
    assert_eq!(opening_bar_bid_quality(&dst_store), DataQuality::Fresh);
}

/// Criterion 7 / Bab 4.1.4 + mutation M5: old raw pages whose `historical_calendar` is null
/// remain readable by `rebuild-from-raw`.
#[test]
fn old_pages_with_null_historical_calendar_remain_rebuildable() {
    let src_dir = tempfile::tempdir().unwrap();
    let src_db = src_dir.path().join("old_src.sqlite");
    {
        let mut store = SqliteMarketStore::open(&src_db).unwrap();
        let received_at = utc_from_text("2026-12-20T01:00:00Z").unwrap();
        let reg = exness_registration_from_condition("EURUSD", &fx_condition()).unwrap();
        let cond_no_calendar =
            ExnessBarConditions::from_provider_condition(&reg, &fx_condition()).unwrap();
        let raw_json = json!({ "candles": [
            candle("2026-12-11T21:00:00Z"),
            candle("2026-12-13T22:00:00Z"),
            candle("2026-12-13T23:00:00Z"),
            candle("2026-12-14T00:00:00Z"),
            candle("2026-12-14T01:00:00Z"),
        ]});
        let raw_bytes = serde_json::to_vec(&raw_json).unwrap();
        let mut seen = HashSet::new();
        let mut last_valid = None;
        let norm = normalize_and_validate_exness_page(
            &reg,
            &cond_no_calendar,
            "H1",
            "fixture",
            &raw_bytes,
            &raw_json,
            DataOriginClass::SyntheticFixture,
            received_at,
            &mut seen,
            &mut last_valid,
        )
        .unwrap();
        let raw_payload =
            write_raw_payload_file(src_dir.path(), "exness", &raw_bytes, received_at).unwrap();
        let job_id = JobId::new("job-p0a22-old-null").unwrap();
        let ctx = json!({
            "from_utc": "2026-12-11T21:00:00.000000Z",
            "to_utc": "2026-12-14T01:00:00.000000Z",
            "cursor_utc": "2026-12-11T21:00:00.000000Z",
            "count_per_page": 10,
            "provider_condition": fx_condition(),
            "historical_calendar": null
        });
        let page_rec = RawPayloadPageRecord {
            job_id: job_id.clone(),
            page_seq: 1,
            provider: "exness".to_string(),
            source_kind: "rest_candles".to_string(),
            instrument: "EURUSD".to_string(),
            timeframe: "H1".to_string(),
            origin_class: DataOriginClass::SyntheticFixture,
            payload_sha256: raw_payload.payload_sha256.clone(),
            locator_masked: "***0001".to_string(),
            received_at,
            pipeline_version: EXNESS_PIPELINE_VERSION.to_string(),
            request_context_json: serde_json::to_string(&ctx).unwrap(),
        };
        let mut bars = norm.bars.clone();
        for bar in &mut bars {
            bar.timestamps.valid_to = bar.timestamps.available_at;
        }
        store
            .persist_intraday_page_with_raw(
                "backfill-job-p0a22-old-null",
                EXNESS_PIPELINE_VERSION,
                DataOriginClass::SyntheticFixture,
                received_at,
                &norm.artifact,
                &reg,
                "H1",
                &bars,
                &norm.quarantine,
                None,
                Some((&raw_payload, &page_rec)),
            )
            .unwrap();
        assert_eq!(opening_bar_bid_quality(&store), DataQuality::Gap);
    }
    let dst_dir = tempfile::tempdir().unwrap();
    let dst_db = dst_dir.path().join("old_rebuilt.sqlite");
    let summary = rebuild_db_from_raw_payloads(&src_db, &dst_db, None)
        .expect("old pages with null historical_calendar must remain rebuildable (M5)");
    assert!(summary.digest_exact_match);
    let dst_store = SqliteMarketStore::open_existing_read_only(&dst_db).unwrap();
    assert_eq!(opening_bar_bid_quality(&dst_store), DataQuality::Gap);
}
