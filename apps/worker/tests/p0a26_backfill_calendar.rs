//! Batch P0A-26 integration tests: explicit venue calendar selection for Exness backfill.
//!
//! Acceptance criteria:
//!   1. Omitted `calendar_config_path` leaves old payload JSON and hashes unchanged (K-24).
//!   2. Explicit v0.4 path is actually used for gap classification (proven by behavior, K-46).
//!   3. Missing/corrupt/uncovered/`..` paths and provider binance fail permanently before
//!      any network request and store zero bars (K-47).
//!   4. Report records the version and SHA-256 of the calendar actually used.
//!   5. Same idempotency key with a different calendar conflicts (K-24).
//!
//! PoC: Friday summer 2026-04-10 missing slot 21:00; v0.4 vs v0.3 gap quality shown as-is,
//! and after v0.4 backfill `derive-daily-bars` with v0.4 yields a FRESH daily bar for that day.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::binance::{BinanceClientError, BinanceKlinePage, BinanceKlineSource};
use aiges_data::providers::exness::{
    exness_listing_id, ExnessCandlePage, ExnessCandleSource, ExnessClientError,
};
use aiges_domain::{
    load_venue_holidays_config_from_str, utc_from_text, Clock, DataOriginClass, DataQuality,
    DomainError, ErrorClass, FixedClock, JobContract, JobPayload, JobScope, JobType, NewJob,
    VENUE_CALENDAR_EXNESS_V4_VERSION, VENUE_CALENDAR_EXNESS_VERSION,
};
use aiges_storage::SqliteMarketStore;
use aiges_worker::runner::binance_job::run_binance_backfill_with_source;
use aiges_worker::runner::{
    execute_job, run_backfill_with_source, BackfillProviderBarsParams, JobExecutionError,
};
use serde_json::{json, Value};

static CWD_LOCK: Mutex<()> = Mutex::new(());

const CAL_V3_TOML: &str = include_str!("../../../config/venue_calendar.exness_v0_3.toml");
const CAL_V4_TOML: &str = include_str!("../../../config/venue_calendar.exness_v0_4.toml");

fn calendar_path(file: &str) -> PathBuf {
    let joined = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../config")
        .join(file);
    std::fs::canonicalize(&joined).expect("repo calendar config must exist")
}

struct CountingExnessSource {
    pages: Vec<Value>,
    calls: AtomicUsize,
}

impl CountingExnessSource {
    fn new(pages: Vec<Value>) -> Self {
        Self {
            pages,
            calls: AtomicUsize::new(0),
        }
    }
}

