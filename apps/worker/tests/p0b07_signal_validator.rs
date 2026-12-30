//! Acceptance tests for Batch P0B-07 (B-08): pure signal validator, read-only
//! `validate-signals` recomputation checker, and PoC scenarios.
//!
//! Strictly synthetic data only. Never opens `~/.local/share/AIGES`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::{
    load_venue_holidays_config, BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis,
    CanonicalInstrument, CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass,
    DataQuality, Decimal, InstrumentRegistration, Listing, MarketClass, Observation,
    ObservationKind, ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact, Symbol,
    TeamLifecycle, TeamPermission, TeamRecord, TeamRole, TimestampSet, VenueHolidayConfig, VenueId,
    VolumeKind,
};
use aiges_storage::{seed_legacy_v15_option_a_db_for_test, SqliteMarketStore};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal_macros::dec;
use sha2::{Digest, Sha256};

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn ws_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn file_sha256(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    hex::encode(hasher.finalize())
}

fn demo_cal() -> VenueHolidayConfig {
    load_venue_holidays_config(
        &ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml"),
    )
    .unwrap()
}

fn is_demo_trading_day(cal: &VenueHolidayConfig, symbol: &str, d: NaiveDate) -> bool {
    if cal
        .holiday_on(symbol, d)
        .is_some_and(|h| matches!(h.kind, aiges_domain::calendar::VenueClosureKind::FullDay))
    {
        return false;
    }
    matches!(
        d.weekday(),
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri
    )
}

fn h1_slots_for_trading_day(day: NaiveDate) -> Vec<DateTime<Utc>> {
    let mut out = Vec::new();
    match day.weekday() {
        Weekday::Mon => {
            let sun = day - Duration::days(1);
            out.push(sun.and_hms_opt(22, 0, 0).unwrap().and_utc());
            out.push(sun.and_hms_opt(23, 0, 0).unwrap().and_utc());
            for h in 0..24 {
                out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
            }
        }
        Weekday::Tue | Weekday::Wed | Weekday::Thu => {
            for h in 0..24 {
                out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
            }
        }
        Weekday::Fri => {
            for h in 0..22 {
                out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
            }
        }
        _ => {}
    }
    out
}

fn synth_close_for_day(idx: usize) -> Decimal {
    let phase = (idx % 40) as i64;
    let step = if phase < 20 { phase } else { 40 - phase };
    dec!(1.10000) + Decimal::new(step * 20, 5)
}

fn fx_reg(symbol: &str, quote: &str) -> (aiges_domain::ListingId, InstrumentRegistration) {
    let (sym, lid) = exness_listing_id(symbol).unwrap();
    let cid = CanonicalInstrumentId::new(&format!("forex:{sym}")).unwrap();
    let reg = InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: cid.clone(),
            market_class: MarketClass::Forex,
            underlying: None,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id: lid.clone(),
            canonical_instrument_id: cid,
            venue_id: VenueId::new("EXNESS").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new(&sym).unwrap(),
            segment: None,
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
    };
    (lid, reg)
}

