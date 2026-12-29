//! Batch P0A-23 integration tests (`K-47`): pairs without a valid venue calendar mapping
//! covering every requested/processed UTC date must be rejected explicitly in both backfill
//! (`run_backfill_with_source_and_calendar`) and `derive-daily-bars`, while registered pairs,
//! crypto, and `rebuild-from-raw` (including null/empty `historical_calendar` pages) remain
//! unchanged. All fixtures are strictly synthetic.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::{
    exness_listing_id, exness_registration_from_condition, normalize_and_validate_exness_page,
    ExnessBarConditions, ExnessCandlePage, ExnessCandleSource, ExnessClientError,
    HistoricalGapCalendar, EXNESS_PIPELINE_VERSION,
};
use aiges_domain::{
    load_venue_holidays_config_from_str, utc_from_text, AttemptOutcome, BarObservation, BarPeriod,
    BarPeriodUnit, BarPriceBasis, CanonicalInstrument, CanonicalInstrumentId, Clock, ContractType,
    CurrencyCode, DataOriginClass, DataQuality, Decimal, ErrorClass, FixedClock,
    InstrumentRegistration, JobContract, JobScope, JobStatus, JobType, Listing, ListingId,
    MarketClass, NewJob, Observation, ObservationKind, ObservationValue, PriceAdjustmentBasis,
    ProviderId, RawArtifact, Symbol, TimestampSet, VenueHolidayConfig, VenueId, VolumeKind,
};
use aiges_storage::{
    write_raw_payload_file, FinishOutcome, RawPayloadPageRecord, SqliteMarketStore,
};
use aiges_worker::runner::{
    finish_job_result, rebuild_db_from_raw_payloads, run_backfill_with_source_and_calendar,
    BackfillProviderBarsParams, JobExecutionError,
};
use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use rust_decimal_macros::dec;
use serde_json::{json, Value};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn repo_calendar_toml() -> &'static str {
    include_str!("../../../config/venue_calendar.exness_v0_3.toml")
}

fn repo_calendar_cfg() -> VenueHolidayConfig {
    load_venue_holidays_config_from_str(repo_calendar_toml()).expect("repo calendar must load")
}

fn write_calendar_file(dir: &Path, name: &str, toml: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, toml).unwrap();
    p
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

fn format_price(units: i64, digits: u8) -> String {
    let scale = 10_i64.pow(u32::from(digits));
    let whole = units / scale;
    let frac = (units % scale).abs();
    if digits == 0 {
        format!("{whole}")
    } else {
        format!("{whole}.{frac:0width$}", width = usize::from(digits))
    }
}

fn candle_at(time: &str, base_units: i64, digits: u8) -> Value {
    let step = 10_i64.pow(u32::from(digits.saturating_sub(3)));
    let b_o = base_units;
    let b_h = base_units + 5 * step;
    let b_l = base_units - 2 * step;
    let b_c = base_units + 3 * step;
    let spread = step;
    json!({
        "time": time,
        "bid": {
            "open": format_price(b_o, digits),
            "high": format_price(b_h, digits),
            "low": format_price(b_l, digits),
            "close": format_price(b_c, digits)
        },
        "ask": {
            "open": format_price(b_o + spread, digits),
            "high": format_price(b_h + spread, digits),
            "low": format_price(b_l + spread, digits),
            "close": format_price(b_c + spread, digits)
        },
        "volume": 100
    })
}