impl ExnessCandleSource for CountingExnessSource {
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

struct PanicBinanceSource {
    calls: AtomicUsize,
}

impl BinanceKlineSource for PanicBinanceSource {
    fn fetch_klines_page(
        &self,
        _symbol: &str,
        _interval: &str,
        _start_time_ms: i64,
        _limit: u32,
    ) -> Result<BinanceKlinePage, BinanceClientError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(BinanceClientError::InvalidRequest(
            "binance source must not be called when calendar_config_path is set".to_string(),
        ))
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

/// Friday summer 2026-04-10 slots 00:00..20:00 (21 bars, no 21:00 slot), exactly the PoC
/// fixture requested by P0A-26.
fn friday_missing_21_candles() -> Vec<Value> {
    let mut candles = Vec::new();
    for h in 0..=20 {
        candles.push(candle(&format!("2026-04-10T{h:02}:00:00Z")));
    }
    vec![json!({ "candles": candles })]
}

fn fx_params(calendar_config_path: Option<String>) -> BackfillProviderBarsParams {
    BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-04-10T00:00:00Z".to_string(),
        to: "2026-04-10T23:00:00Z".to_string(),
        count_per_page: 100,
        calendar_config_path,
    }
}

fn binance_params(calendar_config_path: Option<String>) -> BackfillProviderBarsParams {
    BackfillProviderBarsParams {
        provider: "binance".to_string(),
        instrument: "BTCUSDT".to_string(),
        timeframe: "1h".to_string(),
        from: "2026-12-20T00:00:00Z".to_string(),
        to: "2026-12-20T02:00:00Z".to_string(),
        count_per_page: 100,
        calendar_config_path,
    }
}

fn new_job(key: &str, params: &BackfillProviderBarsParams, market: &str) -> NewJob {
    NewJob {
        job_type: JobType::BackfillProviderBars,
        scope: JobScope {
            market: market.to_string(),
            instruments: vec![params.instrument.clone()],
            team: "data".to_string(),
            role: "backfill".to_string(),
            priority: 0,
            priority_reason: "P0A-26 test".to_string(),
            requester: "test".to_string(),
        },
        input_refs: vec!["provider:exness:fixture".to_string()],
        idempotency_key: key.to_string(),
        payload: serde_json::to_value(params).unwrap(),
        scheduled_at: None,
        deadline: None,
        timeout_seconds: 300,
        max_attempts: 1,
    }
}

fn submit_and_claim(
    store: &mut SqliteMarketStore,
    key: &str,
    params: &BackfillProviderBarsParams,
    market: &str,
    clock: &dyn Clock,
) -> JobContract {
    let job = new_job(key, params, market);
    let sub = store.submit_job(&job, clock.now()).unwrap();
    store
        .claim_job(&sub.job.job_id, clock.now())
        .unwrap()
        .unwrap()
}

fn report_has(report: &aiges_domain::ReportContract, needle: &str) -> bool {
    report.findings.iter().any(|f| f == needle)
}

fn assert_no_stored_data(store: &SqliteMarketStore, job_id: &aiges_domain::JobId, context: &str) {
    assert_eq!(
        store.intraday_db_bar_counts().unwrap(),
        (0, 0),
        "{context}: no bars may be stored"
    );
    assert!(
        store.list_raw_payload_pages().unwrap().is_empty(),
        "{context}: no raw page may be stored"
    );
    assert!(
        store.list_raw_payloads().unwrap().is_empty(),
        "{context}: no raw payload may be stored"
    );
    assert!(
        store.load_backfill_checkpoint(job_id).unwrap().is_none(),
        "{context}: no checkpoint may be stored"
    );
}

fn run_derive_daily(db: &Path, calendar: &Path, now_utc: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_aiges-worker"))
        .args(["derive-daily-bars", "--provider", "exness"])
        .args(["--instrument", "EURUSD", "--day-boundary-utc", "00:00"])
        .args(["--weekend-rule", "merge_sunday_into_monday"])
        .args(["--now-utc", now_utc, "--calendar-config"])
        .arg(calendar)
        .arg("--db")
        .arg(db)
        .output()
        .expect("derive-daily-bars binary must run")
}

fn friday_daily_qualities(db: &Path, calendar_sha: &str) -> Vec<DataQuality> {
    let (_, lid) = exness_listing_id("EURUSD").unwrap();
    let store = SqliteMarketStore::open(db).unwrap();
    let bars = store
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            calendar_sha,
        )
        .unwrap();
    let trade_date = chrono::NaiveDate::from_ymd_opt(2026, 4, 10).unwrap();
    bars.iter()
        .filter(|b| b.trade_date == trade_date)
        .map(|b| b.data_quality)
        .collect()
}

fn run_v04_backfill(db_path: &Path, clock: &FixedClock) -> aiges_worker::runner::JobRunOutput {
    let mut store = SqliteMarketStore::open(db_path).unwrap();
    let params = fx_params(Some(
        calendar_path("venue_calendar.exness_v0_4.toml")
            .display()
            .to_string(),
    ));
    let job = submit_and_claim(&mut store, "p0a26-v04", &params, "forex", clock);
    let src = CountingExnessSource::new(friday_missing_21_candles());
    run_backfill_with_source(
        &job,
        &mut store,
        clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
    )
    .expect("v0.4 explicit backfill must succeed")
}