/// Seeds a small deterministic synthetic EURUSD H1 DB (2025-01-02..=2025-01-17).
fn seed_small_db(db: &Path) -> aiges_domain::ListingId {
    let cal = demo_cal();
    let (lid, reg) = fx_reg("EURUSD", "USD");
    let start_day = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
    let end_day = NaiveDate::from_ymd_opt(2025, 1, 17).unwrap();
    let mut trading_days = Vec::new();
    let mut cur = start_day;
    while cur <= end_day {
        if is_demo_trading_day(&cal, "EURUSD", cur) {
            trading_days.push(cur);
        }
        cur += Duration::days(1);
    }
    let half_spread = dec!(0.00005);
    let mut obs = Vec::new();
    for (idx, &day) in trading_days.iter().enumerate() {
        let c = synth_close_for_day(idx);
        let h = c + dec!(0.00100);
        let l = c - dec!(0.00100);
        for slot in h1_slots_for_trading_day(day) {
            let slot_end = slot + Duration::hours(1);
            let mut tset = TimestampSet::received(slot_end);
            tset.event_time = Some(slot);
            tset.valid_from = Some(slot);
            tset.valid_to = Some(slot_end);
            tset.available_at = Some(slot_end);
            for (basis, shift) in [
                (BarPriceBasis::Bid, -half_spread),
                (BarPriceBasis::Ask, half_spread),
            ] {
                obs.push(Observation {
                    listing_id: lid.clone(),
                    kind: ObservationKind::Bar(BarObservation {
                        period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                        price_basis: ObservationValue::present(basis),
                        adjustment_basis: ObservationValue::present(
                            PriceAdjustmentBasis::RawUnadjusted,
                        ),
                        open: ObservationValue::present(c + shift),
                        high: ObservationValue::present(h + shift),
                        low: ObservationValue::present(l + shift),
                        close: ObservationValue::present(c + shift),
                        volume: ObservationValue::present(dec!(10)),
                        volume_kind: ObservationValue::present(VolumeKind::Tick),
                        turnover: ObservationValue::not_applicable("fx"),
                        trade_count: ObservationValue::not_applicable("fx"),
                    }),
                    unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
                    availability: None,
                    availability_note: None,
                    data_quality: DataQuality::Fresh,
                    timestamps: tset.clone(),
                    raw_reference: ObservationValue::missing("synthetic"),
                });
            }
        }
    }
    let rec = ts("2025-02-15T00:00:00Z");
    let art = RawArtifact {
        artifact_id: "art-p0b07-synth".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "p0b07_synth.json".into(),
        file_size_bytes: 2,
        sha256_hex: "a".repeat(64),
        origin_class: DataOriginClass::SyntheticFixture,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec!["synthetic test".into()],
    };
    let mut store = SqliteMarketStore::open(db).unwrap();
    store
        .persist_intraday_page(
            "run-p0b07-synth",
            "p0b07-test",
            DataOriginClass::SyntheticFixture,
            rec,
            &art,
            &reg,
            "H1",
            &obs,
            &[],
            None,
        )
        .unwrap();
    let team = TeamRecord {
        team_id: "demo-research".to_string(),
        role: TeamRole::ResearchTeam,
        market_class: MarketClass::Forex,
        allowed_venues: vec!["EXNESS".to_string()],
        allowed_instruments: vec!["*".to_string()],
        permissions: vec![TeamPermission::RunResearch],
        lifecycle: TeamLifecycle::Active,
        rules_version: "p0b07-test-v1".to_string(),
        max_concurrent_jobs: 1,
        last_heartbeat_at: None,
        registered_at: rec,
        updated_at: rec,
    };
    store.register_team(&team, "test", "p0b07 test").unwrap();
    lid
}