fn fx_condition(category: &str, base: &str, quote: &str, digits: u8) -> Value {
    json!({
        "category": category,
        "base_currency": base,
        "quote_currency": quote,
        "point_digits": digits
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
    market: &str,
    params: &BackfillProviderBarsParams,
    clock: &dyn Clock,
) -> JobContract {
    let new_job = NewJob {
        job_type: JobType::BackfillProviderBars,
        scope: JobScope {
            market: market.to_string(),
            instruments: vec![params.instrument.clone()],
            team: "data".to_string(),
            role: "backfill".to_string(),
            priority: 0,
            priority_reason: "P0A-23 test".to_string(),
            requester: "test".to_string(),
        },
        input_refs: vec!["provider:exness:synthetic".to_string()],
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

fn assert_backfill_left_nothing(
    store: &SqliteMarketStore,
    dir: &Path,
    job: &JobContract,
    src: &CountingSource,
) {
    assert_eq!(
        src.calls.load(Ordering::SeqCst),
        0,
        "no candle request may be made before calendar validation"
    );
    assert_eq!(
        store.intraday_db_bar_counts().unwrap(),
        (0, 0),
        "no intraday bars may be stored when calendar validation rejects"
    );
    assert!(
        store.list_raw_payload_pages().unwrap().is_empty(),
        "no raw payload page may be stored when calendar validation rejects"
    );
    assert!(
        store.list_raw_payloads().unwrap().is_empty(),
        "no raw payload may be stored when calendar validation rejects"
    );
    assert!(
        store
            .load_backfill_checkpoint(&job.job_id)
            .unwrap()
            .is_none(),
        "no checkpoint may be stored when calendar validation rejects"
    );
    let raw_dir = dir.join("raw");
    if raw_dir.exists() {
        assert!(
            std::fs::read_dir(&raw_dir).unwrap().next().is_none(),
            "raw directory must stay empty when calendar validation rejects"
        );
    }
}

fn ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn make_fx_reg(symbol: &str, quote: &str) -> InstrumentRegistration {
    let (_, lid) = exness_listing_id(symbol).unwrap();
    let cid = CanonicalInstrumentId::new(&format!("forex:{symbol}")).unwrap();
    InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: cid.clone(),
            market_class: MarketClass::Forex,
            underlying: None,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id: lid,
            canonical_instrument_id: cid,
            venue_id: VenueId::new("EXNESS").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new(symbol).unwrap(),
            segment: Some(aiges_domain::VenueSegment::new("SPOT").unwrap()),
            price_currency: CurrencyCode::new(quote).unwrap(),
            settlement_currency: CurrencyCode::new(quote).unwrap(),
            contract_type: ContractType::Cfd,
            valid_from: None,
            valid_to: None,
        },
        name: None,
        equity: None,
        delisting_or_maturity_date: None,
        source_product: "bars_h1".into(),
    }
}

fn make_h1_obs(
    listing_id: &ListingId,
    start: DateTime<Utc>,
    basis: BarPriceBasis,
    quote: &str,
    rec: DateTime<Utc>,
) -> Observation {
    let end = start + Duration::hours(1);
    let o = dec!(1.10000) + Decimal::new(i64::from(start.hour()), 4);
    let mut timestamps = TimestampSet::received(rec);
    timestamps.valid_from = Some(start);
    timestamps.valid_to = Some(end);
    timestamps.available_at = Some(end);
    timestamps.event_time = Some(start);
    Observation {
        listing_id: listing_id.clone(),
        kind: ObservationKind::Bar(BarObservation {
            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
            price_basis: ObservationValue::present(basis),
            adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
            open: ObservationValue::present(o),
            high: ObservationValue::present(o + dec!(0.0050)),
            low: ObservationValue::present(o - dec!(0.0020)),
            close: ObservationValue::present(o + dec!(0.0010)),
            volume: ObservationValue::present(dec!(100)),
            volume_kind: ObservationValue::present(VolumeKind::Tick),
            turnover: ObservationValue::missing("not_applicable"),
            trade_count: ObservationValue::present(10),
        }),
        unit: ObservationValue::present(CurrencyCode::new(quote).unwrap()),
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        timestamps,
        raw_reference: ObservationValue::missing("synthetic"),
    }
}

fn seed_h1_bars(
    store: &mut SqliteMarketStore,
    run_id: &str,
    reg: &InstrumentRegistration,
    quote: &str,
    starts: &[DateTime<Utc>],
    rec: DateTime<Utc>,
) {
    let mut obs = Vec::with_capacity(starts.len() * 2);
    for &s in starts {
        obs.push(make_h1_obs(
            &reg.listing.listing_id,
            s,
            BarPriceBasis::Bid,
            quote,
            rec,
        ));
        obs.push(make_h1_obs(
            &reg.listing.listing_id,
            s,
            BarPriceBasis::Ask,
            quote,
            rec,
        ));
    }
    let art = RawArtifact {
        artifact_id: format!("art-{run_id}"),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: format!("{run_id}.json"),
        file_size_bytes: 2,
        sha256_hex: "0".repeat(64),
        origin_class: DataOriginClass::SyntheticFixture,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec![],
    };
    store
        .persist_intraday_page(
            run_id,
            "p0a23-synthetic",
            DataOriginClass::SyntheticFixture,
            rec,
            &art,
            reg,
            "H1",
            &obs,
            &[],
            None,
        )
        .unwrap();
}

fn derived_bar_row_count(db_path: &Path, listing_id: &ListingId) -> usize {
    let cal_sha = repo_calendar_cfg().sha256;
    let store = SqliteMarketStore::open_existing_read_only(db_path).unwrap();
    store
        .load_derived_daily_bars(
            listing_id,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal_sha,
        )
        .unwrap()
        .len()
}

fn run_derive_cli(
    db: &Path,
    instrument: &str,
    weekend_rule: &str,
    cal_path: Option<&Path>,
    now_utc: &str,
) -> Output {
    let mut cmd = Command::new(bin_path());
    cmd.args([
        "derive-daily-bars",
        "--db",
        db.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        instrument,
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        weekend_rule,
        "--now-utc",
        now_utc,
    ]);
    if let Some(p) = cal_path {
        cmd.args(["--calendar-config", p.to_str().unwrap()]);
    }
    cmd.output().unwrap()
}

fn calendar_with_eurusd_validity_ended() -> String {
    repo_calendar_toml().replace(
        "[[regular_week]]\ninstruments = [\"EURUSD\", \"GBPUSD\", \"USDJPY\", \"USDCAD\", \"USDCHF\", \"NZDUSD\"]\nvalid_from = \"2019-03-25\"",
        "[[regular_week]]\ninstruments = [\"GBPUSD\", \"USDJPY\", \"USDCAD\", \"USDCHF\", \"NZDUSD\"]\nvalid_from = \"2019-03-25\"",
    ) + r#"

[[regular_week]]
instruments = ["EURUSD"]
valid_from = "2019-03-25"
valid_to = "2025-12-31"
evidence_from = "2026-12-20"
source = "synthetic_test_bounded"
observed_utc = "2026-12-20T03:41:04Z"
sessions = [
  { weekday = "Sun", open_utc = "22:05:00", close_utc = "23:59:59" },
  { weekday = "Mon", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Tue", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Wed", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Thu", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Fri", open_utc = "00:00:00", close_utc = "21:58:59" },
]
"#
}

fn calendar_with_eurusd_interior_gap() -> String {
    repo_calendar_toml().replace(
        "[[regular_week]]\ninstruments = [\"EURUSD\", \"GBPUSD\", \"USDJPY\", \"USDCAD\", \"USDCHF\", \"NZDUSD\"]\nvalid_from = \"2019-03-25\"",
        "[[regular_week]]\ninstruments = [\"GBPUSD\", \"USDJPY\", \"USDCAD\", \"USDCHF\", \"NZDUSD\"]\nvalid_from = \"2019-03-25\"",
    ) + r#"

[[regular_week]]
instruments = ["EURUSD"]
valid_from = "2019-03-25"
valid_to = "2022-12-31"
evidence_from = "2026-12-20"
source = "synthetic_test_part1"
observed_utc = "2026-12-20T03:41:04Z"
sessions = [
  { weekday = "Sun", open_utc = "22:05:00", close_utc = "23:59:59" },
  { weekday = "Mon", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Tue", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Wed", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Thu", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Fri", open_utc = "00:00:00", close_utc = "21:58:59" },
]

[[regular_week]]
instruments = ["EURUSD"]
valid_from = "2023-01-05"
evidence_from = "2026-12-20"
source = "synthetic_test_part2"
observed_utc = "2026-12-20T03:41:04Z"
sessions = [
  { weekday = "Sun", open_utc = "22:05:00", close_utc = "23:59:59" },
  { weekday = "Mon", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Tue", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Wed", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Thu", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Fri", open_utc = "00:00:00", close_utc = "21:58:59" },
]
"#
}

fn weekend_monday_candles(base_units: i64, digits: u8) -> Vec<Value> {
    let mut rows = vec![
        candle_at("2026-12-11T21:00:00Z", base_units, digits),
        candle_at("2026-12-13T22:00:00Z", base_units, digits),
        candle_at("2026-12-13T23:00:00Z", base_units, digits),
    ];
    for hr in 0..24 {
        let t = format!("2026-12-14T{hr:02}:00:00Z");
        rows.push(candle_at(&t, base_units + i64::from(hr), digits));
    }
    vec![json!({ "candles": rows })]
}

fn weekend_candles_dec_2018() -> Vec<Value> {
    vec![json!({
        "candles": [
            candle_at("2018-12-07T21:00:00Z", 113_800, 5),
            candle_at("2018-12-09T22:00:00Z", 113_810, 5),
            candle_at("2018-12-09T23:00:00Z", 113_820, 5),
            candle_at("2018-12-10T00:00:00Z", 113_830, 5),
            candle_at("2018-12-10T01:00:00Z", 113_840, 5),
        ]
    })]
}

/// Criteria 1, 3, 6 & Mutation M1, M4, M7: unregistered forex pair (`EURGBP`) backfill must fail
/// permanently before any candle request, persist nothing, and name pair, calendar version, and
/// unregistered reason.
#[test]
fn criterion1_3_6_backfill_unregistered_eurgbp_fails_permanently_before_request() {
    let cfg = repo_calendar_cfg();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("unregistered.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURGBP".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-11T21:00:00Z".to_string(),
        to: "2026-12-14T01:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let job = submit_and_claim(&mut store, "p0a23-bf-eurgbp", "forex", &params, &clock);
    let src = CountingSource::new(weekend_monday_candles(85_000, 5));
    let res = run_backfill_with_source_and_calendar(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_condition("Minors", "EUR", "GBP", 5),
        Some(&cfg),
    );
    let err = match res {
        Ok(out) => panic!(
            "EURGBP backfill must fail permanently, got Ok: {:?}",
            out.report.findings
        ),
        Err(e) => e,
    };
    let msg = match &err {
        JobExecutionError::Failed { class, message } => {
            assert_eq!(
                *class,
                ErrorClass::Permanent,
                "unregistered pair failure must be permanent: {message}"
            );
            message.clone()
        }
        other => panic!("expected Failed(Permanent), got {other:?}"),
    };
    assert!(msg.contains("EURGBP"), "error must name pair EURGBP: {msg}");
    assert!(
        msg.contains("exness_calendar_v0.3"),
        "error must name calendar version: {msg}"
    );
    assert!(
        msg.to_lowercase().contains("not registered"),
        "error must state pair is not registered: {msg}"
    );
    assert_backfill_left_nothing(&store, dir.path(), &job, &src);

    let outcome = finish_job_result(&mut store, &job, Err(err), &clock).unwrap();
    assert_eq!(outcome, FinishOutcome::Recorded);
    let final_job = store.get_job(&job.job_id).unwrap().unwrap();
    assert_eq!(final_job.status, JobStatus::Failed);
    let attempts = store.load_job_attempts(&job.job_id).unwrap();
    assert_eq!(
        attempts.last().unwrap().outcome,
        Some(AttemptOutcome::FailedPermanent)
    );
}

/// Criteria 2, 3, 6 & Mutation M1, M3, M4, M7: registered pair (`EURUSD`) backfill outside
/// calendar validity (full range before `valid_from`, partial at start, partial at end, and
/// interior gap) must reject the entire range permanently before any candle request.
#[test]
fn criterion2_3_6_backfill_out_of_validity_full_and_partial_fail_before_request() {
    let repo_cfg = repo_calendar_cfg();
    let ended_cfg =
        load_venue_holidays_config_from_str(&calendar_with_eurusd_validity_ended()).unwrap();
    let gap_cfg =
        load_venue_holidays_config_from_str(&calendar_with_eurusd_interior_gap()).unwrap();

    let cases = vec![
        (
            "full-before-valid-from",
            &repo_cfg,
            "2018-12-07T21:00:00Z",
            "2018-12-10T01:00:00Z",
            "2018-12-07",
            weekend_candles_dec_2018(),
        ),
        (
            "partial-at-start",
            &repo_cfg,
            "2019-03-20T00:00:00Z",
            "2019-03-27T00:00:00Z",
            "2019-03-20",
            vec![json!({ "candles": [candle_at("2019-03-25T00:00:00Z", 113_000, 5)] })],
        ),
        (
            "partial-at-end",
            &ended_cfg,
            "2025-12-20T00:00:00Z",
            "2026-01-05T00:00:00Z",
            "2026-01-01",
            vec![json!({ "candles": [candle_at("2025-12-22T00:00:00Z", 108_000, 5)] })],
        ),
        (
            "interior-gap",
            &gap_cfg,
            "2022-12-25T00:00:00Z",
            "2023-01-10T00:00:00Z",
            "2023-01-01",
            vec![json!({ "candles": [candle_at("2022-12-26T00:00:00Z", 106_000, 5)] })],
        ),
    ];

    for (label, cfg, from, to, expected_date, pages) in cases {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(format!("{label}.sqlite"));
        let mut store = SqliteMarketStore::open(&db).unwrap();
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
        let job = submit_and_claim(
            &mut store,
            &format!("p0a23-bf-{label}"),
            "forex",
            &params,
            &clock,
        );
        let src = CountingSource::new(pages);
        let res = run_backfill_with_source_and_calendar(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &fx_condition("Majors", "EUR", "USD", 5),
            Some(cfg),
        );
        let err = match res {
            Ok(out) => panic!(
                "[{label}] EURUSD backfill {from}..={to} must fail, got Ok: {:?}",
                out.report.findings
            ),
            Err(e) => e,
        };
        let msg = match &err {
            JobExecutionError::Failed { class, message } => {
                assert_eq!(*class, ErrorClass::Permanent, "[{label}] {message}");
                message.clone()
            }
            other => panic!("[{label}] expected Failed(Permanent), got {other:?}"),
        };
        assert!(msg.contains("EURUSD"), "[{label}] missing pair: {msg}");
        assert!(
            msg.contains("exness_calendar_v0.3"),
            "[{label}] missing calendar version: {msg}"
        );
        assert!(
            msg.contains(expected_date),
            "[{label}] missing first uncovered date {expected_date}: {msg}"
        );
        assert_backfill_left_nothing(&store, dir.path(), &job, &src);

        let outcome = finish_job_result(&mut store, &job, Err(err), &clock).unwrap();
        assert_eq!(outcome, FinishOutcome::Recorded);
        let final_job = store.get_job(&job.job_id).unwrap().unwrap();
        assert_eq!(final_job.status, JobStatus::Failed);
        let attempts = store.load_job_attempts(&job.job_id).unwrap();
        assert_eq!(
            attempts.last().unwrap().outcome,
            Some(AttemptOutcome::FailedPermanent)
        );
    }
}

/// Criteria 4, 6 & Mutation M2, M7: `derive-daily-bars` CLI rejects unregistered pair `EURGBP`
/// with non-zero exit code, writes zero rows, and names pair, calendar version, and reason.
#[test]
fn criterion4_6_derive_daily_bars_unregistered_eurgbp_exits_nonzero_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("derive_eurgbp.sqlite");
    let cal_path = write_calendar_file(dir.path(), "cal.toml", repo_calendar_toml());
    let reg = make_fx_reg("EURGBP", "GBP");
    let starts: Vec<DateTime<Utc>> = (0..24)
        .map(|h| {
            NaiveDate::from_ymd_opt(2024, 11, 4)
                .unwrap()
                .and_hms_opt(h, 0, 0)
                .unwrap()
                .and_utc()
        })
        .collect();
    {
        let mut store = SqliteMarketStore::open(&db).unwrap();
        seed_h1_bars(
            &mut store,
            "run-eurgbp",
            &reg,
            "GBP",
            &starts,
            ts("2024-11-10T00:00:00Z"),
        );
    }
    let out = run_derive_cli(
        &db,
        "EURGBP",
        "merge_sunday_into_monday",
        Some(&cal_path),
        "2024-11-10T00:00:00Z",
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !out.status.success(),
        "derive-daily-bars EURGBP must exit non-zero, got {:?}; stdout={stdout}; stderr={stderr}",
        out.status
    );
    assert!(
        stderr.contains("EURGBP"),
        "stderr must name EURGBP: {stderr}"
    );
    assert!(
        stderr.contains("exness_calendar_v0.3"),
        "stderr must name calendar version: {stderr}"
    );
    assert!(
        stderr.to_lowercase().contains("not registered"),
        "stderr must state pair is not registered: {stderr}"
    );
    assert_eq!(
        derived_bar_row_count(&db, &reg.listing.listing_id),
        0,
        "no derived_daily_bars rows may be written on rejection"
    );
}

/// Criteria 5, 6 & Mutation M2, M3, M7: `derive-daily-bars` CLI rejects `EURUSD` when any H1 bar
/// falls outside calendar validity (full Dec 2018, partial start, partial end, interior gap),
/// exits non-zero, writes zero rows, and names pair, calendar version, and first uncovered date.
#[test]
fn criterion5_6_derive_daily_bars_h1_outside_validity_exits_nonzero_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let repo_cal_path = write_calendar_file(dir.path(), "repo_cal.toml", repo_calendar_toml());
    let ended_cal_path = write_calendar_file(
        dir.path(),
        "ended_cal.toml",
        &calendar_with_eurusd_validity_ended(),
    );
    let gap_cal_path = write_calendar_file(
        dir.path(),
        "gap_cal.toml",
        &calendar_with_eurusd_interior_gap(),
    );

    let cases = vec![
        (
            "full-dec-2018",
            repo_cal_path.clone(),
            vec![
                ts("2018-12-10T00:00:00Z"),
                ts("2018-12-10T01:00:00Z"),
                ts("2018-12-11T00:00:00Z"),
            ],
            "2018-12-10",
            "2018-12-15T00:00:00Z",
        ),
        (
            "partial-start",
            repo_cal_path,
            vec![
                ts("2019-03-24T22:00:00Z"),
                ts("2019-03-24T23:00:00Z"),
                ts("2019-03-25T00:00:00Z"),
                ts("2019-03-25T01:00:00Z"),
            ],
            "2019-03-24",
            "2019-03-30T00:00:00Z",
        ),
        (
            "partial-end",
            ended_cal_path,
            vec![ts("2025-12-30T00:00:00Z"), ts("2026-01-02T00:00:00Z")],
            "2026-01-01",
            "2026-01-10T00:00:00Z",
        ),
        (
            "interior-gap",
            gap_cal_path,
            vec![ts("2022-12-30T00:00:00Z"), ts("2023-01-06T00:00:00Z")],
            "2023-01-01",
            "2023-01-15T00:00:00Z",
        ),
    ];

    for (label, cal_path, starts, expected_date, now_utc) in cases {
        let db = dir.path().join(format!("derive_{label}.sqlite"));
        let reg = make_fx_reg("EURUSD", "USD");
        {
            let mut store = SqliteMarketStore::open(&db).unwrap();
            seed_h1_bars(&mut store, label, &reg, "USD", &starts, ts(now_utc));
        }
        let out = run_derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal_path),
            now_utc,
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            !out.status.success(),
            "[{label}] derive-daily-bars EURUSD must exit non-zero, got {:?}; stdout={stdout}; stderr={stderr}",
            out.status
        );
        assert!(
            stderr.contains("EURUSD"),
            "[{label}] missing pair: {stderr}"
        );
        assert!(
            stderr.contains("exness_calendar_v0.3"),
            "[{label}] missing calendar version: {stderr}"
        );
        assert!(
            stderr.contains(expected_date),
            "[{label}] missing first uncovered date {expected_date}: {stderr}"
        );
        assert_eq!(
            derived_bar_row_count(&db, &reg.listing.listing_id),
            0,
            "[{label}] no derived_daily_bars rows may be written"
        );
    }
}