// ── Criterion 1: old payload JSON and hashes unchanged ───────────────────────

#[test]
fn criterion1_old_payload_json_and_hashes_unchanged() {
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-01T00:00:00Z".to_string(),
        to: "2026-12-02T00:00:00Z".to_string(),
        count_per_page: 100,
        calendar_config_path: None,
    };
    let value = serde_json::to_value(&params).unwrap();
    let expected = json!({
        "provider": "exness",
        "instrument": "EURUSD",
        "timeframe": "H1",
        "from": "2026-12-01T00:00:00Z",
        "to": "2026-12-02T00:00:00Z",
        "count_per_page": 100
    });
    assert_eq!(
        value, expected,
        "empty calendar_config_path must not serialize"
    );
    assert!(value.get("calendar_config_path").is_none());

    let legacy_json = r#"{"provider":"exness","instrument":"EURUSD","timeframe":"H1","from":"2026-12-01T00:00:00Z","to":"2026-12-02T00:00:00Z","count_per_page":100}"#;
    let parsed: BackfillProviderBarsParams = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(parsed.calendar_config_path, None);
    assert_eq!(serde_json::to_string(&parsed).unwrap(), legacy_json);

    let payload = JobPayload {
        job_type: JobType::BackfillProviderBars,
        parameters: value.clone(),
    };
    assert_eq!(
        payload.payload_hash_sha256().unwrap(),
        "07e0a0b3fd819e47756044a9e4f83f4b140ef24600b52665c554e8b7682c6368",
        "legacy JobPayload hash must not change (K-24)"
    );

    let job = new_job("p0a26-reference", &params, "forex");
    assert_eq!(
        job.payload_hash_v2().unwrap(),
        "2f8f7d83a46aee21c68b63f6d69dc2e528e90165863d08c0fe55f176e102d82d",
        "legacy NewJob payload hash v2 must not change (K-24)"
    );
}

// ── Criterion 2 + 4: explicit v0.4 is used and reported ──────────────────────