fn run_derive(db: &Path) {
    let cal_path = ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml");
    let out = Command::new(bin_path())
        .args([
            "derive-daily-bars",
            "--db",
            db.to_str().unwrap(),
            "--provider",
            "exness",
            "--instrument",
            "EURUSD",
            "--day-boundary-utc",
            "00:00",
            "--weekend-rule",
            "merge_sunday_into_monday",
            "--algorithm-version",
            DERIVED_DAILY_ALGORITHM_VERSION,
            "--calendar-config",
            cal_path.to_str().unwrap(),
            "--now-utc",
            "2026-02-01T00:00:00Z",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "derive-daily-bars failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run_ewmac(db: &Path) {
    let cfg = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let out = Command::new(bin_path())
        .args([
            "run-ewmac",
            "--db",
            db.to_str().unwrap(),
            "--config",
            cfg.to_str().unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            "2025-01-17T00:00:00Z",
            "--team",
            "demo-research",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "run-ewmac failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn build_clean_db(dir: &Path) -> PathBuf {
    let db = dir.join("clean.sqlite");
    let _ = seed_small_db(&db);
    run_derive(&db);
    run_ewmac(&db);
    db
}

fn run_validate(db: &Path) -> std::process::Output {
    Command::new(bin_path())
        .args(["validate-signals", "--db", db.to_str().unwrap()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap()
}

fn stdout_str(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn parse_summary(stdout: &str) -> (usize, usize, usize, usize) {
    let line = stdout
        .lines()
        .find(|l| l.starts_with("SUMMARY "))
        .unwrap_or_else(|| panic!("missing SUMMARY in stdout:\n{stdout}"));
    let mut total = 0;
    let mut reproduced = 0;
    let mut mismatch = 0;
    let mut unverifiable = 0;
    for part in line.split_whitespace().skip(1) {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let n: usize = v.parse().unwrap();
        match k {
            "total" => total = n,
            "reproduced" => reproduced = n,
            "mismatch" => mismatch = n,
            "unverifiable" => unverifiable = n,
            _ => {}
        }
    }
    (total, reproduced, mismatch, unverifiable)
}

#[test]
fn poc1_clean_synthetic_all_decisions_reproduced_and_db_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let db = build_clean_db(dir.path());
    let before = file_sha256(&db);
    let out = run_validate(&db);
    let stdout = stdout_str(&out);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "clean synthetic validation must exit 0:\nstdout={stdout}\nstderr={stderr}"
    );
    let (total, reproduced, mismatch, unverifiable) = parse_summary(&stdout);
    assert!(total >= 10, "expected >=10 decisions, got {total}");
    assert_eq!(reproduced, total, "stdout={stdout}");
    assert_eq!(mismatch, 0);
    assert_eq!(unverifiable, 0);
    assert!(stdout.contains("NULL_AVAILABLE_AT intraday_all=0 intraday_h1=0 derived_daily=0"));
    assert!(stdout.contains("GATE event_gate_time=NOT PROVEN"));
    assert_eq!(before, file_sha256(&db), "validator must not write to DB");
}

#[test]
fn poc2_shifted_available_at_produces_mismatch_and_db_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let clean = build_clean_db(dir.path());
    let db = dir.path().join("shifted.sqlite");
    std::fs::copy(&clean, &db).unwrap();
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "DROP TRIGGER IF EXISTS trg_derived_daily_bars_no_update;
             UPDATE derived_daily_bars
                SET available_at = '2025-01-03T00:00:01.000000Z'
              WHERE trade_date = '2025-01-02';",
        )
        .unwrap();
    }
    let before = file_sha256(&db);
    let out = run_validate(&db);
    let stdout = stdout_str(&out);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "shifted available_at must fail:\nstdout={stdout}\nstderr={stderr}"
    );
    let (total, reproduced, mismatch, unverifiable) = parse_summary(&stdout);
    assert!(mismatch > 0, "expected MISMATCH:\n{stdout}");
    assert_eq!(total, reproduced + mismatch + unverifiable);
    assert!(stdout.contains("status=MISMATCH"), "stdout={stdout}");
    assert!(
        stdout.contains("derived_daily:2025-01-02") || stdout.contains("derived_daily:2025-01-03"),
        "stdout={stdout}"
    );
    assert_eq!(before, file_sha256(&db), "validator must not write to DB");
}

#[test]
fn poc3_decision_computed_from_future_bar_is_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    let clean = build_clean_db(dir.path());
    let db = dir.path().join("future_producer.sqlite");
    std::fs::copy(&clean, &db).unwrap();
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        let payload: String = conn
            .query_row(
                "SELECT payload_json FROM strategy_decisions
                  WHERE decision_time = '2025-01-03T00:00:00.000000Z'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&payload).unwrap();
        let stored = value["eligible_bar_count"].as_u64().unwrap();
        // Simulate a producer that counted the current day's not-yet-closed bar (the
        // behavioral effect of a loader reading one day ahead).
        value["eligible_bar_count"] = serde_json::json!(stored + 1);
        let new_payload = serde_json::to_string(&value).unwrap();
        conn.execute_batch("DROP TRIGGER IF EXISTS trg_strategy_decisions_no_update;")
            .unwrap();
        conn.execute(
            "UPDATE strategy_decisions SET payload_json = ?1, eligible_bar_count = ?2
              WHERE decision_time = '2025-01-03T00:00:00.000000Z'",
            rusqlite::params![new_payload, stored as i64 + 1],
        )
        .unwrap();
    }
    let out = run_validate(&db);
    let stdout = stdout_str(&out);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "future-bar producer must fail:\nstdout={stdout}\nstderr={stderr}"
    );
    assert!(stdout.contains("status=MISMATCH"), "stdout={stdout}");
    assert!(
        stdout.contains("eligible_bar_count"),
        "expected eligible_bar_count mismatch:\n{stdout}"
    );
}