/// Criterion 7: all seven registered forex pairs continue to succeed in both backfill and
/// `derive-daily-bars` with identical bars, labels, and digests. Also verifies boundary
/// `2019-03-25` and unrecorded closure `2023-12-25` (remains `GAP`, not rejected).
#[test]
fn criterion7_seven_registered_forex_pairs_match_pre_change_baseline() {
    let cfg = repo_calendar_cfg();
    let dir = tempfile::tempdir().unwrap();
    let cal_path = write_calendar_file(dir.path(), "repo_cal.toml", repo_calendar_toml());
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());

    struct FxPairBaseline {
        sym: &'static str,
        base: &'static str,
        quote: &'static str,
        base_units: i64,
        digits: u8,
        expected_full_digest: &'static str,
        expected_market_digest: &'static str,
        expected_derived_digest: &'static str,
    }
    let pairs: &[FxPairBaseline] = &[
        FxPairBaseline {
            sym: "EURUSD",
            base: "EUR",
            quote: "USD",
            base_units: 105_000,
            digits: 5,
            expected_full_digest:
                "fbb9848dd6af7502cabbde2ea9b46c741284532cf9b9449c82a71aaa393e618f",
            expected_market_digest:
                "c3c116712584b83eb586694826c619a01190cb4212b4e5f8e0c3e5006a92788c",
            expected_derived_digest:
                "d4ec697e105ef9d20d85f85f9ce4c16658c56c5eb2980f9ec63b26e47e4e9b37",
        },
        FxPairBaseline {
            sym: "GBPUSD",
            base: "GBP",
            quote: "USD",
            base_units: 125_000,
            digits: 5,
            expected_full_digest:
                "6d2ead1ed2552067c0824145750bcc8f161a072da45d4dc6888801b309d3a4d0",
            expected_market_digest:
                "ef192572d87e9dfcadd8cea38dc515fb8aa3c07c4a007d133da05fe656833726",
            expected_derived_digest:
                "b3039fd055a6c8e6d466c30c59c201c8090f9216ecb39e426074d8b4c89764eb",
        },
        FxPairBaseline {
            sym: "USDJPY",
            base: "USD",
            quote: "JPY",
            base_units: 150_000,
            digits: 3,
            expected_full_digest:
                "0a67c34f866224097f8ee18139eacc584516cd7521829efb2e06a7500bf42033",
            expected_market_digest:
                "9cdeccb68785e01a2b8954530b2621e6591c324305814f9ce00f0b37075af738",
            expected_derived_digest:
                "836a5b53ea835d5aceb91213c46a135871392d63ad3f377dd917af8be9ae96bb",
        },
        FxPairBaseline {
            sym: "AUDUSD",
            base: "AUD",
            quote: "USD",
            base_units: 65_000,
            digits: 5,
            expected_full_digest:
                "9dafd7583abee7fb1f13d5b19fba267c5ebb57b2b8deca977a21270c727a6bf0",
            expected_market_digest:
                "d9de68c0b3d0f4e165f0e9cc460138f612ae6bac221bb4fd152a243f2a034b21",
            expected_derived_digest:
                "e5b923ac5fe54ae580f54e2306c094ba92c957acc0166fd2dded6d2d991e5638",
        },
        FxPairBaseline {
            sym: "USDCAD",
            base: "USD",
            quote: "CAD",
            base_units: 140_000,
            digits: 5,
            expected_full_digest:
                "9f08c70e8710b7d64e7d9744b66191562fc4b19494c655e70cc8ec58c1d7b08a",
            expected_market_digest:
                "626f5a326b75d3a428eb5bb10a5d8735a6ffcfd8ee32309d273c456983f1cac9",
            expected_derived_digest:
                "ab809a88e68aa7260460433dede27c7599daa4c8a6a431e0ef5a3eccdda596cb",
        },
        FxPairBaseline {
            sym: "USDCHF",
            base: "USD",
            quote: "CHF",
            base_units: 88_000,
            digits: 5,
            expected_full_digest:
                "0722438b3ed284b321ec010f9ed36b50b05e4761d675dd375b0ed1d00a39e9dd",
            expected_market_digest:
                "07a8388fe98db043ae05a81339b19b8f89701b5d410ede1d36fd281165765741",
            expected_derived_digest:
                "7f2d3d3d3993620d408353e4490fcfcc626bd952b5a652273dd2fc0333df0530",
        },
        FxPairBaseline {
            sym: "NZDUSD",
            base: "NZD",
            quote: "USD",
            base_units: 58_000,
            digits: 5,
            expected_full_digest:
                "a0bfb5477aba815d4c672423345b659183e9833a61d407e88f06834dbc1b8ea9",
            expected_market_digest:
                "7745de512fcf6c415ba7c2349bc8d1c5873477e3232a0db70a18aa0d0a613fb0",
            expected_derived_digest:
                "9f038f8b03001246aa15ca981672021af9de9e3f549bfd730e594fde237bc0a4",
        },
    ];

    for &FxPairBaseline {
        sym,
        base,
        quote,
        base_units,
        digits,
        expected_full_digest,
        expected_market_digest,
        expected_derived_digest,
    } in pairs
    {
        let db = dir.path().join(format!("{sym}.sqlite"));
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let params = BackfillProviderBarsParams {
            provider: "exness".to_string(),
            instrument: sym.to_string(),
            timeframe: "H1".to_string(),
            from: "2026-12-11T21:00:00Z".to_string(),
            to: "2026-12-14T23:00:00Z".to_string(),
            count_per_page: 50,
            calendar_config_path: None,
        };
        let job = submit_and_claim(
            &mut store,
            &format!("p0a23-fx-{sym}"),
            "forex",
            &params,
            &clock,
        );
        let src = CountingSource::new(weekend_monday_candles(base_units, digits));
        run_backfill_with_source_and_calendar(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &fx_condition("Majors", base, quote, digits),
            Some(&cfg),
        )
        .unwrap_or_else(|e| panic!("{sym} backfill must succeed: {e:?}"));

        let (_, lid) = exness_listing_id(sym).unwrap();
        let bar_counts = store.intraday_db_bar_counts().unwrap();
        let full_digest = store.intraday_db_canonical_digest().unwrap();
        let market_digest = store.intraday_db_market_data_digest().unwrap();
        let intraday_rows = store.load_intraday_bars(&lid, "H1").unwrap();
        let intraday_labels: Vec<(String, String, DataQuality)> = intraday_rows
            .iter()
            .map(|r| {
                (
                    r.period_start.clone(),
                    r.price_basis.as_str().to_string(),
                    r.data_quality,
                )
            })
            .collect();
        drop(store);

        let out = run_derive_cli(
            &db,
            sym,
            "merge_sunday_into_monday",
            Some(&cal_path),
            "2026-12-15T01:00:00Z",
        );
        assert!(
            out.status.success(),
            "{sym} derive-daily-bars must succeed; stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let ro = SqliteMarketStore::open_existing_read_only(&db).unwrap();
        let derived_rows = ro
            .load_derived_daily_bars(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                &cfg.sha256,
            )
            .unwrap();
        let derived_digest = ro
            .derived_daily_bars_canonical_digest(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                &cfg.sha256,
            )
            .unwrap();
        let derived_labels: Vec<(String, String, DataQuality, Option<String>)> = derived_rows
            .iter()
            .map(|r| {
                (
                    r.trade_date.to_string(),
                    r.price_basis.as_str().to_string(),
                    r.data_quality,
                    r.gap_basis.clone(),
                )
            })
            .collect();
        println!(
            "BASELINE_FX|{sym}|bars={bar_counts:?}|full={full_digest}|market={market_digest}|derived_count={}|derived_digest={derived_digest}|derived_labels={derived_labels:?}|open_sun_bid={:?}",
            derived_rows.len(),
            intraday_labels.iter().find(|(t, b, _)| t == "2026-12-13T22:00:00.000000Z" && b == "bid").map(|x| x.2)
        );
        assert_eq!(bar_counts, (54, 54), "{sym} intraday bar counts");
        assert_eq!(
            full_digest, expected_full_digest,
            "{sym} intraday full digest"
        );
        assert_eq!(
            market_digest, expected_market_digest,
            "{sym} intraday market data digest"
        );
        assert_eq!(
            intraday_labels
                .iter()
                .find(|(t, b, _)| t == "2026-12-13T22:00:00.000000Z" && b == "bid")
                .map(|x| x.2),
            Some(DataQuality::Fresh)
        );
        assert_eq!(derived_rows.len(), 4, "{sym} derived bar count");
        assert_eq!(
            derived_digest, expected_derived_digest,
            "{sym} derived daily canonical digest"
        );
        assert_eq!(
            derived_labels,
            vec![
                (
                    "2026-12-11".to_string(),
                    "ask".to_string(),
                    DataQuality::Gap,
                    Some("regular_week_extrapolated".to_string())
                ),
                (
                    "2026-12-11".to_string(),
                    "bid".to_string(),
                    DataQuality::Gap,
                    Some("regular_week_extrapolated".to_string())
                ),
                (
                    "2026-12-14".to_string(),
                    "ask".to_string(),
                    DataQuality::Fresh,
                    Some("regular_week_extrapolated".to_string())
                ),
                (
                    "2026-12-14".to_string(),
                    "bid".to_string(),
                    DataQuality::Fresh,
                    Some("regular_week_extrapolated".to_string())
                ),
            ],
            "{sym} derived daily labels"
        );
    }

    // Boundary check: EURUSD starting exactly on 2019-03-25 (Monday) must succeed in both paths,
    // even though merge_sunday_into_monday's day_window reaches back to 2019-03-24.
    {
        let db = dir.path().join("EURUSD_boundary_20190325.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let params = BackfillProviderBarsParams {
            provider: "exness".to_string(),
            instrument: "EURUSD".to_string(),
            timeframe: "H1".to_string(),
            from: "2019-03-25T00:00:00Z".to_string(),
            to: "2019-03-25T23:00:00Z".to_string(),
            count_per_page: 50,
            calendar_config_path: None,
        };
        let job = submit_and_claim(&mut store, "p0a23-eurusd-bday", "forex", &params, &clock);
        let rows: Vec<Value> = (0..24)
            .map(|h| {
                candle_at(
                    &format!("2019-03-25T{h:02}:00:00Z"),
                    113_000 + i64::from(h),
                    5,
                )
            })
            .collect();
        let src = CountingSource::new(vec![json!({ "candles": rows })]);
        run_backfill_with_source_and_calendar(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &fx_condition("Majors", "EUR", "USD", 5),
            Some(&cfg),
        )
        .expect("EURUSD starting on 2019-03-25 must succeed");
        drop(store);

        let out = run_derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal_path),
            "2019-03-26T01:00:00Z",
        );
        assert!(
            out.status.success(),
            "derive-daily-bars EURUSD on 2019-03-25 must succeed; stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Unrecorded closure check: 2023-12-25 is absent from closures[] but covered by regular_week,
    // so both paths must accept it and leave the unrecorded holiday gap labelled GAP.
    {
        let db = dir.path().join("EURUSD_xmas_2023.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let params = BackfillProviderBarsParams {
            provider: "exness".to_string(),
            instrument: "EURUSD".to_string(),
            timeframe: "H1".to_string(),
            from: "2023-12-22T21:00:00Z".to_string(),
            to: "2023-12-26T01:00:00Z".to_string(),
            count_per_page: 50,
            calendar_config_path: None,
        };
        let job = submit_and_claim(&mut store, "p0a23-eurusd-x23", "forex", &params, &clock);
        let src = CountingSource::new(vec![json!({
            "candles": [
                candle_at("2023-12-22T21:00:00Z", 110_000, 5),
                candle_at("2023-12-26T00:00:00Z", 110_050, 5),
                candle_at("2023-12-26T01:00:00Z", 110_060, 5),
            ]
        })]);
        run_backfill_with_source_and_calendar(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &fx_condition("Majors", "EUR", "USD", 5),
            Some(&cfg),
        )
        .expect("unrecorded 2023-12-25 closure must not reject EURUSD");
        let (_, lid) = exness_listing_id("EURUSD").unwrap();
        let rows = store.load_intraday_bars(&lid, "H1").unwrap();
        let reopen_bid = rows
            .iter()
            .find(|r| {
                r.period_start == "2023-12-26T00:00:00.000000Z" && r.price_basis.as_str() == "bid"
            })
            .unwrap();
        assert_eq!(reopen_bid.data_quality, DataQuality::Gap);
        drop(store);

        let out = run_derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal_path),
            "2023-12-27T01:00:00Z",
        );
        assert!(
            out.status.success(),
            "derive-daily-bars EURUSD with unrecorded 2023-12-25 closure must succeed; stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// Criterion 8 & Mutation M5: crypto (`BTCUSD`) continues to run without any calendar config in
/// both backfill and `derive-daily-bars`, matching pre-change digests.
#[test]
fn criterion8_crypto_succeeds_without_calendar_in_backfill_and_derive() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let no_cal_cwd = tempfile::tempdir().unwrap();
    let _guard = NoConfigGuard::new(no_cal_cwd.path(), None);

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("crypto.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "BTCUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-13T00:00:00Z".to_string(),
        to: "2026-12-14T23:00:00Z".to_string(),
        count_per_page: 100,
        calendar_config_path: None,
    };
    let job = submit_and_claim(&mut store, "p0a23-crypto-btc", "crypto", &params, &clock);
    let mut candles = Vec::new();
    for day in [13_u32, 14_u32] {
        for hr in 0..24 {
            candles.push(candle_at(
                &format!("2026-12-{day:02}T{hr:02}:00:00Z"),
                8_600_000 + i64::from(day * 100 + hr),
                2,
            ));
        }
    }
    let src = CountingSource::new(vec![json!({ "candles": candles })]);
    run_backfill_with_source_and_calendar(
        &job,
        &mut store,
        &clock,
        &params,
        &src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &crypto_condition(),
        None,
    )
    .expect("crypto backfill must succeed without calendar config (M5)");

    let (_, lid) = exness_listing_id("BTCUSD").unwrap();
    let bar_counts = store.intraday_db_bar_counts().unwrap();
    let full_digest = store.intraday_db_canonical_digest().unwrap();
    let market_digest = store.intraday_db_market_data_digest().unwrap();
    drop(store);

    let out = run_derive_cli(&db, "BTCUSD", "calendar_day", None, "2026-12-15T01:00:00Z");
    assert!(
        out.status.success(),
        "crypto derive-daily-bars must succeed without calendar config (M5); stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ro = SqliteMarketStore::open_existing_read_only(&db).unwrap();
    let derived_rows = ro
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "calendar_day",
            DERIVED_DAILY_ALGORITHM_VERSION,
            aiges_storage::DERIVED_CALENDAR_NOT_APPLICABLE,
        )
        .unwrap();
    let derived_digest = ro
        .derived_daily_bars_canonical_digest(
            &lid,
            "00:00",
            "calendar_day",
            DERIVED_DAILY_ALGORITHM_VERSION,
            aiges_storage::DERIVED_CALENDAR_NOT_APPLICABLE,
        )
        .unwrap();
    println!(
        "BASELINE_CRYPTO|BTCUSD|bars={bar_counts:?}|full={full_digest}|market={market_digest}|derived_count={}|derived_digest={derived_digest}",
        derived_rows.len()
    );
    assert_eq!(bar_counts, (96, 96));
    assert_eq!(
        full_digest,
        "49e7587d94b1b4ea5be29f3fe11a45a918ad07c5a145dccf04f4dd7e8460f151"
    );
    assert_eq!(
        market_digest,
        "d9631b70d93f5c1a9a2823cdd6c281200096a4a65d700d9cb1c4acb7aee75953"
    );
    assert_eq!(derived_rows.len(), 4);
    assert_eq!(
        derived_digest,
        "09b553025209a522ae3f4e3d9ee1b697e8039a602164bb74fc9ed0a73af7e31c"
    );
}