#[test]
fn criterion2_explicit_v04_is_used_and_reported_vs_v03() {
    let clock = FixedClock::new(utc_from_text("2026-04-14T00:00:00Z").unwrap());
    let v4_cfg = load_venue_holidays_config_from_str(CAL_V4_TOML).unwrap();
    assert_eq!(v4_cfg.version, VENUE_CALENDAR_EXNESS_V4_VERSION);

    // v0.4 explicit: Friday summer 2026-04-10 missing 21:00 is outside the summer
    // session (close 20:58:59) -> explained, COMPLETE/FRESH.
    let dir4 = tempfile::tempdir().unwrap();
    let db4 = dir4.path().join("v04.sqlite");
    let out4 = run_v04_backfill(&db4, &clock);
    assert!(report_has(
        &out4.report,
        &format!("venue_calendar_version={}", v4_cfg.version)
    ));
    assert!(report_has(
        &out4.report,
        &format!("venue_calendar_sha256={}", v4_cfg.sha256)
    ));
    let out_json4: Value = serde_json::from_str(&out4.output_json).unwrap();
    assert_eq!(out_json4["venue_calendar_version"], v4_cfg.version);
    assert_eq!(out_json4["venue_calendar_sha256"], v4_cfg.sha256);
    // v0.4: missing Friday 21:00 is outside the summer session -> explained (FRESH/COMPLETE).
    assert_eq!(out_json4["weekday_gap_count"], 0);
    assert_eq!(out_json4["coverage_status"], "COMPLETE");
    assert_eq!(out_json4["trailing_gap"], false);

    // v0.3 explicit on the same fixture: shown as-is; its ±1h shift tolerance also
    // explains the missing 21:00 slot, so it is COMPLETE too. The version/SHA and the
    // winter-Friday contrast below prove that the explicit calendar is actually used.
    let v3_cfg = load_venue_holidays_config_from_str(CAL_V3_TOML).unwrap();
    assert_eq!(v3_cfg.version, VENUE_CALENDAR_EXNESS_VERSION);
    assert_ne!(v4_cfg.sha256, v3_cfg.sha256);
    let dir3 = tempfile::tempdir().unwrap();
    let db3 = dir3.path().join("v03.sqlite");
    let mut store3 = SqliteMarketStore::open(&db3).unwrap();
    let params3 = fx_params(Some(
        calendar_path("venue_calendar.exness_v0_3.toml")
            .display()
            .to_string(),
    ));
    let job3 = submit_and_claim(&mut store3, "p0a26-v03", &params3, "forex", &clock);
    let src3 = CountingExnessSource::new(friday_missing_21_candles());
    let out3 = run_backfill_with_source(
        &job3,
        &mut store3,
        &clock,
        &params3,
        &src3,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
    )
    .expect("v0.3 explicit backfill must succeed");
    assert!(report_has(
        &out3.report,
        &format!("venue_calendar_version={}", v3_cfg.version)
    ));
    assert!(report_has(
        &out3.report,
        &format!("venue_calendar_sha256={}", v3_cfg.sha256)
    ));
    let out_json3: Value = serde_json::from_str(&out3.output_json).unwrap();
    assert_eq!(out_json3["venue_calendar_version"], v3_cfg.version);
    assert_eq!(out_json3["venue_calendar_sha256"], v3_cfg.sha256);
    // v0.3 as-is on the same fixture: its ±1h shift tolerance also explains the missing
    // 21:00 slot, so the gap label is FRESH/COMPLETE too. The calendar actually used is
    // still distinct (version/SHA), and the winter-Friday test below proves a behavioral
    // difference between v0.4 and v0.3.
    assert_eq!(out_json3["weekday_gap_count"], 0);
    assert_eq!(out_json3["coverage_status"], "COMPLETE");
    assert_eq!(out_json3["trailing_gap"], false);
}

fn friday_winter_missing_21_candles() -> Vec<Value> {
    let mut candles = Vec::new();
    for h in 0..=20 {
        candles.push(candle(&format!("2026-12-11T{h:02}:00:00Z")));
    }
    vec![json!({ "candles": candles })]
}

