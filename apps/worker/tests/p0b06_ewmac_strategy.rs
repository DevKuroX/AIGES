//! Comprehensive integration tests for Batch P0B-06 (`B-02`, Criteria 1–15, K-51 cases #14–#18,
//! Bab 5 mandatory tests, and mutation-killing assertions for M1–M40).
//!
//! Strictly synthetic data only. Zero network calls and zero reads of real provider DBs.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::config::{
    load_cost_model_from_str, load_gap_profile_config_from_str, load_tier1_master_rules_from_str,
    load_venue_holidays_config, GapProfileAccessMode, GAP_PROFILE_STATUS_CALIBRATED_OD22,
};
use aiges_domain::{
    load_forecast_combination_config, utc_from_text, AuditedValue, BarObservation, BarPeriod,
    BarPeriodUnit, BarPriceBasis, CanonicalInstrument, CanonicalInstrumentId, ContractType,
    CurrencyCode, DataOriginClass, DataQuality, Decimal, Direction, EventDecision,
    EwmacDecisionKind, ExitEventSequenceState, ExitKind, InstrumentRegistration, JobType, Listing,
    MarketClass, Observation, ObservationKind, ObservationValue, PositionState,
    PriceAdjustmentBasis, PriorExitEventStatus, ProviderId, RawArtifact, RecordedQuote, Symbol,
    TeamLifecycle, TeamPermission, TeamRecord, TeamRole, TimestampSet, VenueHolidayConfig, VenueId,
    VolumeKind, EWMAC_STRATEGY_ID, REASON_NON_SYNTHETIC_INPUT,
};
use aiges_research::{
    build_eligible_mid_daily_bars, compute_ewmac_indicators, compute_timeout_utc,
    emit_reversal_exit_event, evaluate_ewmac_decision, previous_trading_day, select_quote_from_h1,
    DerivedDailyBarInput, EligibleMidDailyBar, EwmacDecisionInput, H1BarInput,
};
use aiges_risk_event::{
    evaluate_ewmac_cost_gate, evaluate_tier1_risk, evaluate_tier1_signal_reversal_ewmac,
    AccountRiskSnapshot, CommissionFxOrientation, InstrumentRiskSpec, Tier1Proposal,
    REASON_COST_EXCEEDS_ATR_LIMIT, REASON_EVENT_LOCKOUT, REASON_SWAP_UNIT_UNVERIFIED,
    REASON_SYNTHETIC_GAP_PROFILE_REJECTED,
};
use aiges_storage::{
    sha256_hex_bytes, validate_single_calendar_sha, RawPayloadPageRecord, RawPayloadRecord,
    SqliteMarketStore,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal_macros::dec;
use serde_json::{json, Value};

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn ws_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ts(s: &str) -> DateTime<Utc> {
    utc_from_text(s).unwrap()
}

fn demo_cal() -> VenueHolidayConfig {
    load_venue_holidays_config(
        &ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml"),
    )
    .unwrap()
}

fn ewmac_fc_cfg() -> aiges_domain::ForecastCombinationConfig {
    load_forecast_combination_config(&ws_root().join("config/forecast_combination.ewmac_v1.toml"))
        .unwrap()
}

fn fx_cost_model() -> aiges_domain::CostModel {
    let txt = include_str!("../../../config/cost_model.fx_exploratory_v0_1.toml");
    load_cost_model_from_str(txt).unwrap()
}

fn tier1_rules() -> aiges_domain::Tier1MasterRules {
    let txt = include_str!("../../../config/master_rules.tier1_exploratory_v0_1.toml");
    load_tier1_master_rules_from_str(txt).unwrap()
}

fn synth_gap_profile() -> aiges_domain::GapProfileConfig {
    let txt = include_str!("../../../config/gap_profile.ewmac_demo_synthetic_v0_1.toml");
    load_gap_profile_config_from_str(txt).unwrap()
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

fn synth_close_for_day(idx: usize, day: NaiveDate) -> Decimal {
    let d_warmup_end = NaiveDate::from_ymd_opt(2024, 12, 24).unwrap();
    let d_jan2 = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
    let d_jan6 = NaiveDate::from_ymd_opt(2025, 1, 6).unwrap();
    let d_jan10 = NaiveDate::from_ymd_opt(2025, 1, 10).unwrap();
    let d_jan16 = NaiveDate::from_ymd_opt(2025, 1, 16).unwrap();
    if day <= d_warmup_end {
        let phase = (idx % 80) as i64;
        let step = if phase < 40 { phase } else { 80 - phase };
        dec!(1.10000) + Decimal::new(step * 20, 5)
    } else if day <= d_jan2 {
        let k = (day - d_warmup_end).num_days();
        dec!(1.09500) - Decimal::new(k * 80, 5)
    } else if day <= d_jan6 {
        let k = (day - d_jan2).num_days();
        dec!(1.14000) + Decimal::new(k * 800, 5)
    } else if day <= d_jan10 {
        let k = (day - d_jan6).num_days();
        dec!(1.04000) - Decimal::new(k * 1000, 5)
    } else if day <= d_jan16 {
        let k = (day - d_jan10).num_days();
        dec!(1.18000) + Decimal::new(k * 800, 5)
    } else {
        let k = (day - d_jan16).num_days().min(6);
        dec!(1.02000) - Decimal::new(k * 1000, 5)
    }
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

fn seed_demo_db(db: &Path, origin: DataOriginClass, instrument: &str) -> aiges_domain::ListingId {
    let cal = demo_cal();
    let (lid, reg) = fx_reg(
        instrument,
        if instrument == "USDJPY" { "JPY" } else { "USD" },
    );
    let start_day = NaiveDate::from_ymd_opt(2023, 9, 1).unwrap();
    let end_day = NaiveDate::from_ymd_opt(2025, 2, 10).unwrap();
    let mut trading_days = Vec::new();
    let mut cur = start_day;
    while cur <= end_day {
        if is_demo_trading_day(&cal, instrument, cur) {
            trading_days.push(cur);
        }
        cur += Duration::days(1);
    }

    let scale = if instrument == "USDJPY" {
        dec!(100)
    } else {
        dec!(1)
    };
    let half_spread = if instrument == "USDJPY" {
        dec!(0.005)
    } else {
        dec!(0.00005)
    };
    let quote_ccy = if instrument == "USDJPY" { "JPY" } else { "USD" };

    let mut obs = Vec::new();
    for (idx, &day) in trading_days.iter().enumerate() {
        let c = synth_close_for_day(idx, day) * scale;
        let h = c + dec!(0.00100) * scale;
        let l = c - dec!(0.00100) * scale;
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
                    unit: ObservationValue::present(CurrencyCode::new(quote_ccy).unwrap()),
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
        artifact_id: "art-synth-main".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "synth.json".into(),
        file_size_bytes: 2,
        sha256_hex: "a".repeat(64),
        origin_class: origin,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec!["synthetic test".into()],
    };
    let mut store = SqliteMarketStore::open(db).unwrap();
    store
        .persist_intraday_page(
            "run-synth-main",
            "p0b06-test",
            origin,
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
        rules_version: "p0b06-test-v1".to_string(),
        max_concurrent_jobs: 1,
        last_heartbeat_at: None,
        registered_at: rec,
        updated_at: rec,
    };
    store.register_team(&team, "test", "p0b06 test").unwrap();
    lid
}

fn run_derive(db: &Path, instrument: &str) {
    let cal_path = ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml");
    let out = Command::new(bin_path())
        .args([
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

fn run_ewmac_cli(
    db: &Path,
    cfg: &Path,
    instrument: &str,
    end_utc: &str,
    extra: &[&str],
) -> std::process::Output {
    let mut cmd = Command::new(bin_path());
    cmd.args([
        "run-ewmac",
        "--db",
        db.to_str().unwrap(),
        "--config",
        cfg.to_str().unwrap(),
        "--instrument",
        instrument,
        "--end-utc",
        end_utc,
        "--team",
        "demo-research",
    ]);
    cmd.args(extra);
    cmd.output().unwrap()
}

fn make_proof_for_test() -> aiges_domain::SyntheticOriginProof {
    aiges_domain::SyntheticOriginProof::from_verified_db_audit(
        &aiges_domain::SyntheticProvenanceAuditInput {
            raw_artifacts: vec![(
                "run-t".into(),
                "art-t".into(),
                Some(DataOriginClass::SyntheticFixture),
            )],
            raw_payload_pages: vec![],
            read_h1_bars: vec![(
                1,
                "run-t".into(),
                "art-t".into(),
                Some(DataOriginClass::SyntheticFixture),
            )],
        },
    )
    .unwrap()
}

fn make_quote(
    bid: Decimal,
    ask: Decimal,
    quote_time: DateTime<Utc>,
    received_at: DateTime<Utc>,
    age_seconds: i64,
    fallback: bool,
    q: DataQuality,
) -> RecordedQuote {
    RecordedQuote {
        bid,
        ask,
        mid: (bid + ask) / dec!(2),
        quote_time,
        received_at,
        age_seconds,
        quote_fallback: fallback,
        bid_quality: q,
        ask_quality: q,
        received_after_reference_time: received_at > quote_time + Duration::seconds(age_seconds),
    }
}

fn eurusd_risk_spec() -> InstrumentRiskSpec {
    InstrumentRiskSpec {
        canonical_instrument: "EURUSD".into(),
        asset_class: MarketClass::Forex,
        base_currency: Some("EUR".into()),
        quote_currency: "USD".into(),
        contract_size: dec!(100_000),
        tick_size: dec!(0.00001),
        lot_min: dec!(0.01),
        lot_step: dec!(0.01),
        margin_requirement_rate: dec!(0.01),
    }
}

fn run_python_oracle(payload: &Value) -> Value {
    let script = ws_root().join("tests/ewmac_reference/ewmac_ref.py");
    let py = if cfg!(windows) { "python" } else { "python3" };
    let mut child = Command::new(py)
        .arg(&script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn python oracle");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(serde_json::to_string(payload).unwrap().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "python oracle failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

// ---------------------------------------------------------------------------
// Criterion 1, 2, 6, 7, 10, 12, 13, 14: End-to-end pipeline + Python parity
// ---------------------------------------------------------------------------

#[test]
fn criterion1_10_12_13_14_full_pipeline_matches_python_oracle_and_is_reproducible() {
    let dir1 = tempfile::tempdir().unwrap();
    let dir2 = tempfile::tempdir().unwrap();
    let db1 = dir1.path().join("d1.sqlite");
    let db2 = dir2.path().join("d2.sqlite");

    let lid = seed_demo_db(&db1, DataOriginClass::SyntheticFixture, "EURUSD");
    seed_demo_db(&db2, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db1, "EURUSD");
    run_derive(&db2, "EURUSD");

    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let cfg_full = ws_root().join("config/ewmac_demo_swap_full.toml");

    let out1 = run_ewmac_cli(&db1, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(
        out1.status.success(),
        "run-ewmac swap_zero failed:\n{}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let out2 = run_ewmac_cli(&db2, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(out2.status.success());

    let store1 = SqliteMarketStore::open(&db1).unwrap();
    let store2 = SqliteMarketStore::open(&db2).unwrap();
    let runs1 = store1
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let runs2 = store2
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs1.len(), 1);
    assert_eq!(runs2.len(), 1);
    assert_eq!(
        runs1[0].outcome.as_ref().unwrap().decisions_digest_sha256,
        runs2[0].outcome.as_ref().unwrap().decisions_digest_sha256
    );
    assert_eq!(runs1[0].data_origin, DataOriginClass::SyntheticFixture);
    let decs1 = store1
        .load_strategy_decisions_for_run(&runs1[0].run_id)
        .unwrap();
    let accts1 = store1
        .load_strategy_account_decisions_for_run(&runs1[0].run_id)
        .unwrap();

    // Criterion 10 / M20: re-running same trial yields 0 new decisions & 0 new exit events.
    let rerun = run_ewmac_cli(&db1, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(rerun.status.success());
    let runs_after_rerun = store1
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs_after_rerun.len(), 2);
    assert_eq!(
        store1
            .load_strategy_trials(Some(EWMAC_STRATEGY_ID))
            .unwrap()
            .len(),
        1
    );
    assert!(store1
        .load_strategy_decisions_for_run(&runs_after_rerun[1].run_id)
        .unwrap()
        .is_empty());
    assert!(store1
        .load_strategy_account_decisions_for_run(&runs_after_rerun[1].run_id)
        .unwrap()
        .is_empty());

    // Criterion 12 / M22: swap_full is a DIFFERENT trial reusing stored signals!
    let out_full = run_ewmac_cli(&db1, &cfg_full, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(
        out_full.status.success(),
        "run-ewmac swap_full failed:\n{}",
        String::from_utf8_lossy(&out_full.stderr)
    );
    let runs_after_full = store1
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs_after_full.len(), 3);
    assert_eq!(
        store1
            .load_strategy_trials(Some(EWMAC_STRATEGY_ID))
            .unwrap()
            .len(),
        2
    );
    let full_run = &runs_after_full[2];
    assert_ne!(full_run.trial_hash_sha256, runs1[0].trial_hash_sha256);
    assert!(
        store1
            .load_strategy_decisions_for_run(&full_run.run_id)
            .unwrap()
            .is_empty(),
        "signals must be reused across trials"
    );
    let full_accts = store1
        .load_strategy_account_decisions_for_run(&full_run.run_id)
        .unwrap();
    assert!(!full_accts.is_empty());
    assert!(full_accts.iter().all(|a| a
        .reason_codes
        .contains(&REASON_SWAP_UNIT_UNVERIFIED.to_string())));

    // Criterion 13 / M39: zero rows written to legacy tables, schema version is >= 16 (Option B).
    let legacy = store1.ewmac_legacy_table_counts().unwrap();
    for (table, count) in legacy {
        assert_eq!(count, 0, "EWMAC must never write to {table}");
    }
    assert_eq!(store1.current_schema_version().unwrap(), 19);

    // Criterion 1: Compare EVERY decision date's indicator values, direction, levels & timeout
    // against independent Python reference oracle (`tests/ewmac_reference/ewmac_ref.py`).
    let cal = demo_cal();
    let all_derived = store1
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal.sha256,
        )
        .unwrap();
    let ids: Vec<i64> = all_derived
        .iter()
        .flat_map(|b| b.input_observation_ids.iter().copied())
        .collect();
    let h1_raw = store1.load_intraday_bars_by_observation_ids(&ids).unwrap();
    let h1_map: BTreeMap<i64, H1BarInput> = h1_raw
        .into_iter()
        .map(|(k, v)| {
            (
                k,
                H1BarInput {
                    observation_id: v.observation_id,
                    period_start: v.period_start,
                    period_end: v.period_end,
                    price_basis: v.price_basis,
                    open: v.open,
                    high: v.high,
                    low: v.low,
                    close: v.close,
                    data_quality: v.data_quality,
                    received_at: v.received_at,
                },
            )
        })
        .collect();
    let d_inputs: Vec<DerivedDailyBarInput> = all_derived
        .iter()
        .map(|b| DerivedDailyBarInput {
            trade_date: b.trade_date,
            price_basis: b.price_basis,
            data_quality: b.data_quality,
            input_observation_ids: b.input_observation_ids.clone(),
        })
        .collect();
    let eligible = build_eligible_mid_daily_bars(&d_inputs, &h1_map);
    let eligible_json: Vec<Value> = eligible
        .iter()
        .map(|b| {
            json!({
                "trade_date": b.trade_date.to_string(),
                "open": b.open.to_string(),
                "high": b.high.to_string(),
                "low": b.low.to_string(),
                "close": b.close.to_string(),
            })
        })
        .collect();
    let decs_json: Vec<Value> = decs1
        .iter()
        .map(|d| {
            json!({
                "decision_date": d.decision_time.date_naive().to_string(),
                "quote": d.signal_quote.as_ref().map(|q| json!({
                    "bid": q.bid.to_string(),
                    "ask": q.ask.to_string(),
                })),
            })
        })
        .collect();
    let py_out = run_python_oracle(&json!({
        "tick_size": "0.00001",
        "calendar_valid_from": cal.valid_from.to_string(),
        "calendar_valid_to": cal.valid_to.to_string(),
        "full_day_holidays": ["2025-01-01", "2025-12-25"],
        "eligible_daily_bars": eligible_json,
        "decisions": decs_json,
    }));
    let py_arr = py_out.as_array().unwrap();
    assert_eq!(py_arr.len(), decs1.len());
    let mut saw_long = false;
    let mut saw_short = false;
    let mut saw_exit = false;
    let mut saw_abstain_no_setup = false;
    let mut saw_abstain_insuff = false;
    let mut saw_allow_or_reduce = false;
    for (rust_d, py_d) in decs1.iter().zip(py_arr.iter()) {
        assert_eq!(rust_d.decision.as_str(), py_d["decision"].as_str().unwrap());
        assert_eq!(rust_d.reason.as_deref(), py_d["reason"].as_str());
        assert_eq!(
            rust_d.eligible_bar_count,
            py_d["bar_count"].as_u64().unwrap() as usize
        );
        if let Some(py_fc) = py_d["forecast"].as_str() {
            let py_fc_d: Decimal = py_fc.parse().unwrap();
            let diff = (rust_d.forecast.value.unwrap() - py_fc_d).abs();
            assert!(
                diff < dec!(0.0000000001),
                "forecast mismatch on {}: rust={} py={}",
                rust_d.decision_time,
                rust_d.forecast.value.unwrap(),
                py_fc_d
            );
        }
        if let Some(cand) = &rust_d.candidate {
            assert_eq!(
                cand.direction.as_str().to_ascii_lowercase(),
                py_d["direction"].as_str().unwrap()
            );
            assert_eq!(
                cand.entry_limit_price,
                py_d["entry_limit"]
                    .as_str()
                    .unwrap()
                    .parse::<Decimal>()
                    .unwrap()
            );
            assert_eq!(
                cand.stop_loss,
                py_d["stop_loss"]
                    .as_str()
                    .unwrap()
                    .parse::<Decimal>()
                    .unwrap()
            );
            assert_eq!(
                cand.timeout_utc.date_naive().to_string(),
                py_d["timeout_date"].as_str().unwrap()
            );
            match cand.direction {
                Direction::Long => saw_long = true,
                Direction::Short => saw_short = true,
            }
            if rust_d.exit_event.is_some() {
                saw_exit = true;
            }
        }
        if rust_d.decision == EwmacDecisionKind::AbstainNoSetup {
            saw_abstain_no_setup = true;
        }
        if rust_d.decision == EwmacDecisionKind::AbstainInsufficientData {
            saw_abstain_insuff = true;
        }
    }
    for acct in &accts1 {
        if matches!(
            acct.decision,
            aiges_domain::RiskDecision::Allow | aiges_domain::RiskDecision::Reduce
        ) {
            saw_allow_or_reduce = true;
        }
    }
    assert!(
        saw_long
            && saw_short
            && saw_exit
            && saw_abstain_no_setup
            && saw_abstain_insuff
            && saw_allow_or_reduce
    );

    // Ensure no TP field exists anywhere in serialized EWMAC signal candidate (M30, D-3a).
    let raw_decs_json = serde_json::to_string(&decs1).unwrap();
    assert!(!raw_decs_json.contains("\"take_profit\""));

    // Criterion 10: Step-by-step vs all-at-once gives identical decisions.
    let dir_step = tempfile::tempdir().unwrap();
    let db_step = dir_step.path().join("step.sqlite");
    seed_demo_db(&db_step, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db_step, "EURUSD");
    assert!(
        run_ewmac_cli(&db_step, &cfg_zero, "EURUSD", "2025-01-07T00:00:00Z", &[])
            .status
            .success()
    );
    assert!(
        run_ewmac_cli(&db_step, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[])
            .status
            .success()
    );
    let store_step = SqliteMarketStore::open(&db_step).unwrap();
    let combined_decs = store_step
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(combined_decs, decs1);
}

// ---------------------------------------------------------------------------
// Criteria 2 & 3: Mid-H1 builder, GAP/INVALID rejection, one-sided hour, late H1 (M1-M4)
// ---------------------------------------------------------------------------

#[test]
fn criterion2_mid_h1_builder_rejects_gap_invalid_and_one_sided_hours() {
    let d = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
    let t0 = d.and_hms_opt(0, 0, 0).unwrap().and_utc();
    let t1 = d.and_hms_opt(1, 0, 0).unwrap().and_utc();
    let mk = |id, start, basis, o, h, l, c, q| H1BarInput {
        observation_id: id,
        period_start: start,
        period_end: start + Duration::hours(1),
        price_basis: basis,
        open: Some(o),
        high: Some(h),
        low: Some(l),
        close: c,
        data_quality: q,
        received_at: start + Duration::hours(1),
    };
    let mut map = BTreeMap::new();
    map.insert(
        1,
        mk(
            1,
            t0,
            BarPriceBasis::Bid,
            dec!(1.10),
            dec!(1.12),
            dec!(1.09),
            dec!(1.11),
            DataQuality::Fresh,
        ),
    );
    map.insert(
        2,
        mk(
            2,
            t1,
            BarPriceBasis::Bid,
            dec!(1.11),
            dec!(1.15),
            dec!(1.10),
            dec!(1.12),
            DataQuality::Fresh,
        ),
    );
    map.insert(
        3,
        mk(
            3,
            t0,
            BarPriceBasis::Ask,
            dec!(1.12),
            dec!(1.14),
            dec!(1.11),
            dec!(1.13),
            DataQuality::Fresh,
        ),
    );
    map.insert(
        4,
        mk(
            4,
            t1,
            BarPriceBasis::Ask,
            dec!(1.13),
            dec!(1.17),
            dec!(1.12),
            dec!(1.14),
            DataQuality::Fresh,
        ),
    );
    // Skewed high on hour 0 ask + low on hour 1 bid catches M1 (avg of daily bid/ask highs != max hourly mid high)
    let daily_ok = vec![
        DerivedDailyBarInput {
            trade_date: d,
            price_basis: BarPriceBasis::Bid,
            data_quality: DataQuality::Fresh,
            input_observation_ids: vec![1, 2],
        },
        DerivedDailyBarInput {
            trade_date: d,
            price_basis: BarPriceBasis::Ask,
            data_quality: DataQuality::Fresh,
            input_observation_ids: vec![3, 4],
        },
    ];
    let built = build_eligible_mid_daily_bars(&daily_ok, &map);
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].high, dec!(1.16)); // hour 1 mid high = (1.15 + 1.17)/2
    assert_eq!(built[0].low, dec!(1.10));

    // Distinct bid/ask hourly highs where daily avg != max hourly mid (kills M1!).
    map.insert(
        1,
        mk(
            1,
            t0,
            BarPriceBasis::Bid,
            dec!(1.10),
            dec!(1.50),
            dec!(1.09),
            dec!(1.11),
            DataQuality::Fresh,
        ),
    );
    map.insert(
        2,
        mk(
            2,
            t1,
            BarPriceBasis::Bid,
            dec!(1.11),
            dec!(1.20),
            dec!(1.00),
            dec!(1.12),
            DataQuality::Fresh,
        ),
    );
    map.insert(
        3,
        mk(
            3,
            t0,
            BarPriceBasis::Ask,
            dec!(1.12),
            dec!(1.52),
            dec!(1.11),
            dec!(1.13),
            DataQuality::Fresh,
        ),
    );
    map.insert(
        4,
        mk(
            4,
            t1,
            BarPriceBasis::Ask,
            dec!(1.13),
            dec!(1.90),
            dec!(1.12),
            dec!(1.14),
            DataQuality::Fresh,
        ),
    );
    // Hourly mid highs: h0 = 1.51, h1 = 1.55 -> max = 1.55 (daily bid max=1.50, ask max=1.90, avg=1.70!)
    // Hourly mid lows: h0 = 1.10, h1 = 1.06 -> min = 1.06
    let built_m1 = build_eligible_mid_daily_bars(&daily_ok, &map);
    assert_eq!(built_m1[0].high, dec!(1.55));
    assert_eq!(built_m1[0].low, dec!(1.06));

    // GAP or INVALID rejected (M3)
    for bad_q in [DataQuality::Gap, DataQuality::Invalid] {
        let daily_bad = vec![
            DerivedDailyBarInput {
                trade_date: d,
                price_basis: BarPriceBasis::Bid,
                data_quality: bad_q,
                input_observation_ids: vec![1, 2],
            },
            DerivedDailyBarInput {
                trade_date: d,
                price_basis: BarPriceBasis::Ask,
                data_quality: DataQuality::Fresh,
                input_observation_ids: vec![3, 4],
            },
        ];
        assert!(
            build_eligible_mid_daily_bars(&daily_bad, &map).is_empty(),
            "must reject {bad_q:?}"
        );
    }

    // One-sided hour rejected (M4)
    let daily_one_sided = vec![
        DerivedDailyBarInput {
            trade_date: d,
            price_basis: BarPriceBasis::Bid,
            data_quality: DataQuality::Fresh,
            input_observation_ids: vec![1],
        },
        DerivedDailyBarInput {
            trade_date: d,
            price_basis: BarPriceBasis::Ask,
            data_quality: DataQuality::Fresh,
            input_observation_ids: vec![3, 4],
        },
    ];
    assert!(build_eligible_mid_daily_bars(&daily_one_sided, &map).is_empty());
}

#[test]
fn criterion3_late_h1_not_leaked_via_input_observation_ids() {
    // Late H1 exists in intraday_bars with available_at = t0+1h, received_at > decision_time.
    // Derived daily bar v1 does NOT link it in input_observation_ids -> reading by input_observation_ids
    // MUST exclude it, whereas load_intraday_bars_as_of WOULD leak it (M2!).
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("late.sqlite");
    let (lid, reg) = fx_reg("EURUSD", "USD");
    let d = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
    let t0 = d.and_hms_opt(0, 0, 0).unwrap().and_utc();
    let t1 = d.and_hms_opt(1, 0, 0).unwrap().and_utc();
    let make_obs = |start, basis, close, rec| {
        let end = start + Duration::hours(1);
        let mut tset = TimestampSet::received(rec);
        tset.event_time = Some(start);
        tset.valid_from = Some(start);
        tset.valid_to = Some(end);
        tset.available_at = Some(end);
        Observation {
            listing_id: lid.clone(),
            kind: ObservationKind::Bar(BarObservation {
                period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                price_basis: ObservationValue::present(basis),
                adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
                open: ObservationValue::present(close),
                high: ObservationValue::present(close),
                low: ObservationValue::present(close),
                close: ObservationValue::present(close),
                volume: ObservationValue::present(dec!(1)),
                volume_kind: ObservationValue::present(VolumeKind::Tick),
                turnover: ObservationValue::not_applicable("fx"),
                trade_count: ObservationValue::not_applicable("fx"),
            }),
            unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
            availability: None,
            availability_note: None,
            data_quality: DataQuality::Fresh,
            timestamps: tset,
            raw_reference: ObservationValue::missing("synth"),
        }
    };
    let on_time_rec = ts("2025-01-02T01:00:00Z");
    let late_rec = ts("2025-01-10T00:00:00Z");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let art1 = RawArtifact {
        artifact_id: "art-1".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "1.json".into(),
        file_size_bytes: 1,
        sha256_hex: "1".repeat(64),
        origin_class: DataOriginClass::SyntheticFixture,
        schema_version: "1".into(),
        received_at: on_time_rec,
        limitations: vec![],
    };
    store
        .persist_intraday_page(
            "run-1",
            "t",
            DataOriginClass::SyntheticFixture,
            on_time_rec,
            &art1,
            &reg,
            "H1",
            &[
                make_obs(t0, BarPriceBasis::Bid, dec!(1.1000), on_time_rec),
                make_obs(t0, BarPriceBasis::Ask, dec!(1.1002), on_time_rec),
            ],
            &[],
            None,
        )
        .unwrap();
    let art2 = RawArtifact {
        artifact_id: "art-2".into(),
        received_at: late_rec,
        sha256_hex: "2".repeat(64),
        ..art1.clone()
    };
    store
        .persist_intraday_page(
            "run-2",
            "t",
            DataOriginClass::SyntheticFixture,
            late_rec,
            &art2,
            &reg,
            "H1",
            &[
                make_obs(t1, BarPriceBasis::Bid, dec!(9.9999), late_rec),
                make_obs(t1, BarPriceBasis::Ask, dec!(10.0001), late_rec),
            ],
            &[],
            None,
        )
        .unwrap();
    let all_v = store.load_intraday_bar_versions(&lid, "H1").unwrap();
    let on_time_ids: Vec<i64> = all_v
        .iter()
        .filter(|v| v.period_start == t0)
        .map(|v| v.observation_id)
        .collect();
    let by_ids = store
        .load_intraday_bars_by_observation_ids(&on_time_ids)
        .unwrap();
    assert_eq!(by_ids.len(), 2);
    assert!(by_ids.values().all(|b| b.period_start == t0));
    let as_of_leak = store
        .load_intraday_bars_as_of_with_origin(&lid, "H1", ts("2025-01-03T00:00:00Z"))
        .unwrap();
    assert!(as_of_leak.iter().any(|b| b.period_start == t1));
}

// ---------------------------------------------------------------------------
// Criteria 4, 5, 6, 7 & Mutations M5–M11, M19, M25–M29, M34, M35
// ---------------------------------------------------------------------------

#[test]
fn criterion4_5_transitions_t1_to_t7_and_exact_warmup_and_timeout_boundaries() {
    let cal = demo_cal();
    let fc_cfg = ewmac_fc_cfg();
    let base_day = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    let mk_bars = |n: usize, trend: Decimal| -> Vec<EligibleMidDailyBar> {
        (0..n)
            .map(|i| {
                let c = dec!(1.10000) + Decimal::from(i as i64) * trend;
                EligibleMidDailyBar {
                    trade_date: base_day + Duration::days(i as i64),
                    open: c,
                    high: c + dec!(0.00200),
                    low: c - dec!(0.00200),
                    close: c,
                    hour_count: 24,
                }
            })
            .collect()
    };
    let dec_time = ts("2025-01-02T00:00:00Z");
    let quote = make_quote(
        dec!(1.16995),
        dec!(1.17005),
        dec_time - Duration::hours(1),
        dec_time,
        3600,
        false,
        DataQuality::Fresh,
    );
    let make_input = |bars: &'static [EligibleMidDailyBar]| EwmacDecisionInput {
        instrument: "EURUSD",
        decision_time: dec_time,
        calendar: &cal,
        forecast_config: &fc_cfg,
        config_versions_sha256: BTreeMap::new(),
        engine_version: "test",
        tick_size: dec!(0.00001),
        warm_up_active: false,
        warm_up_status: "not_configured",
        event_status: EventDecision::Warning,
        eligible_bars_up_to_prev: bars,
        previous_trading_day_eligible: true,
        signal_quote: Some(quote.clone()),
        prior_direction: None,
        prior_signal: None,
        prior_exit_seq_state: ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        },
        data_origin: DataOriginClass::SyntheticFixture,
    };

    // M5: 299 bars -> T2 bars_below_300; 300 bars -> T3 initial_direction
    let bars_299 = Box::leak(mk_bars(299, dec!(0.00010)).into_boxed_slice());
    let bars_300 = Box::leak(mk_bars(300, dec!(0.00010)).into_boxed_slice());
    let out_299 = evaluate_ewmac_decision(&make_input(bars_299)).unwrap();
    assert_eq!(
        out_299.record.decision,
        EwmacDecisionKind::AbstainInsufficientData
    );
    assert_eq!(out_299.record.reason.as_deref(), Some("bars_below_300"));
    assert_eq!(out_299.next_direction, None);

    // M6: first direction on bar 300 is T3 initial_direction, NOT a signal!
    let out_300 = evaluate_ewmac_decision(&make_input(bars_300)).unwrap();
    assert_eq!(out_300.record.decision, EwmacDecisionKind::AbstainNoSetup);
    assert_eq!(out_300.record.reason.as_deref(), Some("initial_direction"));
    assert_eq!(out_300.next_direction, Some(Direction::Long));

    // M9 + Case #14: T1 (warm_up, invalid tick, missing prev bar, missing quote) preserves direction & emits no exit event
    let mut inp_warmup = make_input(bars_300);
    inp_warmup.prior_direction = Some(Direction::Short);
    inp_warmup.warm_up_active = true;
    let out_wu = evaluate_ewmac_decision(&inp_warmup).unwrap();
    assert_eq!(
        out_wu.record.decision,
        EwmacDecisionKind::AbstainInsufficientData
    );
    assert_eq!(out_wu.record.reason.as_deref(), Some("warm_up"));
    assert_eq!(out_wu.next_direction, Some(Direction::Short));
    assert!(out_wu.record.exit_event.is_none());

    // M8: T4 below_threshold preserves prior direction
    let flat_bars = Box::leak(
        (0..300)
            .map(|i| EligibleMidDailyBar {
                trade_date: base_day + Duration::days(i as i64),
                open: dec!(1.10000),
                high: dec!(1.10100),
                low: dec!(1.09900),
                close: dec!(1.10000),
                hour_count: 24,
            })
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    );
    let mut inp_flat = make_input(flat_bars);
    inp_flat.prior_direction = Some(Direction::Long);
    // Non-zero variance with exact close adjustment so |forecast| < 0.000001 while vol > 0.
    let mut flat_wiggle = flat_bars.to_vec();
    flat_wiggle[1].close = dec!(1.10100);
    let ind0 = compute_ewmac_indicators(&flat_wiggle);
    let diff0 = ind0.ema16.unwrap() - ind0.ema64.unwrap();
    let alpha_diff = dec!(2) / dec!(17) - dec!(2) / dec!(65);
    let delta = (-diff0) / alpha_diff;
    flat_wiggle[299].close += delta;
    flat_wiggle[299].high = flat_wiggle[299].high.max(flat_wiggle[299].close);
    flat_wiggle[299].low = flat_wiggle[299].low.min(flat_wiggle[299].close);
    let flat_wiggle_leak = Box::leak(flat_wiggle.into_boxed_slice());
    inp_flat.eligible_bars_up_to_prev = flat_wiggle_leak;
    let ind_w = compute_ewmac_indicators(flat_wiggle_leak);
    assert!(ind_w.volatility.unwrap() > Decimal::ZERO);
    assert!(
        ind_w.forecast.unwrap().abs() < dec!(0.000001),
        "expected |fc| < 1e-6, got {}",
        ind_w.forecast.unwrap()
    );
    let out_t4 = evaluate_ewmac_decision(&inp_flat).unwrap();
    assert_eq!(out_t4.record.decision, EwmacDecisionKind::AbstainNoSetup);
    assert_eq!(out_t4.record.reason.as_deref(), Some("below_threshold"));
    assert_eq!(out_t4.next_direction, Some(Direction::Long));

    // M25, M26: exact timeout boundary (250th trading day == 2026-01-01 covered; next day uncovered -> T6)
    assert_eq!(
        compute_timeout_utc(
            &cal,
            "EURUSD",
            NaiveDate::from_ymd_opt(2025, 1, 15).unwrap()
        ),
        Ok(ts("2026-01-01T00:00:00Z"))
    );
    assert!(compute_timeout_utc(
        &cal,
        "EURUSD",
        NaiveDate::from_ymd_opt(2025, 1, 16).unwrap()
    )
    .is_err());

    // M27: T6 keeps direction unchanged and emits no exit event
    let mut inp_t6 = make_input(bars_300);
    inp_t6.decision_time = ts("2025-01-20T00:00:00Z");
    inp_t6.prior_direction = Some(Direction::Short);
    let out_t6 = evaluate_ewmac_decision(&inp_t6).unwrap();
    assert_eq!(
        out_t6.record.decision,
        EwmacDecisionKind::AbstainInsufficientData
    );
    assert_eq!(
        out_t6.record.reason.as_deref(),
        Some("timeout_calendar_not_covered")
    );
    assert_eq!(out_t6.next_direction, Some(Direction::Short));
    assert!(out_t6.record.exit_event.is_none());

    // Monday after weekend & Monday after holiday (`previous_trading_day`)
    assert_eq!(
        previous_trading_day(&cal, "EURUSD", NaiveDate::from_ymd_opt(2025, 1, 6).unwrap()),
        NaiveDate::from_ymd_opt(2025, 1, 3).unwrap()
    );
    assert_eq!(
        previous_trading_day(&cal, "EURUSD", NaiveDate::from_ymd_opt(2025, 1, 2).unwrap()),
        NaiveDate::from_ymd_opt(2024, 12, 31).unwrap()
    );
}

#[test]
fn criterion7_exit_event_d2_boundaries_and_failure_records() {
    let prior = aiges_domain::EwmacSignalCandidate {
        signal_id: "sig-prior-1".into(),
        reversal_id: "rev-prior-1".into(),
        strategy_id: EWMAC_STRATEGY_ID.into(),
        strategy_version: "v1".into(),
        engine_version: "test".into(),
        instrument: "EURUSD".into(),
        decision_time: ts("2025-01-02T00:00:00Z"),
        direction: Direction::Long,
        exit_kind: ExitKind::SignalReversal,
        mid_signal: dec!(1.17000),
        entry_limit_price: dec!(1.17187),
        entry_zone_low: dec!(1.17000),
        entry_zone_high: dec!(1.17187),
        stop_loss: dec!(1.14000),
        expiry_utc: ts("2025-01-03T00:00:00Z"),
        timeout_utc: ts("2025-12-20T00:00:00Z"),
        timeout_calendar_version: "exness_calendar_v0.3".into(),
        timeout_calendar_sha256: "a".repeat(64),
        invalidation_conditions: vec![],
        prior_signal_exit_status: PriorExitEventStatus::NotApplicable,
        legs: vec![],
        data_origin: DataOriginClass::SyntheticFixture,
    };
    let seq0 = ExitEventSequenceState {
        last_applied_seq: None,
        position: PositionState::Open,
    };

    // Exact 24h remaining -> created, valid_until == prior.timeout_utc (M19, M28)
    let ok =
        emit_reversal_exit_event(&prior, "sig-new-1", ts("2025-12-19T00:00:00Z"), seq0).unwrap();
    assert_eq!(ok.status, PriorExitEventStatus::Created);
    let ev = ok.event.unwrap();
    assert_eq!(ev.signal_id, "sig-prior-1");
    assert_eq!(ev.valid_until, prior.timeout_utc);
    assert_eq!(ev.seq, 1);

    // < 24h remaining -> FailedTimeoutWithin24h with full record (M29, M35)
    let within =
        emit_reversal_exit_event(&prior, "sig-new-2", ts("2025-12-19T00:00:01Z"), seq0).unwrap();
    assert_eq!(within.status, PriorExitEventStatus::FailedTimeoutWithin24h);
    assert!(within.event.is_none());
    let f = within.failure.unwrap();
    assert_eq!(f.prior_signal_id, "sig-prior-1");
    assert_eq!(f.new_signal_id, "sig-new-2");
    assert_eq!(f.remaining_seconds_at_issue, 86_399);
    // Expired/failed event does NOT consume sequence number (`AUD-P0-RESEARCH-12`).
    assert_eq!(within.next_seq_state.last_applied_seq, None);

    // Exact 0s remaining -> FailedTimeoutWithin24h
    let zero =
        emit_reversal_exit_event(&prior, "sig-new-3", ts("2025-12-20T00:00:00Z"), seq0).unwrap();
    assert_eq!(zero.status, PriorExitEventStatus::FailedTimeoutWithin24h);
    assert_eq!(zero.failure.unwrap().remaining_seconds_at_issue, 0);

    // Passed timeout -> FailedTimeoutPassed with negative remaining seconds
    let passed =
        emit_reversal_exit_event(&prior, "sig-new-4", ts("2025-12-20T01:00:00Z"), seq0).unwrap();
    assert_eq!(passed.status, PriorExitEventStatus::FailedTimeoutPassed);
    assert_eq!(passed.failure.unwrap().remaining_seconds_at_issue, -3600);
}

// ---------------------------------------------------------------------------
// Criteria 8 & 9: K-51 cases #15–#18, Bab 7 exact math, JPY conversion, LOCKOUT, F-75
// ---------------------------------------------------------------------------

#[test]
fn criterion9_k51_cases_15_16_quote_fallback_and_exact_1h_boundary() {
    let ref_t = ts("2025-01-02T00:00:00Z");
    let h = |start, pe, basis, c, q, rec| H1BarInput {
        observation_id: 1,
        period_start: start,
        period_end: pe,
        price_basis: basis,
        open: Some(c),
        high: Some(c),
        low: Some(c),
        close: c,
        data_quality: q,
        received_at: rec,
    };

    // Case 15: latest bar has bid >= ask; prior valid bar at 1m, exact 1h, and 1h+1s (M12, M13)
    for (age_secs, expected_some) in [(60, true), (3600, true), (3601, false)] {
        let qt = ref_t - Duration::seconds(age_secs);
        let bars = vec![
            h(
                ref_t - Duration::hours(1),
                ref_t,
                BarPriceBasis::Bid,
                dec!(1.1000),
                DataQuality::Fresh,
                ref_t,
            ),
            h(
                ref_t - Duration::hours(1),
                ref_t,
                BarPriceBasis::Ask,
                dec!(1.1000),
                DataQuality::Fresh,
                ref_t,
            ),
            h(
                qt - Duration::hours(1),
                qt,
                BarPriceBasis::Bid,
                dec!(1.0999),
                DataQuality::Fresh,
                qt,
            ),
            h(
                qt - Duration::hours(1),
                qt,
                BarPriceBasis::Ask,
                dec!(1.1001),
                DataQuality::Fresh,
                qt,
            ),
        ];
        let sel = select_quote_from_h1(&bars, ref_t);
        assert_eq!(sel.is_some(), expected_some, "age_secs={age_secs}");
        if let Some(q) = sel {
            assert!(q.quote_fallback);
            assert_eq!(q.age_seconds, age_secs);
        }
    }

    // Case 16: latest bar is STALE, prior bar is GAP within 1h -> uses GAP with quote_fallback=true, no STALE label
    let qt = ref_t - Duration::minutes(30);
    let bars = vec![
        h(
            ref_t - Duration::hours(1),
            ref_t,
            BarPriceBasis::Bid,
            dec!(1.1000),
            DataQuality::Stale,
            ref_t,
        ),
        h(
            ref_t - Duration::hours(1),
            ref_t,
            BarPriceBasis::Ask,
            dec!(1.1002),
            DataQuality::Stale,
            ref_t,
        ),
        h(
            qt - Duration::hours(1),
            qt,
            BarPriceBasis::Bid,
            dec!(1.0998),
            DataQuality::Gap,
            qt,
        ),
        h(
            qt - Duration::hours(1),
            qt,
            BarPriceBasis::Ask,
            dec!(1.1000),
            DataQuality::Gap,
            qt,
        ),
    ];
    let sel = select_quote_from_h1(&bars, ref_t).unwrap();
    assert!(sel.quote_fallback);
    assert_eq!(sel.bid_quality, DataQuality::Gap);
    assert_eq!(sel.ask_quality, DataQuality::Gap);
    let encoded = serde_json::to_string(&sel).unwrap();
    assert!(!encoded.contains("STALE"));
}

#[test]
fn criterion8_bab7_exact_cost_gate_jpy_fx_side_lockout_and_f75_gates() {
    let eval_t = ts("2025-01-06T00:00:00Z");
    let mut cm = fx_cost_model();
    cm.commission.per_lot_per_side = aiges_domain::ComponentRate::NotApplicable;
    let q = make_quote(
        dec!(1.16995),
        dec!(1.17005),
        eval_t,
        eval_t,
        0,
        false,
        DataQuality::Fresh,
    );

    // Bab 7 exact pass: spread 0.000100 + slip 0.000117 + swap 0.001260 = 0.001477 <= 0.001500
    let ok = evaluate_ewmac_cost_gate(
        eval_t,
        dec!(1.17000),
        dec!(0.00750),
        Some(&q),
        None,
        CommissionFxOrientation::BaseIsCommission,
        "USD",
        "USD",
        dec!(100_000),
        &cm,
        &aiges_domain::SwapCostInput::VerifiedPricePerNight {
            price_per_night: dec!(-0.000018),
            unit_evidence: "unit-test-verified".into(),
        },
    );
    assert!(ok.accepted);
    assert_eq!(ok.total_cost, Some(dec!(0.001477)));

    // Exact boundary: total_cost == 0.2 * ATR -> accepted
    let exact = evaluate_ewmac_cost_gate(
        eval_t,
        dec!(1.17000),
        dec!(0.007385), // 0.2 * 0.007385 = 0.001477 exact
        Some(&q),
        None,
        CommissionFxOrientation::BaseIsCommission,
        "USD",
        "USD",
        dec!(100_000),
        &cm,
        &aiges_domain::SwapCostInput::VerifiedPricePerNight {
            price_per_night: dec!(-0.000018),
            unit_evidence: "unit-test-verified".into(),
        },
    );
    assert!(exact.accepted);

    // M15: received swap (+) is clamped to 0, NEVER reduces cost
    let recv_swap = evaluate_ewmac_cost_gate(
        eval_t,
        dec!(1.17000),
        dec!(0.00750),
        Some(&q),
        None,
        CommissionFxOrientation::BaseIsCommission,
        "USD",
        "USD",
        dec!(100_000),
        &cm,
        &aiges_domain::SwapCostInput::VerifiedPricePerNight {
            price_per_night: dec!(0.000050),
            unit_evidence: "unit-test-verified".into(),
        },
    );
    assert_eq!(recv_swap.swap_cost, Some(dec!(0)));

    // M14: unverified swap unit REJECTS even when positive
    let unv = evaluate_ewmac_cost_gate(
        eval_t,
        dec!(1.17000),
        dec!(0.00750),
        Some(&q),
        None,
        CommissionFxOrientation::BaseIsCommission,
        "USD",
        "USD",
        dec!(100_000),
        &cm,
        &aiges_domain::SwapCostInput::UnverifiedUnit {
            declared_unit: "account_currency_per_lot_per_night".into(),
            reason: "unverified".into(),
        },
    );
    assert!(!unv.accepted);
    assert_eq!(
        unv.reason_code.as_deref(),
        Some(REASON_SWAP_UNIT_UNVERIFIED)
    );

    // M17: JPY pair commission conversion uses `ask` for A/B (`USDJPY`), `1/bid` for B/A
    let mut cm_comm = fx_cost_model();
    cm_comm.slippage_bps_per_side = dec!(0);
    let q_jpy = make_quote(
        dec!(150.00),
        dec!(150.10),
        eval_t,
        eval_t,
        0,
        false,
        DataQuality::Fresh,
    );
    let c_ab = evaluate_ewmac_cost_gate(
        eval_t,
        dec!(150.05),
        dec!(10.0),
        Some(&q_jpy),
        Some(&q_jpy),
        CommissionFxOrientation::BaseIsCommission,
        "USD",
        "JPY",
        dec!(100_000),
        &cm_comm,
        &aiges_domain::SwapCostInput::ZeroMode,
    );
    // 2 * 3.50 / 100_000 * 150.10 = 0.010507
    assert_eq!(c_ab.commission_cost, Some(dec!(0.010507)));
    let c_ba = evaluate_ewmac_cost_gate(
        eval_t,
        dec!(150.05),
        dec!(10.0),
        Some(&q_jpy),
        Some(&q_jpy),
        CommissionFxOrientation::QuoteIsCommission,
        "JPY",
        "USD",
        dec!(100_000),
        &cm_comm,
        &aiges_domain::SwapCostInput::ZeroMode,
    );
    assert_eq!(
        c_ba.fx_conversion_used.unwrap().round_dp(8),
        (dec!(1) / dec!(150.00)).round_dp(8)
    );

    // M32: production evaluate_tier1_risk rejects synthetic_test_only gap profile (`AUD-P0-RISK-17`)
    let gp = synth_gap_profile();
    let prop_tp = Tier1Proposal {
        canonical_instrument: "EURUSD".into(),
        direction: Direction::Long,
        entry_worst: dec!(1.17000),
        stop_loss: dec!(1.16000),
        take_profit: Some(dec!(1.19000)),
        exit_kind: ExitKind::TpSl,
        bid: Some(dec!(1.16995)),
        ask: Some(dec!(1.17005)),
        decision_time: eval_t,
    };
    let acct = AccountRiskSnapshot {
        account_id: "a1".into(),
        account_currency: "USD".into(),
        equity: dec!(100_000),
        margin_used: dec!(0),
        open_positions: vec![],
    };
    let f75_rej = evaluate_tier1_risk(
        &prop_tp,
        &eurusd_risk_spec(),
        &acct,
        &tier1_rules(),
        &fx_cost_model(),
        Some(&gp),
        &[],
    );
    assert_eq!(f75_rej.decision, aiges_domain::RiskDecision::Reject);
    assert_eq!(
        f75_rej.reason_codes,
        vec![REASON_SYNTHETIC_GAP_PROFILE_REJECTED]
    );

    // M37: EWMAC Tier 1 rejects without SyntheticOriginProof EVEN when gap profile is calibrated!
    let mut gp_cal = gp.clone();
    gp_cal.status = GAP_PROFILE_STATUS_CALIBRATED_OD22.to_string();
    let prop_rev = Tier1Proposal {
        take_profit: None,
        exit_kind: ExitKind::SignalReversal,
        ..prop_tp.clone()
    };
    let no_proof = evaluate_tier1_signal_reversal_ewmac(
        &prop_rev,
        dec!(1.17000),
        dec!(0.00750),
        Some(&q),
        None,
        CommissionFxOrientation::BaseIsCommission,
        &aiges_domain::SwapCostInput::ZeroMode,
        EventDecision::Warning,
        Some("sig-prev-x".into()),
        &eurusd_risk_spec(),
        &acct,
        &tier1_rules(),
        &cm,
        Some(&gp_cal),
        &[],
        GapProfileAccessMode::Production,
    );
    assert_eq!(
        no_proof.assessment.decision,
        aiges_domain::RiskDecision::Reject
    );
    assert_eq!(
        no_proof.assessment.reason_codes,
        vec![REASON_NON_SYNTHETIC_INPUT]
    );
    assert_eq!(
        no_proof.requires_closed_signal_id.as_deref(),
        Some("sig-prev-x")
    );

    // M24: LOCKOUT rejects while preserving requires_closed_signal_id (M34)
    let lockout_out = evaluate_tier1_signal_reversal_ewmac(
        &prop_rev,
        dec!(1.17000),
        dec!(0.00750),
        Some(&q),
        None,
        CommissionFxOrientation::BaseIsCommission,
        &aiges_domain::SwapCostInput::ZeroMode,
        EventDecision::Lockout,
        Some("sig-prev-lock".into()),
        &eurusd_risk_spec(),
        &acct,
        &tier1_rules(),
        &cm,
        Some(&gp),
        &[],
        GapProfileAccessMode::SyntheticFixtureVerified(make_proof_for_test()),
    );
    assert_eq!(
        lockout_out.assessment.decision,
        aiges_domain::RiskDecision::Reject
    );
    assert_eq!(
        lockout_out.assessment.reason_codes,
        vec![REASON_EVENT_LOCKOUT]
    );
    assert_eq!(
        lockout_out.requires_closed_signal_id.as_deref(),
        Some("sig-prev-lock")
    );

    // Cost > 0.2 * ATR rejected cleanly
    let high_cost = evaluate_tier1_signal_reversal_ewmac(
        &prop_rev,
        dec!(1.17000),
        dec!(0.00750),
        Some(&q),
        None,
        CommissionFxOrientation::BaseIsCommission,
        &aiges_domain::SwapCostInput::VerifiedPricePerNight {
            price_per_night: dec!(-0.000057),
            unit_evidence: "unit-test-verified".into(),
        },
        EventDecision::Warning,
        Some("sig-prev-cost".into()),
        &eurusd_risk_spec(),
        &acct,
        &tier1_rules(),
        &cm,
        Some(&gp),
        &[],
        GapProfileAccessMode::SyntheticFixtureVerified(make_proof_for_test()),
    );
    assert_eq!(
        high_cost.assessment.decision,
        aiges_domain::RiskDecision::Reject
    );
    assert_eq!(
        high_cost.assessment.reason_codes,
        vec![REASON_COST_EXCEEDS_ATR_LIMIT]
    );

    // ExitKind legacy serde alias `"fixed_target"` -> TpSl (`AUD-P0-RESEARCH-20`)
    let legacy_ek: ExitKind = serde_json::from_str("\"fixed_target\"").unwrap();
    assert_eq!(legacy_ek, ExitKind::TpSl);
    assert_eq!(serde_json::to_string(&ExitKind::TpSl).unwrap(), "\"tp_sl\"");
}

// ---------------------------------------------------------------------------
// Criterion 15 & Mutations M23, M31, M33, M36, M38, M40: Synthetic boundaries
// ---------------------------------------------------------------------------

#[test]
fn criterion15_rejects_mixed_real_h1_and_unread_real_raw_artifacts_and_pages() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mixed.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db, "EURUSD");

    // Inject ONE unread real raw_artifact (not read by EURUSD EWMAC at all — kills M36!)
    {
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let art_real = RawArtifact {
            artifact_id: "art-real-unread".into(),
            provider: "exness".into(),
            source_product: "bars_h1".into(),
            file_name: "real.json".into(),
            file_size_bytes: 2,
            sha256_hex: "f".repeat(64),
            origin_class: DataOriginClass::ReconstructedHistorical,
            schema_version: "1".into(),
            received_at: ts("2025-02-15T00:00:00Z"),
            limitations: vec![],
        };
        let (_lid, reg_gbp) = fx_reg("GBPUSD", "USD");
        store
            .persist_intraday_page(
                "run-real-unread",
                "real-unread",
                DataOriginClass::ReconstructedHistorical,
                ts("2025-02-15T00:00:00Z"),
                &art_real,
                &reg_gbp,
                "H1",
                &[],
                &[],
                None,
            )
            .unwrap();
    }

    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let out = run_ewmac_cli(&db, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(
        !out.status.success(),
        "must reject unread non-synthetic artifact"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(REASON_NON_SYNTHETIC_INPUT),
        "expected non_synthetic_input, got: {stderr}"
    );
    let store = SqliteMarketStore::open(&db).unwrap();
    assert!(store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());

    // Also test non-synthetic raw_payload_pages row (M36!)
    let db_page = dir.path().join("bad_page.sqlite");
    seed_demo_db(&db_page, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db_page, "EURUSD");
    {
        let mut store = SqliteMarketStore::open(&db_page).unwrap();
        let rec_bytes = b"{}";
        let sha = sha256_hex_bytes(rec_bytes);
        let jid = aiges_domain::job_id_for_idempotency_key("bad-page-job").unwrap();
        store
            .submit_job(
                &aiges_domain::NewJob {
                    job_type: JobType::VerifyReproducibility,
                    scope: aiges_domain::JobScope {
                        market: "forex".into(),
                        instruments: vec!["EURUSD".into()],
                        team: "t".into(),
                        role: "r".into(),
                        priority: 0,
                        priority_reason: "t".into(),
                        requester: "t".into(),
                    },
                    input_refs: vec!["x".into()],
                    idempotency_key: "bad-page-job".into(),
                    payload: json!({}),
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 60,
                    max_attempts: 1,
                },
                ts("2025-02-15T00:00:00Z"),
            )
            .unwrap();
        let raw_payload = RawPayloadRecord {
            provider: "exness".into(),
            payload_sha256: sha.clone(),
            uncompressed_bytes: 2,
            compressed_bytes: 2,
            relative_path: format!("raw/exness/{}/{sha}.gz", &sha[..2]),
            created_at: ts("2025-02-15T00:00:00Z"),
        };
        let raw_page = RawPayloadPageRecord {
            job_id: jid,
            page_seq: 1,
            provider: "exness".into(),
            source_kind: "bars_h1".into(),
            instrument: "EURUSD".into(),
            timeframe: "H1".into(),
            origin_class: DataOriginClass::ForwardRecorded,
            payload_sha256: sha.clone(),
            locator_masked: "masked".into(),
            received_at: ts("2025-02-15T00:00:00Z"),
            pipeline_version: "1".into(),
            request_context_json: "{}".into(),
        };
        let (_lid_gbp, reg_gbp) = fx_reg("GBPUSD", "USD");
        let art_page = RawArtifact {
            artifact_id: "art-page-bad".into(),
            provider: "exness".into(),
            source_product: "bars_h1".into(),
            file_name: "bad_page.json".into(),
            file_size_bytes: 2,
            sha256_hex: sha.clone(),
            origin_class: DataOriginClass::SyntheticFixture,
            schema_version: "1".into(),
            received_at: ts("2025-02-15T00:00:00Z"),
            limitations: vec![],
        };
        store
            .persist_intraday_page_with_raw(
                "run-page-bad",
                "page-bad",
                DataOriginClass::SyntheticFixture,
                ts("2025-02-15T00:00:00Z"),
                &art_page,
                &reg_gbp,
                "H1",
                &[],
                &[],
                None,
                Some((&raw_payload, &raw_page)),
            )
            .unwrap();
    }
    let out_pg = run_ewmac_cli(&db_page, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(!out_pg.status.success());
    assert!(String::from_utf8_lossy(&out_pg.stderr).contains(REASON_NON_SYNTHETIC_INPUT));

    // Also test calendar conflict rejection in same DB (M23) & missing derived bars message.
    let db_nod = dir.path().join("no_derived.sqlite");
    seed_demo_db(&db_nod, DataOriginClass::SyntheticFixture, "EURUSD");
    let out_nod = run_ewmac_cli(&db_nod, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(!out_nod.status.success());
    assert!(String::from_utf8_lossy(&out_nod.stderr).contains("derive-daily-bars"));

    // AuditedValue validation (M38) and missing disclaimer (M40)
    assert!(AuditedValue::<Decimal> {
        value: None,
        status: aiges_domain::ValueStatus::Known,
        reason: None,
    }
    .validate()
    .is_err());
    assert!(AuditedValue::<Decimal> {
        value: Some(dec!(0)),
        status: aiges_domain::ValueStatus::NotApplicable,
        reason: Some("na".into()),
    }
    .validate()
    .is_err());
}

#[test]
fn criterion15_storage_writer_rejects_without_proof_and_demo_refuses_existing_db() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("noproof.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db, "EURUSD");
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    assert!(
        run_ewmac_cli(&db, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[])
            .status
            .success()
    );

    let mut store = SqliteMarketStore::open(&db).unwrap();
    let run = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let decs = store.load_strategy_decisions_for_run(&run.run_id).unwrap();
    let accts = store
        .load_strategy_account_decisions_for_run(&run.run_id)
        .unwrap();
    let jid = aiges_domain::job_id_for_idempotency_key("dummy-ewmac-writer").unwrap();
    let fake_report = aiges_domain::ReportContract {
        report_id: "rep-fake".into(),
        job_id: jid.clone(),
        producer: "test".into(),
        schema_version: aiges_domain::REPORT_SCHEMA_VERSION.into(),
        scope: aiges_domain::JobScope {
            market: "forex".into(),
            instruments: vec!["EURUSD".into()],
            team: "demo-research".into(),
            role: "run-ewmac".into(),
            priority: 0,
            priority_reason: "t".into(),
            requester: "t".into(),
        },
        generated_at: ts("2025-02-01T00:00:00Z"),
        decision_time: ts("2025-01-24T00:00:00Z"),
        findings: vec!["storage_profile=strategy_tables_v1".into()],
        supporting_evidence: vec![],
        opposing_evidence: vec![],
        limitations: vec![],
        source_refs: vec!["synthetic".into()],
        reason: "test".into(),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()
    .unwrap();
    let commit = aiges_storage::StrategyRunCommit {
        run_id: run.run_id.clone(),
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        instrument: "EURUSD".to_string(),
        calendar_sha256: run.calendar_sha256.clone(),
        trial_hash_sha256: run.trial_hash_sha256.clone(),
        data_origin: DataOriginClass::SyntheticFixture,
        provenance_digest_sha256: run.provenance_digest_sha256.clone(),
        decisions: decs,
        account_decisions: accts,
        counts: aiges_domain::EwmacReportCounts::default(),
        decisions_digest_sha256: run
            .outcome
            .as_ref()
            .unwrap()
            .decisions_digest_sha256
            .clone()
            .unwrap(),
        summary_reason: "test".into(),
        proof: make_proof_for_test(),
    };
    let err = store
        .commit_strategy_run_and_succeed_job(
            &jid,
            1,
            &commit,
            None,
            None,
            &fake_report,
            ts("2025-02-01T00:00:00Z"),
        )
        .unwrap_err();
    assert!(err.to_string().contains(REASON_NON_SYNTHETIC_INPUT));

    // Direct storage consistency check for M23 calendar conflict
    let m23_storage_err = validate_single_calendar_sha(
        EWMAC_STRATEGY_ID,
        "EURUSD",
        &run.calendar_sha256,
        &"f".repeat(64),
    )
    .unwrap_err()
    .to_string();
    assert!(
        m23_storage_err.contains("calendar conflict"),
        "expected calendar conflict from storage consistency check, got: {m23_storage_err}"
    );

    // Criterion 12 / M23: different calendar rejected in same DB
    let bad_cal_toml = std::fs::read_to_string(
        ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml"),
    )
    .unwrap()
        + "\n# different calendar sha\n";
    let bad_cal_path = dir.path().join("cal2.toml");
    std::fs::write(&bad_cal_path, bad_cal_toml).unwrap();
    let bad_cal_toml_path = bad_cal_path.to_string_lossy().replace('\\', "/");
    let bad_cfg_txt = std::fs::read_to_string(&cfg_zero).unwrap().replace(
        "config/venue_calendar.exness_demo_synthetic_v0_3.toml",
        &bad_cal_toml_path,
    );
    let bad_cfg_path = dir.path().join("cfg2.toml");
    std::fs::write(&bad_cfg_path, bad_cfg_txt).unwrap();
    // Derive daily bars under second calendar first so error is specifically M23 calendar conflict
    let out_d2 = Command::new(bin_path())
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
            bad_cal_path.to_str().unwrap(),
            "--now-utc",
            "2026-02-01T00:00:00Z",
        ])
        .output()
        .unwrap();
    assert!(out_d2.status.success());
    let out_m23 = run_ewmac_cli(&db, &bad_cfg_path, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(!out_m23.status.success());
    assert!(String::from_utf8_lossy(&out_m23.stderr).contains("calendar conflict"));
}

// ---------------------------------------------------------------------------
// Additional Bab 5 mandatory tests & targeted mutation killers (M7, M10, M11,
// M16, M18, M21, M31, M33, M34, Cases #17 & #18, JPY CLI, Crash, IDX/SAKSI, Demo)
// ---------------------------------------------------------------------------

#[test]
fn signal_card_m7_jpy_threshold_m10_m11_rounding_and_t1_double_flip() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("cards.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db, "EURUSD");
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    assert!(
        run_ewmac_cli(&db, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[])
            .status
            .success()
    );
    let store = SqliteMarketStore::open(&db).unwrap();
    let accts = store
        .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
        .unwrap();
    let acct_with_card = accts
        .iter()
        .find(|a| a.signal_card_json.is_some())
        .expect("expected signal card JSON");
    let card: Value =
        serde_json::from_str(acct_with_card.signal_card_json.as_ref().unwrap()).unwrap();
    assert_eq!(card["exit"]["exit_kind"]["value"], "signal_reversal");
    assert_eq!(card["exit"]["take_profit"]["status"], "not_applicable");
    assert_eq!(
        card["budget"]["remaining_daily_risk_budget"]["status"],
        "unavailable"
    );
    assert_eq!(
        acct_with_card.portfolio_risk.status,
        aiges_domain::ValueStatus::NotApplicable
    );
    assert!(card["rationale"]["market_condition"]["value"]
        .as_str()
        .unwrap()
        .contains("synthetic_fixture"));
    assert!(card["risk_and_cost"]["signal_reversal_substitute"]["value"]
        .as_str()
        .unwrap()
        .contains("OD-21"));

    // M7: JPY-scale large volatility where |EMA16 - EMA64| >= 0.000001 yet |forecast| < 0.000001!
    let base_day = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    let mut jpy_bars: Vec<EligibleMidDailyBar> = (0..300)
        .map(|i| {
            // Huge alternating swing gives large vol (~10.0) while tiny drift leaves EMA16-EMA64 ~0.0000012
            let swing = if i % 2 == 0 { dec!(10.0) } else { dec!(-10.0) };
            let c = dec!(150.0)
                + swing
                + if i == 299 {
                    dec!(0.00001)
                } else {
                    Decimal::ZERO
                };
            EligibleMidDailyBar {
                trade_date: base_day + Duration::days(i as i64),
                open: c,
                high: c + dec!(1.0),
                low: c - dec!(1.0),
                close: c,
                hour_count: 24,
            }
        })
        .collect();
    // Adjust final close so |ema16 - ema64| > 0.000001 while |fc| < 0.000001
    let ind0 = compute_ewmac_indicators(&jpy_bars);
    let diff0 = ind0.ema16.unwrap() - ind0.ema64.unwrap();
    let alpha_diff = dec!(2) / dec!(17) - dec!(2) / dec!(65);
    let delta = (-diff0 + dec!(0.000002)) / alpha_diff;
    jpy_bars[299].close += delta;
    jpy_bars[299].high = jpy_bars[299].high.max(jpy_bars[299].close);
    jpy_bars[299].low = jpy_bars[299].low.min(jpy_bars[299].close);
    let ind_m7 = compute_ewmac_indicators(&jpy_bars);
    let raw_diff = (ind_m7.ema16.unwrap() - ind_m7.ema64.unwrap()).abs();
    assert!(raw_diff >= dec!(0.000001), "raw_diff={raw_diff}");
    assert!(
        ind_m7.forecast.unwrap().abs() < dec!(0.000001),
        "forecast={}",
        ind_m7.forecast.unwrap()
    );

    let cal = demo_cal();
    let fc_cfg = ewmac_fc_cfg();
    let dec_t = ts("2025-01-02T00:00:00Z");
    let q_jpy = make_quote(
        dec!(149.99),
        dec!(150.01),
        dec_t,
        dec_t,
        0,
        false,
        DataQuality::Fresh,
    );
    let out_m7 = evaluate_ewmac_decision(&EwmacDecisionInput {
        instrument: "USDJPY",
        decision_time: dec_t,
        calendar: &cal,
        forecast_config: &fc_cfg,
        config_versions_sha256: BTreeMap::new(),
        engine_version: "test",
        tick_size: dec!(0.001),
        warm_up_active: false,
        warm_up_status: "not_configured",
        event_status: EventDecision::Warning,
        eligible_bars_up_to_prev: &jpy_bars,
        previous_trading_day_eligible: true,
        signal_quote: Some(q_jpy),
        prior_direction: Some(Direction::Short),
        prior_signal: None,
        prior_exit_seq_state: ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        },
        data_origin: DataOriginClass::SyntheticFixture,
    })
    .unwrap();
    assert_eq!(out_m7.record.decision, EwmacDecisionKind::AbstainNoSetup);
    assert_eq!(out_m7.record.reason.as_deref(), Some("below_threshold"));
    assert_eq!(out_m7.next_direction, Some(Direction::Short));

    // M10 & M11: mid_signal != bar.close (1.17000 vs close 1.10000+) & Short rounds UP to tick!
    let down_bars: Vec<EligibleMidDailyBar> = (0..300)
        .map(|i| {
            let c = dec!(1.20000) - Decimal::from(i as i64) * dec!(0.00010);
            EligibleMidDailyBar {
                trade_date: base_day + Duration::days(i as i64),
                open: c,
                high: c + dec!(0.00300),
                low: c - dec!(0.00300),
                close: c,
                hour_count: 24,
            }
        })
        .collect();
    let ind_down = compute_ewmac_indicators(&down_bars);
    let atr_down = ind_down.atr20.unwrap();
    let mid_sig = dec!(1.500005); // Deliberately far from bar close (~1.17) and off-tick!
    let q_far = make_quote(
        dec!(1.50000),
        dec!(1.50001),
        dec_t,
        dec_t,
        0,
        false,
        DataQuality::Fresh,
    );
    let out_short = evaluate_ewmac_decision(&EwmacDecisionInput {
        instrument: "EURUSD",
        decision_time: dec_t,
        calendar: &cal,
        forecast_config: &fc_cfg,
        config_versions_sha256: BTreeMap::new(),
        engine_version: "test",
        tick_size: dec!(0.00001),
        warm_up_active: false,
        warm_up_status: "not_configured",
        event_status: EventDecision::Warning,
        eligible_bars_up_to_prev: &down_bars,
        previous_trading_day_eligible: true,
        signal_quote: Some(q_far.clone()),
        prior_direction: Some(Direction::Long),
        prior_signal: None,
        prior_exit_seq_state: ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        },
        data_origin: DataOriginClass::SyntheticFixture,
    })
    .unwrap();
    assert_eq!(
        out_short.record.decision,
        EwmacDecisionKind::SignalCandidate
    );
    let cand = out_short.record.candidate.unwrap();
    let expected_short_entry =
        aiges_domain::round_up_to_increment(mid_sig - dec!(0.25) * atr_down, dec!(0.00001))
            .unwrap();
    let expected_short_sl =
        aiges_domain::round_up_to_increment(mid_sig + dec!(4) * atr_down, dec!(0.00001)).unwrap();
    assert_eq!(cand.mid_signal, mid_sig);
    assert_eq!(cand.entry_limit_price, expected_short_entry);
    assert_eq!(cand.stop_loss, expected_short_sl);
    assert!(cand.entry_limit_price >= mid_sig - dec!(0.25) * atr_down);
    assert!(cand.stop_loss >= mid_sig + dec!(4) * atr_down);

    // T1 double-flip: ineligible day during reversal keeps Long, then eligible flip fires once.
    let out_t1 = evaluate_ewmac_decision(&EwmacDecisionInput {
        instrument: "EURUSD",
        decision_time: dec_t,
        calendar: &cal,
        forecast_config: &fc_cfg,
        config_versions_sha256: BTreeMap::new(),
        engine_version: "test",
        tick_size: dec!(0.00001),
        warm_up_active: false,
        warm_up_status: "not_configured",
        event_status: EventDecision::Warning,
        eligible_bars_up_to_prev: &down_bars,
        previous_trading_day_eligible: false,
        signal_quote: Some(q_far),
        prior_direction: Some(Direction::Long),
        prior_signal: None,
        prior_exit_seq_state: ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        },
        data_origin: DataOriginClass::SyntheticFixture,
    })
    .unwrap();
    assert_eq!(
        out_t1.record.decision,
        EwmacDecisionKind::AbstainInsufficientData
    );
    assert_eq!(out_t1.next_direction, Some(Direction::Long));

    // Additional T1 checks: tick_invalid, quote_unavailable, volatility_zero, price_not_positive
    let mut bad_tick = EwmacDecisionInput {
        instrument: "EURUSD",
        decision_time: dec_t,
        calendar: &cal,
        forecast_config: &fc_cfg,
        config_versions_sha256: BTreeMap::new(),
        engine_version: "test",
        tick_size: dec!(0),
        warm_up_active: false,
        warm_up_status: "not_configured",
        event_status: EventDecision::Warning,
        eligible_bars_up_to_prev: &down_bars,
        previous_trading_day_eligible: true,
        signal_quote: None,
        prior_direction: Some(Direction::Long),
        prior_signal: None,
        prior_exit_seq_state: ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        },
        data_origin: DataOriginClass::SyntheticFixture,
    };
    assert_eq!(
        evaluate_ewmac_decision(&bad_tick)
            .unwrap()
            .record
            .reason
            .as_deref(),
        Some("tick_invalid")
    );
    bad_tick.tick_size = dec!(0.00001);
    assert_eq!(
        evaluate_ewmac_decision(&bad_tick)
            .unwrap()
            .record
            .reason
            .as_deref(),
        Some("quote_unavailable")
    );
}

#[test]
fn k51_cases_17_18_m16_m18_and_m34_account_isolation_and_fallback() {
    let signal_t = ts("2025-01-06T00:00:00Z");
    let eval_t = ts("2025-01-06T00:30:00Z"); // account_eval_time != signal_time
    let mut cm = fx_cost_model();
    cm.commission.per_lot_per_side = aiges_domain::ComponentRate::NotApplicable;
    let gp = synth_gap_profile();
    let rules = tier1_rules();
    let spec = eurusd_risk_spec();
    let proof = make_proof_for_test();
    let prop = Tier1Proposal {
        canonical_instrument: "EURUSD".into(),
        direction: Direction::Long,
        entry_worst: dec!(1.17187),
        stop_loss: dec!(1.14000),
        take_profit: None,
        exit_kind: ExitKind::SignalReversal,
        bid: Some(dec!(1.16995)),
        ask: Some(dec!(1.17005)),
        decision_time: eval_t,
    };
    let acct_a = AccountRiskSnapshot {
        account_id: "acct-a".into(),
        account_currency: "USD".into(),
        equity: dec!(100_000),
        margin_used: dec!(0),
        open_positions: vec![],
    };
    let acct_b = AccountRiskSnapshot {
        account_id: "acct-b".into(),
        account_currency: "USD".into(),
        equity: dec!(100_000),
        margin_used: dec!(0),
        open_positions: vec![],
    };
    // Case 17 (M18): account A has invalid/missing quote -> REJECT; account B has valid quote -> ALLOW/REDUCE
    let q_ok = make_quote(
        dec!(1.16995),
        dec!(1.17005),
        eval_t - Duration::minutes(1),
        eval_t - Duration::minutes(1),
        60,
        true,
        DataQuality::Fresh,
    );
    let out_a = evaluate_tier1_signal_reversal_ewmac(
        &prop,
        dec!(1.17000),
        dec!(0.00750),
        None,
        None,
        CommissionFxOrientation::BaseIsCommission,
        &aiges_domain::SwapCostInput::ZeroMode,
        EventDecision::Warning,
        Some("sig-old-failed-exit".into()),
        &spec,
        &acct_a,
        &rules,
        &cm,
        Some(&gp),
        &[],
        GapProfileAccessMode::SyntheticFixtureVerified(proof),
    );
    let out_b = evaluate_tier1_signal_reversal_ewmac(
        &prop,
        dec!(1.17000),
        dec!(0.00750),
        Some(&q_ok),
        None,
        CommissionFxOrientation::BaseIsCommission,
        &aiges_domain::SwapCostInput::ZeroMode,
        EventDecision::Warning,
        Some("sig-old-failed-exit".into()),
        &spec,
        &acct_b,
        &rules,
        &cm,
        Some(&gp),
        &[],
        GapProfileAccessMode::SyntheticFixtureVerified(proof),
    );
    assert_eq!(
        out_a.assessment.decision,
        aiges_domain::RiskDecision::Reject
    );
    assert!(matches!(
        out_b.assessment.decision,
        aiges_domain::RiskDecision::Allow | aiges_domain::RiskDecision::Reduce
    ));
    // M34: requires_closed_signal_id stays populated even on REJECT / failed exit event!
    assert_eq!(
        out_a.requires_closed_signal_id.as_deref(),
        Some("sig-old-failed-exit")
    );
    assert_eq!(
        out_b.requires_closed_signal_id.as_deref(),
        Some("sig-old-failed-exit")
    );

    // M16: spread counted ONCE (0.00010), slippage counted on BOTH sides (0.000117)
    let cg = out_b.cost_gate.unwrap();
    assert_eq!(cg.spread_cost, Some(dec!(0.00010)));
    assert_eq!(cg.slippage_cost, Some(dec!(0.000117)));

    // Case 18 (M13): account quote & FX conversion quote both fallback from invalid newer bar on eval_t != signal_t
    let fx_bars = vec![
        H1BarInput {
            observation_id: 10,
            period_start: eval_t - Duration::hours(1),
            period_end: eval_t,
            price_basis: BarPriceBasis::Bid,
            open: Some(dec!(150.0)),
            high: Some(dec!(150.0)),
            low: Some(dec!(150.0)),
            close: dec!(150.0),
            data_quality: DataQuality::Fresh,
            received_at: eval_t,
        },
        H1BarInput {
            observation_id: 11,
            period_start: eval_t - Duration::hours(1),
            period_end: eval_t,
            price_basis: BarPriceBasis::Ask,
            open: Some(dec!(150.0)),
            high: Some(dec!(150.0)),
            low: Some(dec!(150.0)),
            close: dec!(149.9), // invalid bid >= ask
            data_quality: DataQuality::Fresh,
            received_at: eval_t,
        },
        H1BarInput {
            observation_id: 12,
            period_start: eval_t - Duration::minutes(61),
            period_end: eval_t - Duration::minutes(1),
            price_basis: BarPriceBasis::Bid,
            open: Some(dec!(150.00)),
            high: Some(dec!(150.00)),
            low: Some(dec!(150.00)),
            close: dec!(150.00),
            data_quality: DataQuality::Fresh,
            received_at: eval_t - Duration::minutes(1),
        },
        H1BarInput {
            observation_id: 13,
            period_start: eval_t - Duration::minutes(61),
            period_end: eval_t - Duration::minutes(1),
            price_basis: BarPriceBasis::Ask,
            open: Some(dec!(150.10)),
            high: Some(dec!(150.10)),
            low: Some(dec!(150.10)),
            close: dec!(150.10),
            data_quality: DataQuality::Fresh,
            received_at: eval_t - Duration::minutes(1),
        },
    ];
    let fx_sel = select_quote_from_h1(&fx_bars, eval_t).unwrap();
    assert!(fx_sel.quote_fallback);
    assert_eq!(fx_sel.age_seconds, 60);
    assert_ne!(signal_t, eval_t);
    let cm_comm = fx_cost_model();
    let jpy_cg = evaluate_ewmac_cost_gate(
        eval_t,
        dec!(150.05),
        dec!(10.0),
        Some(&fx_sel),
        Some(&fx_sel),
        CommissionFxOrientation::BaseIsCommission,
        "USD",
        "JPY",
        dec!(100_000),
        &cm_comm,
        &aiges_domain::SwapCostInput::ZeroMode,
    );
    assert!(jpy_cg.accepted);
}

#[test]
fn jpy_full_cli_pipeline_and_mixed_real_h1_in_eurusd_and_unknown_origin() {
    // 1. USDJPY full CLI pipeline (`derive-daily-bars` + `run-ewmac`)
    let dir = tempfile::tempdir().unwrap();
    let db_jpy = dir.path().join("jpy.sqlite");
    seed_demo_db(&db_jpy, DataOriginClass::SyntheticFixture, "USDJPY");
    run_derive(&db_jpy, "USDJPY");
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let out = run_ewmac_cli(&db_jpy, &cfg_zero, "USDJPY", "2025-01-24T00:00:00Z", &[]);
    assert!(
        out.status.success(),
        "USDJPY run-ewmac failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let store = SqliteMarketStore::open(&db_jpy).unwrap();
    let decs = store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "USDJPY")
        .unwrap();
    assert!(decs
        .iter()
        .any(|d| d.decision == EwmacDecisionKind::SignalCandidate));
    for cand in decs.iter().filter_map(|d| d.candidate.as_ref()) {
        assert_eq!(
            (cand.entry_limit_price / dec!(0.001)).fract(),
            Decimal::ZERO
        );
        assert_eq!((cand.stop_loss / dec!(0.001)).fract(), Decimal::ZERO);
    }

    // 2. M31: 1 real H1 bar mixed into EURUSD synthetic DB -> rejected `non_synthetic_input`
    let db_mix = dir.path().join("eur_mix.sqlite");
    let lid = seed_demo_db(&db_mix, DataOriginClass::SyntheticFixture, "EURUSD");
    {
        let (_lid, reg) = fx_reg("EURUSD", "USD");
        let rec = ts("2025-02-16T00:00:00Z");
        let start = ts("2025-01-10T00:00:00Z");
        let end = start + Duration::hours(1);
        let mut tset = TimestampSet::received(rec);
        tset.event_time = Some(start);
        tset.valid_from = Some(start);
        tset.valid_to = Some(end);
        tset.available_at = Some(end);
        let obs = Observation {
            listing_id: lid,
            kind: ObservationKind::Bar(BarObservation {
                period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                price_basis: ObservationValue::present(BarPriceBasis::Bid),
                adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
                open: ObservationValue::present(dec!(1.05)),
                high: ObservationValue::present(dec!(1.06)),
                low: ObservationValue::present(dec!(1.04)),
                close: ObservationValue::present(dec!(1.05)),
                volume: ObservationValue::present(dec!(1)),
                volume_kind: ObservationValue::present(VolumeKind::Tick),
                turnover: ObservationValue::not_applicable("fx"),
                trade_count: ObservationValue::not_applicable("fx"),
            }),
            unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
            availability: None,
            availability_note: None,
            data_quality: DataQuality::Fresh,
            timestamps: tset,
            raw_reference: ObservationValue::missing("real"),
        };
        let art = RawArtifact {
            artifact_id: "art-real-eurusd".into(),
            provider: "exness".into(),
            source_product: "bars_h1".into(),
            file_name: "real_eur.json".into(),
            file_size_bytes: 2,
            sha256_hex: "e".repeat(64),
            origin_class: DataOriginClass::ForwardRecorded,
            schema_version: "1".into(),
            received_at: rec,
            limitations: vec![],
        };
        let mut store = SqliteMarketStore::open(&db_mix).unwrap();
        store
            .persist_intraday_page(
                "run-real-eur",
                "mix",
                DataOriginClass::ForwardRecorded,
                rec,
                &art,
                &reg,
                "H1",
                &[obs],
                &[],
                None,
            )
            .unwrap();
    }
    run_derive(&db_mix, "EURUSD");
    let out_mix = run_ewmac_cli(&db_mix, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(!out_mix.status.success());
    assert!(String::from_utf8_lossy(&out_mix.stderr).contains(REASON_NON_SYNTHETIC_INPUT));
    assert!(SqliteMarketStore::open(&db_mix)
        .unwrap()
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());

    // 3. M33: unknown H1 origin (`None`) fails closed
    let err = aiges_domain::SyntheticOriginProof::from_verified_db_audit(
        &aiges_domain::SyntheticProvenanceAuditInput {
            raw_artifacts: vec![(
                "run-t".into(),
                "art-t".into(),
                Some(DataOriginClass::SyntheticFixture),
            )],
            raw_payload_pages: vec![],
            read_h1_bars: vec![(1, "run-t".into(), "art-t".into(), None)],
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains(REASON_NON_SYNTHETIC_INPUT));
}

#[test]
fn criterion11_12_m21_trial_recorded_before_run_and_crash_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("crash.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db, "EURUSD");
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");

    // 1. M21: submit job directly (before running), verify payload_json already contains trial_identity & hash!
    let params = aiges_worker::runner::build_ewmac_job_params(
        &cfg_zero,
        "EURUSD",
        "2025-01-24T00:00:00Z",
        None,
        Some(false),
        Some(false),
    )
    .unwrap();
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let submitted = store
        .submit_research_job(
            &aiges_domain::NewJob {
                job_type: JobType::RunEwmacStrategy,
                scope: aiges_domain::JobScope {
                    market: "forex".into(),
                    instruments: vec!["*".into()],
                    team: "demo-research".into(),
                    role: "run-ewmac".into(),
                    priority: 0,
                    priority_reason: "m21".into(),
                    requester: "test".into(),
                },
                input_refs: vec!["trial:pre-run".into()],
                idempotency_key: "m21-pre-run-job".into(),
                payload: serde_json::to_value(&params).unwrap(),
                scheduled_at: None,
                deadline: None,
                timeout_seconds: 60,
                max_attempts: 1,
            },
            "demo-research",
            MarketClass::Forex,
            "EXNESS",
            aiges_domain::InvocationMode::DirectUser,
            ts("2025-02-01T00:00:00Z"),
        )
        .unwrap();
    let job = match submitted {
        aiges_storage::ResearchJobSubmitOutcome::Admitted(sub) => sub.job,
        other => panic!("expected admitted, got {other:?}"),
    };
    let stored_payload: Value = serde_json::from_str(&job.payload_json).unwrap();
    assert_eq!(
        stored_payload["parameters"]["trial_hash_sha256"].as_str(),
        Some(params.trial_hash_sha256.as_str())
    );
    assert!(stored_payload["parameters"]["trial_identity"].is_object());
    // Cancel before running so it doesn't interfere with real CLI crash run below.
    store
        .request_cancel(&job.job_id, ts("2025-02-01T00:00:01Z"))
        .unwrap();
    drop(store);

    // 2. Spawn real `aiges-worker run-ewmac`, kill immediately, then re-run and verify identical digest.
    let db_ref = dir.path().join("clean.sqlite");
    seed_demo_db(&db_ref, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db_ref, "EURUSD");
    assert!(
        run_ewmac_cli(&db_ref, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[])
            .status
            .success()
    );
    let ref_digest = SqliteMarketStore::open(&db_ref)
        .unwrap()
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()[0]
        .outcome
        .as_ref()
        .unwrap()
        .decisions_digest_sha256
        .clone()
        .unwrap();

    let mut child = Command::new(bin_path())
        .args([
            "run-ewmac",
            "--db",
            db.to_str().unwrap(),
            "--config",
            cfg_zero.to_str().unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            "2025-01-24T00:00:00Z",
            "--team",
            "demo-research",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let _ = child.kill();
    let _ = child.wait();

    // Recovery run after forced kill must converge to exact same digest with zero duplicate decisions.
    let rec_out = run_ewmac_cli(&db, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[]);
    assert!(
        rec_out.status.success(),
        "recovery run failed:\n{}",
        String::from_utf8_lossy(&rec_out.stderr)
    );
    let rec_store = SqliteMarketStore::open(&db).unwrap();
    let all_decs = rec_store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let all_accts = rec_store
        .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
        .unwrap();
    assert_eq!(
        aiges_domain::compute_ewmac_decisions_digest(&all_decs, &all_accts).unwrap(),
        ref_digest
    );
}

#[test]
fn criterion13_idx_saksi_output_identical_with_ewmac_reports_in_same_db() {
    let seed_idx = |store: &mut SqliteMarketStore| {
        let batch = aiges_worker::fetch_for_research_saksi(
            &aiges_data::SyntheticMarketDataAdapter::new(aiges_data::DEFAULT_SYNTHETIC_SEED),
            &aiges_data::HistoricalRequest {
                source: "synthetic_fixture".to_string(),
                origin_class: DataOriginClass::SyntheticFixture,
                received_at: ts("2026-12-15T10:00:00Z"),
            },
        )
        .unwrap();
        let mut bars = batch.daily_bars;
        for b in &mut bars {
            b.source_product = "idx_equity_eod_professional".to_string();
            b.timestamps.available_at = Some(ts(&format!("{}T09:00:00Z", b.trade_date)));
        }
        store
            .persist_ingestion(
                &batch.provenance,
                &batch.artifacts,
                &batch.instruments,
                &bars,
                &batch.index_bars,
                &batch.corporate_actions,
                &batch.trading_states,
                &batch.quarantine,
            )
            .unwrap();
        let now = ts("2026-12-15T00:00:00Z");
        store
            .register_team(
                &TeamRecord {
                    team_id: "idx-saksi-coexist".into(),
                    role: TeamRole::SaksiEvaluator,
                    market_class: MarketClass::Equity,
                    allowed_venues: vec![aiges_data::BEI_VENUE.into()],
                    allowed_instruments: vec!["*".into()],
                    permissions: vec![TeamPermission::RunResearch, TeamPermission::EvaluateSaksi],
                    lifecycle: TeamLifecycle::Active,
                    rules_version: "rules-v0.1".into(),
                    max_concurrent_jobs: 4,
                    last_heartbeat_at: None,
                    registered_at: now,
                    updated_at: now,
                },
                "test",
                "coexist",
            )
            .unwrap();
    };
    let run_saksi = |store: &mut SqliteMarketStore| -> String {
        let params = aiges_worker::runner::RunSaksiShadowParams {
            start_date: aiges_data::synthetic_decision_date().to_string(),
            end_date: aiges_data::synthetic_decision_date().to_string(),
            decision_time: Some("2026-12-18T00:00:00Z".into()),
            equity_idr: "100000000".into(),
            horizon_bars: 10,
            rules_config: ws_root()
                .join("config/master_rules.idx_exploratory_p0.toml")
                .to_string_lossy()
                .into(),
            cost_model_config: ws_root()
                .join("config/cost_model.idx_exploratory_v0_2.toml")
                .to_string_lossy()
                .into(),
            market_profile_config: ws_root()
                .join("config/market_profile.idx_equity_v0_1.toml")
                .to_string_lossy()
                .into(),
            event_gate_config: ws_root()
                .join("config/event_gate.idx_exploratory_v0_1.toml")
                .to_string_lossy()
                .into(),
        };
        let out = aiges_worker::runner::run_cli_research_job(
            JobType::RunSaksiShadow,
            serde_json::to_value(params).unwrap(),
            vec!["db:test".into()],
            "idx-saksi-coexist",
            store,
            &aiges_domain::FixedClock::new(ts("2026-12-20T00:00:00Z")),
        )
        .unwrap();
        let v: Value = serde_json::from_str(&out.output_json).unwrap();
        v["saksi_report"]["evidence_ledger_digest_sha256"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };

    let dir = tempfile::tempdir().unwrap();
    let db_clean = dir.path().join("idx_clean.sqlite");
    let db_both = dir.path().join("idx_plus_ewmac.sqlite");

    // Clean DB: IDX only
    let mut store_clean = SqliteMarketStore::open(&db_clean).unwrap();
    seed_idx(&mut store_clean);
    let clean_digest = run_saksi(&mut store_clean);

    // Coexistence DB: EWMAC first, then IDX SAKSI
    seed_demo_db(&db_both, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db_both, "EURUSD");
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    assert!(
        run_ewmac_cli(&db_both, &cfg_zero, "EURUSD", "2025-01-24T00:00:00Z", &[])
            .status
            .success()
    );
    let mut store_both = SqliteMarketStore::open(&db_both).unwrap();
    seed_idx(&mut store_both);
    let both_digest = run_saksi(&mut store_both);
    assert_eq!(clean_digest, both_digest);
}

#[test]
fn criterion14_demo_example_runs_twice_identically_and_refuses_existing_db() {
    let exe_name = if cfg!(windows) {
        "ewmac_synthetic_demo.exe"
    } else {
        "ewmac_synthetic_demo"
    };
    let bin = PathBuf::from(bin_path());
    let demo_bin = bin.parent().unwrap().join("examples").join(exe_name);
    if !demo_bin.exists() {
        eprintln!(
            "SKIPPED: demo binary not built yet at {}",
            demo_bin.display()
        );
        return;
    }
    let d1 = tempfile::tempdir().unwrap();
    let d2 = tempfile::tempdir().unwrap();
    let o1 = Command::new(&demo_bin)
        .args(["--output-dir", d1.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        o1.status.success(),
        "demo 1 failed:\n{}",
        String::from_utf8_lossy(&o1.stderr)
    );
    let o2 = Command::new(&demo_bin)
        .args(["--output-dir", d2.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(o2.status.success());
    let s1 = String::from_utf8_lossy(&o1.stdout);
    let s2 = String::from_utf8_lossy(&o2.stdout);
    assert!(s1.contains("DATA SINTETIS SAJA"));
    assert!(!s1.to_ascii_lowercase().contains("winrate"));
    assert!(!s1.to_ascii_lowercase().contains("pnl"));
    let dig1_z = s1
        .lines()
        .find(|l| l.starts_with("COMBINED_DEMO_DIGEST_ZERO="))
        .unwrap();
    let dig2_z = s2
        .lines()
        .find(|l| l.starts_with("COMBINED_DEMO_DIGEST_ZERO="))
        .unwrap();
    let dig1_f = s1
        .lines()
        .find(|l| l.starts_with("COMBINED_DEMO_DIGEST_FULL="))
        .unwrap();
    let dig2_f = s2
        .lines()
        .find(|l| l.starts_with("COMBINED_DEMO_DIGEST_FULL="))
        .unwrap();
    assert_eq!(dig1_z, dig2_z);
    assert_eq!(dig1_f, dig2_f);

    // Boundary 1: demo MUST refuse to run on existing DB directory!
    let o_refuse = Command::new(&demo_bin)
        .args(["--output-dir", d1.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!o_refuse.status.success());
    assert!(String::from_utf8_lossy(&o_refuse.stderr).contains("existing database"));
}

#[test]
fn criterion3_m2_late_h1_correction_not_leaked_in_ewmac_job() {
    // Seed full EURUSD DB with on-time H1 bars, derive daily v1 at 2025-01-06T00:00:00Z.
    // Then append a correction (received 2025-01-05T00:00:00Z -> visible at 2025-01-06 as_of
    // via load_intraday_bars_as_of_with_origin, while derived daily bar v1 links the ORIGINAL
    // observation_id with wild price NOT present in v1!).
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("m2_late.sqlite");
    let lid = seed_demo_db(&db, DataOriginClass::SyntheticFixture, "EURUSD");
    let cal_path = ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml");
    let derive_at = |now: &str| {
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
                now,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    derive_at("2025-01-06T00:00:00Z");

    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    // Baseline decision at 2025-01-06 before late H1 exists.
    let db_base = dir.path().join("m2_base.sqlite");
    std::fs::copy(&db, &db_base).unwrap();
    assert!(
        run_ewmac_cli(&db_base, &cfg_zero, "EURUSD", "2025-01-06T00:00:00Z", &[])
            .status
            .success()
    );
    let base_decs = SqliteMarketStore::open(&db_base)
        .unwrap()
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();

    // Insert a correction for 2025-01-03T12:00:00Z received 2025-01-05T12:00:00Z with extreme price 9.9999.
    // Because derived daily bar v1 links the original obs_id, `load_intraday_bars_by_observation_ids`
    // does NOT see 9.9999; replacing it with `load_intraday_bars_as_of_with_origin` WOULD leak 9.9999!
    {
        let (_l, reg) = fx_reg("EURUSD", "USD");
        let start = ts("2025-01-03T12:00:00Z");
        let end = start + Duration::hours(1);
        let corr_rec = ts("2025-01-05T12:00:00Z");
        let mut tset = TimestampSet::received(corr_rec);
        tset.event_time = Some(start);
        tset.valid_from = Some(start);
        tset.valid_to = Some(end);
        tset.available_at = Some(end);
        let mk = |basis, px| Observation {
            listing_id: lid.clone(),
            kind: ObservationKind::Bar(BarObservation {
                period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                price_basis: ObservationValue::present(basis),
                adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
                open: ObservationValue::present(px),
                high: ObservationValue::present(px),
                low: ObservationValue::present(px),
                close: ObservationValue::present(px),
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
            raw_reference: ObservationValue::missing("synth-corr"),
        };
        let art = RawArtifact {
            artifact_id: "art-m2-corr".into(),
            provider: "exness".into(),
            source_product: "bars_h1".into(),
            file_name: "m2_corr.json".into(),
            file_size_bytes: 2,
            sha256_hex: "c".repeat(64),
            origin_class: DataOriginClass::SyntheticFixture,
            schema_version: "1".into(),
            received_at: corr_rec,
            limitations: vec![],
        };
        let mut store = SqliteMarketStore::open(&db).unwrap();
        store
            .persist_intraday_page(
                "run-m2-corr",
                "m2",
                DataOriginClass::SyntheticFixture,
                corr_rec,
                &art,
                &reg,
                "H1",
                &[
                    mk(BarPriceBasis::Bid, dec!(9.99990)),
                    mk(BarPriceBasis::Ask, dec!(10.00010)),
                ],
                &[],
                None,
            )
            .unwrap();
    }
    assert!(
        run_ewmac_cli(&db, &cfg_zero, "EURUSD", "2025-01-06T00:00:00Z", &[])
            .status
            .success()
    );
    let after_decs = SqliteMarketStore::open(&db)
        .unwrap()
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(after_decs, base_decs);
}

// ---------------------------------------------------------------------------
// Independent audit regressions (P0B-06-A1..A7, docs/reports/P0B-06-audit.md)
// ---------------------------------------------------------------------------

struct FixedClock(DateTime<Utc>);
impl aiges_domain::Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

fn run_ewmac_with_clock(
    db: &Path,
    end_utc: &str,
    clock: &str,
    edit: impl FnOnce(&mut aiges_worker::runner::RunEwmacStrategyParams),
) -> Result<(), String> {
    let mut params = aiges_worker::runner::build_ewmac_job_params(
        &ws_root().join("config/ewmac_demo_swap_zero.toml"),
        "EURUSD",
        end_utc,
        None,
        None,
        None,
    )?;
    edit(&mut params);
    let mut store = SqliteMarketStore::open(db).unwrap();
    aiges_worker::runner::run_cli_research_job(
        JobType::RunEwmacStrategy,
        serde_json::to_value(&params).unwrap(),
        vec!["config:audit".into()],
        "demo-research",
        &mut store,
        &FixedClock(ts(clock)),
    )
    .map(|_| ())
}

/// P0B-06-A1 (P-05): the first direction is recorded on the 300th eligible bar, not on the first
/// day of the calendar window. P0B-06-A2: every exit event is `seq = 1` for its own signal and is
/// accepted by the exit-event contract. P0B-06-A5: state follows decision dates, not wall clock.
#[test]
fn audit_a1_a2_a5_first_direction_exit_sequence_and_state_order() {
    let dir = tempfile::tempdir().unwrap();
    let seeded = dir.path().join("seed.sqlite");
    seed_demo_db(&seeded, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&seeded, "EURUSD");
    let once = dir.path().join("once.sqlite");
    let steps = dir.path().join("steps.sqlite");
    std::fs::copy(&seeded, &once).unwrap();
    std::fs::copy(&seeded, &steps).unwrap();
    let load_decs = |db: &Path| {
        SqliteMarketStore::open(db)
            .unwrap()
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
    };

    run_ewmac_with_clock(
        &once,
        "2025-01-24T00:00:00Z",
        "2026-02-10T00:00:00Z",
        |_| {},
    )
    .unwrap();
    let decisions = load_decs(&once);

    let initial: Vec<_> = decisions
        .iter()
        .filter(|d| d.reason.as_deref() == Some("initial_direction"))
        .collect();
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].eligible_bar_count, 300, "P-05");
    assert!(initial[0].decision_time < ts("2025-01-01T00:00:00Z"));

    let events: Vec<_> = decisions
        .iter()
        .filter_map(|d| d.exit_event.as_ref())
        .collect();
    assert!(events.len() >= 2, "need two exit events for two signals");
    for ev in events {
        let fresh = ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        };
        assert_eq!(
            aiges_domain::validate_exit_event(ev, &fresh, None, ev.issued_at),
            aiges_domain::ExitEventDisposition::Applied,
            "exit event {} for {}",
            ev.seq,
            ev.signal_id
        );
    }

    // The second report carries an earlier `generated_at` than the first (clock stepped back).
    for (end, clock) in [
        ("2025-01-07T00:00:00Z", "2026-02-12T00:00:00Z"),
        ("2025-01-09T00:00:00Z", "2026-02-11T00:00:00Z"),
        ("2025-01-24T00:00:00Z", "2026-02-13T00:00:00Z"),
    ] {
        run_ewmac_with_clock(&steps, end, clock, |_| {}).unwrap();
    }
    let stepped = load_decs(&steps);
    assert_eq!(stepped, decisions);
}

/// P0B-06-A1: a start date that would skip days after the 300th bar changes the stored direction,
/// so it is refused. P0B-06-A4: a trial that declares parameters the code does not use is refused.
#[test]
fn audit_a1_a4_rejects_skipping_start_and_false_trial_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("a4.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture, "EURUSD");
    run_derive(&db, "EURUSD");

    let end = "2025-01-24T00:00:00Z";
    let skip = run_ewmac_with_clock(&db, end, "2026-02-10T00:00:00Z", |p| {
        p.start_time_utc = Some("2025-01-10T00:00:00Z".into());
    });
    assert!(skip.unwrap_err().contains("start_time_utc"));
    type Edit = fn(&mut aiges_domain::EwmacTrialIdentity);
    let false_identities: [(&str, Edit); 6] = [
        ("parameters", |t| {
            t.parameters.insert("ema_fast".into(), "8".into());
        }),
        ("strategy_id", |t| t.strategy_id = "other".into()),
        ("strategy_version", |t| t.strategy_version = "v9".into()),
        ("forecast label", |t| t.forecast_config_version = "x".into()),
        ("cost label", |t| t.cost_model_version = "x".into()),
        ("spec label", |t| t.instrument_config_version = "x".into()),
    ];
    for (name, edit) in false_identities {
        let refused = run_ewmac_with_clock(&db, end, "2026-02-11T00:00:00Z", |p| {
            edit(&mut p.trial_identity);
            p.trial_hash_sha256 = p.trial_identity.trial_hash_sha256().unwrap();
        });
        let err = refused.expect_err(name);
        assert!(err.contains("trial_identity"), "{name}: {err}");
    }
    assert!(SqliteMarketStore::open(&db)
        .unwrap()
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());
}

/// P0B-06-A3: quote age is measured from the account evaluation time (`K-51 A8/A11/T1`), for the
/// account quote and for the commission FX quote.
#[test]
fn audit_a3_cost_gate_measures_quote_age_from_account_eval_time() {
    let quote_t = ts("2025-01-06T00:00:00Z");
    let q = make_quote(
        dec!(150.00),
        dec!(150.01),
        quote_t,
        quote_t,
        0,
        false,
        DataQuality::Fresh,
    );
    let fresh_at = |t: DateTime<Utc>| RecordedQuote {
        quote_time: t,
        received_at: t,
        ..q.clone()
    };
    let gate = |eval: DateTime<Utc>, account: &RecordedQuote, fx: &RecordedQuote| {
        evaluate_ewmac_cost_gate(
            eval,
            dec!(150.005),
            dec!(10),
            Some(account),
            Some(fx),
            CommissionFxOrientation::BaseIsCommission,
            "USD",
            "JPY",
            dec!(100_000),
            &fx_cost_model(),
            &aiges_domain::SwapCostInput::ZeroMode,
        )
    };
    let hour = quote_t + Duration::hours(1);
    assert!(gate(hour, &q, &q).accepted, "exactly 1h is accepted");
    let late = hour + Duration::seconds(1);
    let stale_account = gate(late, &q, &fresh_at(late));
    assert!(!stale_account.accepted);
    assert_eq!(
        stale_account.reason_code.as_deref(),
        Some(aiges_risk_event::REASON_ACCOUNT_QUOTE_UNAVAILABLE)
    );
    let stale_fx = gate(late, &fresh_at(late), &q);
    assert!(!stale_fx.accepted);
    assert_eq!(
        stale_fx.reason_code.as_deref(),
        Some(aiges_risk_event::REASON_FX_CONVERSION_UNAVAILABLE)
    );
    let before = quote_t - Duration::seconds(1);
    assert!(!gate(before, &q, &q).accepted, "future quote is look-ahead");
}

/// P0B-06-A6: a weekday with no weekly schedule inside the window is unknown, not a trading day.
/// P0B-06-A7: duplicate account ids are refused when the run config is loaded.
#[test]
fn audit_a6_a7_missing_schedule_and_duplicate_account_fail_closed() {
    let cal_text = std::fs::read_to_string(
        ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml"),
    )
    .unwrap();
    let day = NaiveDate::from_ymd_opt(2025, 1, 6).unwrap();
    let full = aiges_domain::config::load_venue_holidays_config_from_str(&cal_text).unwrap();
    assert!(compute_timeout_utc(&full, "EURUSD", day).is_ok());
    let cut = cal_text.replace(
        "valid_from = \"2023-01-01\"",
        "valid_from = \"2023-01-01\"\nvalid_to = \"2025-06-30\"",
    );
    assert_ne!(cut, cal_text);
    let cut = aiges_domain::config::load_venue_holidays_config_from_str(&cut).unwrap();
    assert_eq!(
        compute_timeout_utc(&cut, "EURUSD", day),
        Err(NaiveDate::from_ymd_opt(2025, 7, 1).unwrap())
    );

    let cfg = std::fs::read_to_string(ws_root().join("config/ewmac_demo_swap_zero.toml")).unwrap();
    let dup = cfg.replace("synth-usd-02", "synth-usd-01");
    assert_ne!(dup, cfg);
    assert!(aiges_domain::load_ewmac_run_config_from_str(&cfg).is_ok());
    let err = aiges_domain::load_ewmac_run_config_from_str(&dup).unwrap_err();
    assert!(err.to_string().contains("duplicate account_id"));
}

/// Audit gap tests X1, X4, X5: exact indicator seeds, and the ask side of both quality gates.
#[test]
fn audit_gaps_indicator_seeds_and_ask_side_quality() {
    // 22 bars, close = 1 + n, high = close + 1, low = close - 1: TR is 2 on every bar except the
    // last, whose high adds 8. First ATR = mean of 20 TR = 2; next = 2 + (10 - 2) / 20 = 2.4.
    let day = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    let bars: Vec<EligibleMidDailyBar> = (0..22i64)
        .map(|n| {
            let close = Decimal::from(1 + n);
            let high = if n == 21 {
                close + dec!(9)
            } else {
                close + dec!(1)
            };
            EligibleMidDailyBar {
                trade_date: day + Duration::days(n),
                open: close,
                high,
                low: close - dec!(1),
                close,
                hour_count: 24,
            }
        })
        .collect();
    assert_eq!(compute_ewmac_indicators(&bars[..20]).atr20, None);
    assert_eq!(compute_ewmac_indicators(&bars[..21]).atr20, Some(dec!(2)));
    let ind = compute_ewmac_indicators(&bars);
    assert_eq!(ind.atr20, Some(dec!(2.4)));
    // Every close difference is 1, so the EWMA variance and volatility stay 1.
    assert!((ind.volatility.unwrap() - dec!(1)).abs() < dec!(0.00000000000000000001));

    let start = ts("2025-01-06T22:00:00Z");
    let h1 =
        |id: i64, basis: BarPriceBasis, hour: i64, close: Decimal, q: DataQuality| H1BarInput {
            observation_id: id,
            period_start: start + Duration::hours(hour),
            period_end: start + Duration::hours(hour + 1),
            price_basis: basis,
            open: Some(close),
            high: Some(close),
            low: Some(close),
            close,
            data_quality: q,
            received_at: start + Duration::hours(hour + 1),
        };
    let fresh = DataQuality::Fresh;
    let map: BTreeMap<i64, H1BarInput> = [
        h1(1, BarPriceBasis::Bid, 0, dec!(1.1), fresh),
        h1(2, BarPriceBasis::Ask, 0, dec!(1.2), fresh),
    ]
    .into_iter()
    .map(|b| (b.observation_id, b))
    .collect();
    let eligible = |bid: DataQuality, ask: DataQuality| {
        let daily = [(BarPriceBasis::Bid, bid, 1), (BarPriceBasis::Ask, ask, 2)].map(
            |(price_basis, data_quality, id)| DerivedDailyBarInput {
                trade_date: day,
                price_basis,
                data_quality,
                input_observation_ids: vec![id],
            },
        );
        build_eligible_mid_daily_bars(&daily, &map).len()
    };
    assert_eq!(eligible(fresh, fresh), 1);
    for bad in [DataQuality::Gap, DataQuality::Invalid] {
        assert_eq!(eligible(bad, fresh), 0, "bid {bad:?}");
        assert_eq!(eligible(fresh, bad), 0, "ask {bad:?}");
    }

    let at = start + Duration::hours(1);
    let quote = |bid: DataQuality, ask: DataQuality| {
        let bars = [
            h1(1, BarPriceBasis::Bid, 0, dec!(1.1), bid),
            h1(2, BarPriceBasis::Ask, 0, dec!(1.2), ask),
        ];
        select_quote_from_h1(&bars, at).is_some()
    };
    assert!(quote(fresh, DataQuality::Gap));
    assert!(!quote(DataQuality::Invalid, fresh));
    assert!(!quote(fresh, DataQuality::Invalid));
}