#[test]
fn poc3_null_availability_is_flagged_unverifiable_not_reproduced() {
    let dir = tempfile::tempdir().unwrap();
    let clean = build_clean_db(dir.path());
    let db = dir.path().join("null_avail.sqlite");
    std::fs::copy(&clean, &db).unwrap();
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "DROP TRIGGER IF EXISTS trg_intraday_bars_no_update;
             UPDATE intraday_bars
                SET available_at = NULL
              WHERE observation_id = (
                    SELECT MIN(observation_id) FROM intraday_bars
                     WHERE timeframe = 'H1' AND period_start >= '2025-01-02'
                  );",
        )
        .unwrap();
    }
    let before = file_sha256(&db);
    let out = run_validate(&db);
    let stdout = stdout_str(&out);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "NULL available_at must fail:\nstdout={stdout}\nstderr={stderr}"
    );
    assert!(
        stdout.contains("unknown_availability_time:h1:"),
        "expected unknown_availability_time reason:\n{stdout}"
    );
    assert_eq!(before, file_sha256(&db), "validator must not write to DB");
}

#[test]
fn criterion3_missing_corrupt_and_old_schema_exit_nonzero_without_modifying() {
    let dir = tempfile::tempdir().unwrap();

    let missing = dir.path().join("missing.sqlite");
    let out = run_validate(&missing);
    assert!(!out.status.success(), "missing DB must exit non-zero");
    assert!(!missing.exists(), "validator must not create a missing DB");

    let corrupt = dir.path().join("corrupt.sqlite");
    std::fs::write(&corrupt, b"this is not a sqlite database").unwrap();
    let before = file_sha256(&corrupt);
    let out = run_validate(&corrupt);
    assert!(!out.status.success(), "corrupt DB must exit non-zero");
    assert_eq!(before, file_sha256(&corrupt));

    let old = dir.path().join("old_v15.sqlite");
    seed_legacy_v15_option_a_db_for_test(&old).unwrap();
    let before = file_sha256(&old);
    let out = run_validate(&old);
    assert!(!out.status.success(), "old schema DB must exit non-zero");
    assert_eq!(before, file_sha256(&old));
}

#[test]
fn criterion4_forward_db_copy_is_reproduced_and_unchanged() {
    let Ok(path) = std::env::var("AIGES_P0B07_FORWARD_DB") else {
        eprintln!("SKIPPED: AIGES_P0B07_FORWARD_DB not set");
        return;
    };
    let db = PathBuf::from(path);
    if !db.exists() {
        eprintln!("SKIPPED: forward DB not present at {}", db.display());
        return;
    }
    let before = file_sha256(&db);
    let out = run_validate(&db);
    let stdout = stdout_str(&out);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "forward DB must reproduce:\nstderr={stderr}\n{}",
        stdout.lines().rev().take(8).collect::<Vec<_>>().join("\n")
    );
    let (total, reproduced, mismatch, unverifiable) = parse_summary(&stdout);
    assert_eq!(total, 2254, "forward decisions");
    assert_eq!(reproduced, 2254);
    assert_eq!(mismatch, 0);
    assert_eq!(unverifiable, 0);
    assert!(stdout.contains("ROLE pre_activation_replay=2254 forward=0 unclassified=0"));
    assert!(stdout.contains(
        "QUOTES total=2247 received_after_reference_time=2247 pre_activation_replay=2247 forward=0"
    ));
    assert!(stdout.contains("NULL_AVAILABLE_AT intraday_all=0 intraday_h1=0 derived_daily=0"));
    assert_eq!(before, file_sha256(&db), "validator must not write to DB");
}