/// Criterion 2 behavior proof (K-46): on Friday winter 2026-12-11 without slot 21:00,
/// explicit v0.4 treats the slot as open (winter close 21:58:59) -> GAP, while explicit
/// v0.3 hides it via ±1h shift tolerance -> COMPLETE. Same fixture, different calendars.
#[test]
fn criterion2_explicit_v04_changes_gap_behavior_vs_v03() {
    let clock = FixedClock::new(utc_from_text("2026-12-14T00:00:00Z").unwrap());
    let mut results = Vec::new();
    for (key, file) in [
        ("p0a26-winter-v04", "venue_calendar.exness_v0_4.toml"),
        ("p0a26-winter-v03", "venue_calendar.exness_v0_3.toml"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(format!("{key}.sqlite"));
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let mut params = fx_params(Some(calendar_path(file).display().to_string()));
        params.from = "2026-12-11T00:00:00Z".to_string();
        params.to = "2026-12-11T23:00:00Z".to_string();
        let job = submit_and_claim(&mut store, key, &params, "forex", &clock);
        let src = CountingExnessSource::new(friday_winter_missing_21_candles());
        let out = run_backfill_with_source(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &fx_condition(),
        )
        .expect("winter explicit backfill must succeed");
        results.push(serde_json::from_str::<Value>(&out.output_json).unwrap());
    }
    let v4 = &results[0];
    let v3 = &results[1];
    assert_eq!(v4["venue_calendar_version"], "exness_calendar_v0.4");
    assert_eq!(v3["venue_calendar_version"], "exness_calendar_v0.3");
    assert_eq!(
        v4["weekday_gap_count"], 1,
        "v0.4 winter Friday missing 21:00 is GAP"
    );
    assert_eq!(v4["coverage_status"], "INCOMPLETE");
    assert_eq!(v4["trailing_gap"], true);
    assert_eq!(
        v3["weekday_gap_count"], 0,
        "v0.3 ±1h shift tolerance hides missing 21:00 (as-is)"
    );
    assert_eq!(v3["coverage_status"], "COMPLETE");
}

// ── PoC: v0.4 vs v0.3 gap quality and v0.4 daily FRESH ───────────────────────

#[test]
fn poc_friday_summer_2026_04_10_v04_derive_fresh() {
    let clock = FixedClock::new(utc_from_text("2026-04-14T00:00:00Z").unwrap());
    let v4_cfg = load_venue_holidays_config_from_str(CAL_V4_TOML).unwrap();
    let dir4 = tempfile::tempdir().unwrap();
    let db4 = dir4.path().join("poc-v04.sqlite");
    let _ = run_v04_backfill(&db4, &clock);

    let v4_out = run_derive_daily(
        &db4,
        &calendar_path("venue_calendar.exness_v0_4.toml"),
        "2026-04-14T00:00:00Z",
    );
    assert!(
        v4_out.status.success(),
        "derive v0.4 stderr: {}",
        String::from_utf8_lossy(&v4_out.stderr)
    );
    let v4_qualities = friday_daily_qualities(&db4, &v4_cfg.sha256);
    assert_eq!(
        v4_qualities.len(),
        2,
        "Bid and Ask daily bars for 2026-04-10"
    );
    assert!(
        v4_qualities.iter().all(|q| *q == DataQuality::Fresh),
        "v0.4 daily bar for 2026-04-10 must be FRESH, got {v4_qualities:?}"
    );

    // Display v0.3 quality as-is on the same fixture.
    let v3_cfg = load_venue_holidays_config_from_str(CAL_V3_TOML).unwrap();
    let dir3 = tempfile::tempdir().unwrap();
    let db3 = dir3.path().join("poc-v03.sqlite");
    let mut store3 = SqliteMarketStore::open(&db3).unwrap();
    let params3 = fx_params(Some(
        calendar_path("venue_calendar.exness_v0_3.toml")
            .display()
            .to_string(),
    ));
    let job3 = submit_and_claim(&mut store3, "p0a26-poc-v03", &params3, "forex", &clock);
    let src3 = CountingExnessSource::new(friday_missing_21_candles());
    run_backfill_with_source(
        &job3,
        &mut store3,
        &clock,
        &params3,
        &src3,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
    )
    .expect("v0.3 explicit backfill must succeed");
    drop(store3);
    let v3_out = run_derive_daily(
        &db3,
        &calendar_path("venue_calendar.exness_v0_3.toml"),
        "2026-04-14T00:00:00Z",
    );
    assert!(
        v3_out.status.success(),
        "derive v0.3 stderr: {}",
        String::from_utf8_lossy(&v3_out.stderr)
    );
    let v3_qualities = friday_daily_qualities(&db3, &v3_cfg.sha256);
    assert_eq!(
        v3_qualities.len(),
        2,
        "Bid and Ask daily bars for 2026-04-10"
    );
    // v0.3 as-is: its ±1h shift tolerance also explains the missing 21:00 slot.
    assert!(
        v3_qualities.iter().all(|q| *q == DataQuality::Fresh),
        "v0.3 daily bar for 2026-04-10 is FRESH as-is (shift tolerance), got {v3_qualities:?}"
    );
}

// ── Criterion 3: invalid explicit calendars fail permanent, no network/bars ──

fn assert_execute_job_rejects(
    params: &BackfillProviderBarsParams,
    market: &str,
    key: &str,
    expected_msg: &str,
) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("reject.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-04-14T00:00:00Z").unwrap());
    let job = submit_and_claim(&mut store, key, params, market, &clock);
    let err = execute_job(&job, &mut store, &clock)
        .expect_err("execute_job must reject invalid explicit calendar config");
    match err {
        JobExecutionError::Failed { class, message } => {
            assert_eq!(class, ErrorClass::Permanent, "must be permanent: {message}");
            assert!(
                message.contains(expected_msg),
                "message must contain {expected_msg:?}: {message}"
            );
        }
        other => panic!("expected permanent failure, got {other:?}"),
    }
    assert_no_stored_data(&store, &job.job_id, key);
}