/// Criterion 9 & Mutation M6: `rebuild-from-raw` over old raw pages whose `historical_calendar`
/// is `null` or an empty `HistoricalGapCalendar` must keep succeeding with exact digest and label
/// parity.
#[test]
fn criterion9_rebuild_from_raw_accepts_null_and_empty_historical_calendar() {
    let src_dir = tempfile::tempdir().unwrap();
    let src_db = src_dir.path().join("src_legacy_cal.sqlite");
    let received_at = utc_from_text("2026-12-20T01:00:00Z").unwrap();
    let pages_spec: &[(&str, &str, &str, &str, Value)] = &[
        ("EURUSD", "Majors", "EUR", "USD", json!(null)),
        (
            "EURGBP",
            "Minors",
            "EUR",
            "GBP",
            serde_json::to_value(HistoricalGapCalendar {
                instrument: "EURGBP".to_string(),
                config_version: "exness_calendar_v0.3".to_string(),
                regular_weeks: vec![],
                closures: vec![],
                disable_dst_shift: false,
            })
            .unwrap(),
        ),
    ];

    {
        let mut store = SqliteMarketStore::open(&src_db).unwrap();
        let data_dir = store.require_data_dir().unwrap().to_path_buf();
        for (idx, (sym, cat, base, quote, hist_cal_val)) in pages_spec.iter().enumerate() {
            let cond = fx_condition(cat, base, quote, 5);
            let reg = exness_registration_from_condition(sym, &cond).unwrap();
            let bar_cond =
                ExnessBarConditions::from_provider_condition_with_calendar(&reg, &cond, None)
                    .unwrap();
            let page_json = json!({
                "candles": [
                    candle_at("2026-12-11T21:00:00Z", 105_000, 5),
                    candle_at("2026-12-13T22:00:00Z", 105_010, 5),
                ]
            });
            let raw_bytes = serde_json::to_vec(&page_json).unwrap();
            let raw_payload =
                write_raw_payload_file(&data_dir, "exness", &raw_bytes, received_at).unwrap();
            let mut seen = HashSet::new();
            let mut last_ts = None;
            let norm = normalize_and_validate_exness_page(
                &reg,
                &bar_cond,
                "H1",
                "/v1/market-data/accounts/0/candles?synthetic",
                &raw_bytes,
                &page_json,
                DataOriginClass::SyntheticFixture,
                received_at,
                &mut seen,
                &mut last_ts,
            )
            .unwrap();
            let job_id = aiges_domain::JobId::new(&format!("p0a23-rebuild-{idx}")).unwrap();
            let ctx = json!({
                "from_utc": "2026-12-11T21:00:00.000000Z",
                "to_utc": "2026-12-13T22:00:00.000000Z",
                "cursor_utc": "2026-12-11T21:00:00.000000Z",
                "count_per_page": 10,
                "provider_condition": cond,
                "historical_calendar": hist_cal_val,
            });
            let raw_page = RawPayloadPageRecord {
                job_id: job_id.clone(),
                page_seq: 1,
                provider: "exness".to_string(),
                source_kind: "rest_candles".to_string(),
                instrument: (*sym).to_string(),
                timeframe: "H1".to_string(),
                origin_class: DataOriginClass::SyntheticFixture,
                payload_sha256: raw_payload.payload_sha256.clone(),
                locator_masked: "/v1/market-data/accounts/0/candles?synthetic".to_string(),
                received_at,
                pipeline_version: EXNESS_PIPELINE_VERSION.to_string(),
                request_context_json: serde_json::to_string(&ctx).unwrap(),
            };
            let bars: Vec<_> = norm
                .bars
                .into_iter()
                .map(|mut b| {
                    b.timestamps.valid_to = b.timestamps.available_at;
                    b
                })
                .collect();
            store
                .persist_intraday_page_with_raw(
                    &format!("rebuild-{}", job_id.as_str()),
                    EXNESS_PIPELINE_VERSION,
                    DataOriginClass::SyntheticFixture,
                    received_at,
                    &norm.artifact,
                    &reg,
                    "H1",
                    &bars,
                    &norm.quarantine,
                    None,
                    Some((&raw_payload, &raw_page)),
                )
                .unwrap();
        }
    }

    let dst_dir = tempfile::tempdir().unwrap();
    let dst_db = dst_dir.path().join("rebuilt.sqlite");
    let summary =
        rebuild_db_from_raw_payloads(&src_db, &dst_db, None).expect("rebuild must succeed (M6)");
    assert!(summary.digest_exact_match);
    assert_eq!(summary.pages_replayed, 2);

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
    for sym in ["EURUSD", "EURGBP"] {
        let (_, lid) = exness_listing_id(sym).unwrap();
        let src_rows = src_store.load_intraday_bars(&lid, "H1").unwrap();
        let dst_rows = dst_store.load_intraday_bars(&lid, "H1").unwrap();
        assert_eq!(src_rows.len(), 4);
        assert_eq!(src_rows.len(), dst_rows.len());
        let labels = |rows: &[aiges_storage::StoredIntradayRow]| {
            rows.iter()
                .map(|r| {
                    (
                        r.period_start.clone(),
                        r.price_basis.as_str().to_string(),
                        r.data_quality,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&src_rows), labels(&dst_rows));
        assert!(dst_rows
            .iter()
            .any(|r| r.period_start == "2026-12-13T22:00:00.000000Z"
                && r.data_quality == DataQuality::Gap));
    }
}

/// P0A-23-A1: `valid_to` is inclusive in both paths. A range ending on the last covered day is
/// accepted; one ending a single day later is rejected and names that day.
#[test]
fn valid_to_boundary_is_inclusive_in_backfill_and_derive() {
    let toml = calendar_with_eurusd_validity_ended(); // valid_to = "2025-12-31"
    let cfg = load_venue_holidays_config_from_str(&toml).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cal_path = write_calendar_file(dir.path(), "ended_cal.toml", &toml);
    let clock = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());

    let backfill = |label: &str, to: &str| -> Result<(), String> {
        let db = dir.path().join(format!("backfill_{label}.sqlite"));
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let params = BackfillProviderBarsParams {
            provider: "exness".to_string(),
            instrument: "EURUSD".to_string(),
            timeframe: "H1".to_string(),
            from: "2025-12-29T00:00:00Z".to_string(),
            to: to.to_string(),
            count_per_page: 100,
            calendar_config_path: None,
        };
        let key = format!("p0a23-edge-{label}");
        let job = submit_and_claim(&mut store, &key, "forex", &params, &clock);
        let candles = vec![candle_at("2025-12-29T00:00:00Z", 108_000, 5)];
        let src = CountingSource::new(vec![json!({ "candles": candles })]);
        run_backfill_with_source_and_calendar(
            &job,
            &mut store,
            &clock,
            &params,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &fx_condition("Majors", "EUR", "USD", 5),
            Some(&cfg),
        )
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
    };
    let derive = |label: &str, last_h1: &str| -> Result<(), String> {
        let db = dir.path().join(format!("derive_{label}.sqlite"));
        let now = "2026-01-10T00:00:00Z";
        let starts = [ts("2025-12-30T00:00:00Z"), ts(last_h1)];
        {
            let mut store = SqliteMarketStore::open(&db).unwrap();
            let reg = make_fx_reg("EURUSD", "USD");
            seed_h1_bars(&mut store, label, &reg, "USD", &starts, ts(now));
        }
        let rule = "merge_sunday_into_monday";
        let out = run_derive_cli(&db, "EURUSD", rule, Some(&cal_path), now);
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        }
    };

    backfill("last_day", "2025-12-31T23:00:00Z").expect("backfill up to valid_to must succeed");
    derive("last_day", "2025-12-31T23:00:00Z").expect("H1 on valid_to must be accepted");
    for err in [
        backfill("day_after", "2026-01-01T00:00:00Z").expect_err("backfill past valid_to"),
        derive("day_after", "2026-01-01T00:00:00Z").expect_err("H1 past valid_to"),
    ] {
        assert!(err.contains("EURUSD' on 2026-01-01"), "{err}");
    }
}