fn assert_offline_source_zero_requests(
    params: &BackfillProviderBarsParams,
    key: &str,
    expected_msg: &str,
) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("offline-reject.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-04-14T00:00:00Z").unwrap());
    let job = submit_and_claim(&mut store, key, params, "forex", &clock);
    let src = CountingExnessSource::new(friday_missing_21_candles());
    let err = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
    )
    .expect_err("offline backfill must reject invalid explicit calendar config");
    match err {
        JobExecutionError::Failed { class, message } => {
            assert_eq!(class, ErrorClass::Permanent, "must be permanent: {message}");
            assert!(
                message.contains(expected_msg),
                "message must contain {expected_msg:?}: {message}"
            );
        }
        other => panic!("expected permanent failure, got {other:?}"),
    }
    assert_eq!(src.calls.load(Ordering::SeqCst), 0, "zero candle requests");
    assert_no_stored_data(&store, &job.job_id, key);
}

#[test]
fn criterion3_invalid_explicit_paths_fail_permanent_zero_network_zero_bars() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("no-such-calendar.toml");
    let corrupt = temp.path().join("corrupt-calendar.toml");
    std::fs::write(&corrupt, "version = [ this is not valid toml\n").unwrap();
    let valid = calendar_path("venue_calendar.exness_v0_4.toml");
    let escaped = "../config/venue_calendar.exness_v0_4.toml";

    let cases: Vec<(&str, BackfillProviderBarsParams, String)> = vec![
        (
            "missing",
            fx_params(Some(missing.display().to_string())),
            missing.display().to_string(),
        ),
        (
            "corrupt",
            fx_params(Some(corrupt.display().to_string())),
            corrupt.display().to_string(),
        ),
        (
            "uncovered-instrument",
            BackfillProviderBarsParams {
                instrument: "XAUUSD".to_string(),
                ..fx_params(Some(valid.display().to_string()))
            },
            valid.display().to_string(),
        ),
        (
            "uncovered-range",
            BackfillProviderBarsParams {
                from: "2025-09-01T00:00:00Z".to_string(),
                to: "2025-09-02T00:00:00Z".to_string(),
                ..fx_params(Some(valid.display().to_string()))
            },
            valid.display().to_string(),
        ),
        (
            "dotdot",
            fx_params(Some(escaped.to_string())),
            "must not contain '..'".to_string(),
        ),
    ];

    for (name, params, expected) in cases {
        let key_exec = format!("p0a26-invalid-exec-{name}");
        assert_execute_job_rejects(&params, "forex", &key_exec, &expected);
        let key_off = format!("p0a26-invalid-offline-{name}");
        assert_offline_source_zero_requests(&params, &key_off, &expected);
    }
}

#[test]
fn criterion3_binance_rejects_calendar_config_path() {
    let valid = calendar_path("venue_calendar.exness_v0_4.toml");
    let params = binance_params(Some(valid.display().to_string()));
    assert_execute_job_rejects(
        &params,
        "crypto",
        "p0a26-binance-exec",
        "calendar_config_path is only supported for provider 'exness'",
    );

    // Offline binance entry point must also reject before calling the source.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("binance-offline.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let job = submit_and_claim(
        &mut store,
        "p0a26-binance-offline",
        &params,
        "crypto",
        &clock,
    );
    let src = PanicBinanceSource {
        calls: AtomicUsize::new(0),
    };
    let symbol_info = json!({
        "symbol": "BTCUSDT",
        "status": "TRADING",
        "baseAsset": "BTC",
        "quoteAsset": "USDT"
    });
    let err = run_binance_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        &symbol_info,
    )
    .expect_err("offline binance backfill must reject calendar_config_path");
    let msg = format!("{err:?}");
    assert!(msg.contains("Permanent"), "must be permanent: {msg}");
    assert!(
        msg.contains("calendar_config_path is only supported for provider 'exness'"),
        "unexpected message: {msg}"
    );
    assert_eq!(
        src.calls.load(Ordering::SeqCst),
        0,
        "zero binance source calls"
    );
    assert_no_stored_data(&store, &job.job_id, "binance-offline");
}

// ── Relative path resolution and criterion 5 idempotency conflict ────────────

struct CwdGuard {
    old: PathBuf,
}

impl CwdGuard {
    fn new(dir: &Path) -> Self {
        let old = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir).unwrap();
        Self { old }
    }
}

impl Drop for CwdGuard {
    fn drop(&mut self) {
        std::env::set_current_dir(&self.old).unwrap();
    }
}

#[test]
fn relative_calendar_path_resolves_against_cwd() {
    let _lock = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cwd = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(cwd.path().join("config")).unwrap();
    std::fs::write(cwd.path().join("config/my_calendar.toml"), CAL_V4_TOML).unwrap();
    let _guard = CwdGuard::new(cwd.path());

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("relative.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-04-14T00:00:00Z").unwrap());
    let params = fx_params(Some("config/my_calendar.toml".to_string()));
    let job = submit_and_claim(&mut store, "p0a26-relative", &params, "forex", &clock);
    let src = CountingExnessSource::new(friday_missing_21_candles());
    let out = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition(),
    )
    .expect("relative explicit calendar path must resolve against cwd");
    let cfg = load_venue_holidays_config_from_str(CAL_V4_TOML).unwrap();
    let out_json: Value = serde_json::from_str(&out.output_json).unwrap();
    assert_eq!(out_json["venue_calendar_version"], cfg.version);
    assert_eq!(out_json["venue_calendar_sha256"], cfg.sha256);
}

#[test]
fn criterion5_same_idempotency_key_different_calendar_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("idem.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-04-14T00:00:00Z").unwrap());
    let v4 = calendar_path("venue_calendar.exness_v0_4.toml");
    let v3 = calendar_path("venue_calendar.exness_v0_3.toml");
    let key = "p0a26-idem";

    let first = fx_params(Some(v4.display().to_string()));
    let sub = store
        .submit_job(&new_job(key, &first, "forex"), clock.now())
        .unwrap();
    let first_job_id = sub.job.job_id.clone();

    // Same key, same calendar -> existing job returned (not a conflict).
    let again = store
        .submit_job(&new_job(key, &first, "forex"), clock.now())
        .unwrap();
    assert_eq!(again.job.job_id, first_job_id);

    // Same key, different calendar -> idempotency conflict (K-24).
    let second = fx_params(Some(v3.display().to_string()));
    let err = store
        .submit_job(&new_job(key, &second, "forex"), clock.now())
        .expect_err("different calendar under same idempotency key must conflict");
    assert!(
        matches!(err, DomainError::IdempotencyConflict { .. }),
        "expected IdempotencyConflict, got {err:?}"
    );

    // Same key, omitted calendar vs explicit calendar -> conflict as well.
    let omitted = fx_params(None);
    let err = store
        .submit_job(&new_job(key, &omitted, "forex"), clock.now())
        .expect_err("omitted vs explicit calendar under same key must conflict");
    assert!(
        matches!(err, DomainError::IdempotencyConflict { .. }),
        "expected IdempotencyConflict, got {err:?}"
    );
}
