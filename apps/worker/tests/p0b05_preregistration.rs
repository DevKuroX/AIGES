//! Acceptance tests for Batch P0B-05 (`B-11`): locked EWMAC 16/64 v1 preregistration,
//! research gate proof checks (Criterion A), CLI bypass rejection, and synthetic demo digest guard.
//!
//! Strictly uses synthetic data in temporary SQLite databases. NEVER opens `~/.local/share/AIGES`
//! and NEVER uses real historical price data.
//! Worker-internal forward E2E tests that require `#[cfg(test)]` pinned preregistration live in
//! `apps/worker/src/ewmac_job.rs` (`mod p0b05_forward_e2e_tests`), keeping production `aiges-worker`
//! completely free of test-pinned preregistration helpers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::{
    config::load_tier1_master_rules_v2, load_cost_model, load_forecast_combination_config,
    load_gap_profile_v2, load_venue_holidays_config, preregistration_sha256_lf, utc_from_text,
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument,
    CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal,
    EventDecision, EwmacDataPurpose, ExitEventSequenceState, InstrumentRegistration,
    InstrumentSpecEntry, Listing, MarketClass, Observation, ObservationKind, ObservationValue,
    PositionState, PreregisteredForwardOriginProof, PriceAdjustmentBasis, ProviderId, RawArtifact,
    RealForwardAuditInput, RealProvenanceAuditInput, SwapMode, Symbol, TeamLifecycle,
    TeamPermission, TeamRecord, TeamRole, TimestampSet, VenueHolidayConfig, VenueId, VolumeKind,
    CALENDAR_SHA256_PENDING_P0A25, EWMAC_STRATEGY_ID, PREREGISTRATION_EWMAC_V1_PATH,
    PREREGISTRATION_EWMAC_V1_SHA256, REASON_HISTORICAL_EVALUATION_LOCKED,
    REASON_PREREGISTRATION_HASH_MISMATCH,
};
use aiges_research::ewmac::{evaluate_ewmac_decision, evaluate_ewmac_decision_with_proof};
use aiges_research::EwmacDecisionInput;
use aiges_storage::SqliteMarketStore;
use aiges_worker::runner::build_ewmac_job_params_with_purpose;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal_macros::dec;

const EXPECTED_DEMO_DIGEST_ZERO: &str =
    "229d5f32385b3797c7faf35d547c4aedca3c90147005963e42e177f7aa4179d4";
const EXPECTED_DEMO_DIGEST_FULL: &str =
    "a97e9b9e79c25324a7b39fbbe6587d07eb431f2f62070e8e6bbdb66fd882ca47";

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn ws_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ts(s: &str) -> DateTime<Utc> {
    utc_from_text(s).unwrap()
}

fn toml_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn write_test_calendar_with_instruments(
    dir: &Path,
    name: &str,
    version: &str,
    instruments: &[&str],
) -> (PathBuf, VenueHolidayConfig) {
    let cal_path = dir.join(name);
    let inst_toml = instruments
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let content = format!(
        r#"version = "{version}"
venue_id = "EXNESS_FX"
source = "synthetic_test_calendar_p0b05"
source_url = "https://example.invalid/synthetic-test-calendar-p0b05"
accessed_utc = "2026-12-29"
valid_from = "2026-12-28"
valid_to = "2027-12-28"

[[regular_week]]
instruments = [{inst_toml}]
valid_from = "2025-01-01"
evidence_from = "2026-12-28"
source = "synthetic_test_schedule_p0b05"
observed_utc = "2026-12-28T00:00:00Z"
sessions = [
  {{ weekday = "Sun", open_utc = "22:00:00", close_utc = "23:59:59" }},
  {{ weekday = "Mon", open_utc = "00:00:00", close_utc = "23:59:59" }},
  {{ weekday = "Tue", open_utc = "00:00:00", close_utc = "23:59:59" }},
  {{ weekday = "Wed", open_utc = "00:00:00", close_utc = "23:59:59" }},
  {{ weekday = "Thu", open_utc = "00:00:00", close_utc = "23:59:59" }},
  {{ weekday = "Fri", open_utc = "00:00:00", close_utc = "21:59:59" }},
]

[[closure]]
instruments = [{inst_toml}]
date = "2027-01-01"
kind = "full_day"
name = "Synthetic New Year 2027"
source = "synthetic_test_calendar_p0b05"
observed_utc = "2026-12-28T00:00:00Z"
status = "synthetic_test_only"
reason = "synthetic_test_holiday"

[[closure]]
instruments = [{inst_toml}]
date = "2027-12-25"
kind = "full_day"
name = "Synthetic Christmas 2027"
source = "synthetic_test_calendar_p0b05"
observed_utc = "2026-12-28T00:00:00Z"
status = "synthetic_test_only"
reason = "synthetic_test_holiday"
"#
    );
    std::fs::write(&cal_path, content).unwrap();
    let cfg = load_venue_holidays_config(&cal_path).unwrap();
    (cal_path, cfg)
}

fn write_test_calendar(dir: &Path) -> (PathBuf, VenueHolidayConfig) {
    write_test_calendar_with_instruments(
        dir,
        "test_cal_v0_3_2027.toml",
        "exness_calendar_v0.3",
        &["EURUSD"],
    )
}

fn write_test_instrument_specs(dir: &Path) -> PathBuf {
    let p = dir.join("instrument_specs_exness_major_test.toml");
    let content = r#"version = "instrument-specs-exness-fx-major-v0.1"
status = "preregistered_forward_v1"

[[instruments]]
canonical_instrument = "EURUSD"
base_currency = "EUR"
quote_currency = "USD"
contract_size = "100000"
tick_size = "0.00001"
lot_min = "0.01"
lot_step = "0.01"
margin_requirement_rate = "0.01"
"#;
    std::fs::write(&p, content).unwrap();
    p
}

fn write_forward_run_config(
    dir: &Path,
    name: &str,
    swap_mode: &str,
    cal_path: &Path,
    inst_path: &Path,
    gap_profile_path: &Path,
) -> PathBuf {
    let p = dir.join(name);
    let content = format!(
        r#"version = "ewmac-run-config-v1"
status = "preregistered_forward_v1"
data_purpose = "forward"
swap_mode = "{swap_mode}"
calendar_path = "{}"
forecast_config_path = "{}"
cost_model_path = "{}"
master_rules_path = "{}"
gap_profile_path = "{}"
instrument_config_path = "{}"

[[accounts]]
account_id = "fwd-usd-01"
account_currency = "USD"
equity = "100000"
margin_used = "0"
"#,
        toml_path(cal_path),
        toml_path(&ws_root().join("config/forecast_combination.ewmac_v1.toml")),
        toml_path(&ws_root().join("config/cost_model.fx_exploratory_v0_1.toml")),
        toml_path(&ws_root().join("config/master_rules.tier1_exploratory_v0_2.toml")),
        toml_path(gap_profile_path),
        toml_path(inst_path),
    );
    std::fs::write(&p, content).unwrap();
    p
}

fn build_test_preregistration_toml(cal_cfg: &VenueHolidayConfig) -> (String, String) {
    let locked_path = ws_root().join(PREREGISTRATION_EWMAC_V1_PATH);
    let raw = std::fs::read_to_string(&locked_path).unwrap();
    let locked_v04_sha = "f4a6b16183c2906b91488393a7cdcc54993b5f67dfe9a16b46faef43d96a61bf";
    let patched = raw
        .replace(
            r#"version = "exness_calendar_v0.4""#,
            &format!(r#"version = "{}""#, cal_cfg.version),
        )
        .replace(locked_v04_sha, &cal_cfg.sha256);
    let sha = preregistration_sha256_lf(&patched);
    (patched, sha)
}

fn make_real_audit_input(
    cal_cfg: &VenueHolidayConfig,
    origin: DataOriginClass,
) -> RealForwardAuditInput {
    let fc = load_forecast_combination_config(
        &ws_root().join("config/forecast_combination.ewmac_v1.toml"),
    )
    .unwrap();
    let cm =
        load_cost_model(&ws_root().join("config/cost_model.fx_exploratory_v0_1.toml")).unwrap();
    let mr = load_tier1_master_rules_v2(
        &ws_root().join("config/master_rules.tier1_exploratory_v0_2.toml"),
    )
    .unwrap();
    let gp =
        load_gap_profile_v2(&ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml")).unwrap();
    let mut parameters = BTreeMap::new();
    parameters.insert("ema_fast".into(), "16".into());
    parameters.insert("ema_slow".into(), "64".into());
    parameters.insert("vol_ewma_span".into(), "32".into());
    parameters.insert("atr_period".into(), "20".into());
    parameters.insert("forecast_scalar".into(), "4.1".into());
    parameters.insert("entry_atr_mult".into(), "0.25".into());
    parameters.insert("sl_atr_mult".into(), "4".into());
    parameters.insert("warmup_bars".into(), "300".into());
    parameters.insert("timeout_trading_days".into(), "250".into());
    parameters.insert("expiry_hours".into(), "24".into());
    parameters.insert("max_quote_age_seconds".into(), "3600".into());
    parameters.insert("cost_atr_max_ratio".into(), "0.2".into());
    parameters.insert("swap_expected_nights".into(), "70".into());
    RealForwardAuditInput {
        purpose: EwmacDataPurpose::Forward,
        strategy_id: "ewmac-16-64".into(),
        strategy_version: "v1".into(),
        parameters,
        instrument: "EURUSD".into(),
        swap_mode: SwapMode::Zero,
        day_boundary_utc: "00:00".into(),
        weekend_rule: "merge_sunday_into_monday".into(),
        derived_daily_algorithm: "derived_daily_h1_v2".into(),
        calendar_version: cal_cfg.version.clone(),
        calendar_sha256: cal_cfg.sha256.clone(),
        calendar_valid_from: cal_cfg.valid_from,
        calendar_valid_to: cal_cfg.valid_to,
        run_end_utc: ts("2027-01-15T00:00:00Z"),
        forecast_version: fc.version,
        forecast_sha256: fc.sha256,
        cost_model_version: cm.version,
        cost_model_sha256: cm.sha256,
        master_rules_version: mr.version,
        master_rules_sha256: mr.sha256,
        gap_profile_version: gp.version,
        gap_profile_status: gp.status,
        gap_profile_sha256: gp.sha256,
        gap_profile_data_cutoff: gp.data_cutoff,
        instrument_spec: InstrumentSpecEntry {
            canonical_instrument: "EURUSD".into(),
            base_currency: "EUR".into(),
            quote_currency: "USD".into(),
            contract_size: dec!(100000),
            tick_size: dec!(0.00001),
            lot_min: dec!(0.01),
            lot_step: dec!(0.01),
            margin_requirement_rate: dec!(0.01),
        },
        provenance: RealProvenanceAuditInput {
            raw_artifacts: vec![("run-1".into(), "art-1".into(), Some(origin))],
            raw_payload_pages: vec![(1, Some(origin))],
            read_h1_bars: vec![(1, "run-1".into(), "art-1".into(), Some(origin))],
        },
    }
}

fn seed_minimal_hist_db(db: &Path) {
    let (sym, lid) = exness_listing_id("EURUSD").unwrap();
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
            price_currency: CurrencyCode::new("USD").unwrap(),
            settlement_currency: CurrencyCode::new("USD").unwrap(),
            contract_type: ContractType::Cfd,
            valid_from: None,
            valid_to: None,
        },
        name: None,
        equity: None,
        delisting_or_maturity_date: None,
        source_product: "bars_h1".into(),
    };
    let slot = NaiveDate::from_ymd_opt(2026, 12, 29)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap()
        .and_utc();
    let slot_end = slot + Duration::hours(1);
    let mut tset = TimestampSet::received(slot_end);
    tset.event_time = Some(slot);
    tset.valid_from = Some(slot);
    tset.valid_to = Some(slot_end);
    tset.available_at = Some(slot_end);
    let obs = vec![Observation {
        listing_id: lid,
        kind: ObservationKind::Bar(BarObservation {
            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
            price_basis: ObservationValue::present(BarPriceBasis::Bid),
            adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
            open: ObservationValue::present(dec!(1.10000)),
            high: ObservationValue::present(dec!(1.10100)),
            low: ObservationValue::present(dec!(1.09900)),
            close: ObservationValue::present(dec!(1.10000)),
            volume: ObservationValue::present(dec!(10)),
            volume_kind: ObservationValue::present(VolumeKind::Tick),
            turnover: ObservationValue::not_applicable("fx"),
            trade_count: ObservationValue::not_applicable("fx"),
        }),
        unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        timestamps: tset,
        raw_reference: ObservationValue::missing("c3"),
    }];
    let rec = ts("2027-01-15T00:00:00Z");
    let mut store = SqliteMarketStore::open(db).unwrap();
    let art = RawArtifact {
        artifact_id: "art-c3".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "c3.json".into(),
        file_size_bytes: 2,
        sha256_hex: "0".repeat(64),
        origin_class: DataOriginClass::ReconstructedHistorical,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec!["mechanism test only".into()],
    };
    store
        .persist_intraday_page(
            "run-c3",
            "c3",
            DataOriginClass::ReconstructedHistorical,
            rec,
            &art,
            &reg,
            "H1",
            &obs,
            &[],
            None,
        )
        .unwrap();
    store
        .register_team(
            &TeamRecord {
                team_id: "fwd-research".into(),
                role: TeamRole::ResearchTeam,
                market_class: MarketClass::Forex,
                allowed_venues: vec!["EXNESS".into()],
                allowed_instruments: vec!["*".into()],
                permissions: vec![TeamPermission::RunResearch],
                lifecycle: TeamLifecycle::Active,
                rules_version: "p0b05-test-v1".into(),
                max_concurrent_jobs: 2,
                last_heartbeat_at: None,
                registered_at: rec,
                updated_at: rec,
            },
            "test",
            "p0b05",
        )
        .unwrap();
    let _ = (Weekday::Mon, DERIVED_DAILY_ALGORITHM_VERSION, Decimal::ZERO);
    let _ = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap().weekday();
}

// Criterion 1 (PRD 12.4, K-49)
#[test]
fn c1_locked_preregistration_hash_rejects_single_byte_change() {
    let locked_path = ws_root().join(PREREGISTRATION_EWMAC_V1_PATH);
    let raw = std::fs::read_to_string(&locked_path).unwrap();
    assert_eq!(
        preregistration_sha256_lf(&raw),
        PREREGISTRATION_EWMAC_V1_SHA256
    );

    // Real finalized exness_calendar_v0.4 from PR #137 (301bdec) passes locked verifier.
    let v04_cal =
        load_venue_holidays_config(&ws_root().join("config/venue_calendar.exness_v0_4.toml"))
            .unwrap();
    let v04_input = make_real_audit_input(&v04_cal, DataOriginClass::ForwardRecorded);
    let proof = PreregisteredForwardOriginProof::verify_locked_ewmac_v1(&raw, &v04_input)
        .expect("finalized v0.4 calendar must pass verify_locked_ewmac_v1");
    assert_eq!(proof.calendar_version(), "exness_calendar_v0.4");
    assert_eq!(proof.calendar_sha256(), v04_cal.sha256);

    // Pending calendar.sha256 marker is still rejected fail-closed.
    let pending_toml = raw.replace(&v04_cal.sha256, CALENDAR_SHA256_PENDING_P0A25);
    let pending_sha = preregistration_sha256_lf(&pending_toml);
    let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
        &pending_toml,
        &pending_sha,
        &v04_input,
    )
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("calendar.sha256") && err.contains("not yet finalized"),
        "got: {err}"
    );

    // Flip 1 byte in comment/id, whitespace, and parameter value.
    let comment_flip = raw.replacen("ewmac-16-64-v1-p0b05", "Ewmac-16-64-v1-p0b05", 1);
    assert_ne!(comment_flip, raw);
    let param_flip = raw.replacen(r#"ema_fast = "16""#, r#"ema_fast = "17""#, 1);
    assert_ne!(param_flip, raw);
    for tampered in [comment_flip, format!("{raw}\n"), param_flip] {
        let e = PreregisteredForwardOriginProof::verify_locked_ewmac_v1(&tampered, &v04_input)
            .unwrap_err()
            .to_string();
        assert!(e.contains(REASON_PREREGISTRATION_HASH_MISMATCH), "got: {e}");
    }
}

// Criterion 2 (PRD 12.4, K-49)
#[test]
fn c2_every_field_mismatch_rejected_naming_field() {
    let dir = tempfile::tempdir().unwrap();
    let (_, cal_cfg) = write_test_calendar(dir.path());
    let (toml, sha) = build_test_preregistration_toml(&cal_cfg);
    let base = make_real_audit_input(&cal_cfg, DataOriginClass::ForwardRecorded);
    assert!(
        PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
            &toml, &sha, &base
        )
        .is_ok()
    );

    let mut cases: Vec<(&str, RealForwardAuditInput)> = Vec::new();
    macro_rules! bad {
        ($field:expr, |$x:ident| $body:block) => {{
            let mut $x = base.clone();
            $body
            cases.push(($field, $x));
        }};
    }
    bad!("strategy_id", |x| {
        x.strategy_id = "idx-pullback".into();
    });
    bad!("strategy_version", |x| {
        x.strategy_version = "v2".into();
    });
    bad!("parameters.ema_fast", |x| {
        x.parameters.insert("ema_fast".into(), "8".into());
    });
    bad!("parameters.ema_slow", |x| {
        x.parameters.insert("ema_slow".into(), "32".into());
    });
    bad!("parameters.extra_param", |x| {
        x.parameters.insert("extra_param".into(), "1".into());
    });
    bad!("universe.instruments", |x| {
        x.instrument = "EURGBP".into();
    });
    bad!("tick_size", |x| {
        x.instrument_spec.tick_size = dec!(0.0001);
    });
    bad!("contract_size", |x| {
        x.instrument_spec.contract_size = dec!(1000);
    });
    bad!("bar_definition.day_boundary_utc", |x| {
        x.day_boundary_utc = "05:00".into();
    });
    bad!("bar_definition.weekend_rule", |x| {
        x.weekend_rule = "keep_sunday".into();
    });
    bad!("bar_definition.derived_daily_algorithm", |x| {
        x.derived_daily_algorithm = "derived_daily_h1_v1".into();
    });
    bad!("calendar.version", |x| {
        x.calendar_version = "exness_calendar_v0.2".into();
    });
    bad!("calendar.sha256", |x| {
        x.calendar_sha256 = "f".repeat(64);
    });
    bad!("calendar.valid_from", |x| {
        x.calendar_valid_from = NaiveDate::from_ymd_opt(2028, 1, 1).unwrap();
    });
    bad!("calendar.valid_to", |x| {
        x.calendar_valid_to = NaiveDate::from_ymd_opt(2027, 1, 3).unwrap();
    });
    bad!("run_end_utc", |x| {
        x.run_end_utc = ts("2028-01-01T00:00:00Z");
    });
    bad!("configs.forecast_combination.version", |x| {
        x.forecast_version = "wrong".into();
    });
    bad!("configs.forecast_combination.sha256", |x| {
        x.forecast_sha256 = "f".repeat(64);
    });
    bad!("configs.cost_model.version", |x| {
        x.cost_model_version = "wrong".into();
    });
    bad!("configs.cost_model.sha256", |x| {
        x.cost_model_sha256 = "f".repeat(64);
    });
    bad!("configs.master_rules.version", |x| {
        x.master_rules_version = "wrong".into();
    });
    bad!("configs.master_rules.sha256", |x| {
        x.master_rules_sha256 = "f".repeat(64);
    });
    bad!("configs.gap_profile.version", |x| {
        x.gap_profile_version = "wrong".into();
    });
    bad!("configs.gap_profile.status", |x| {
        x.gap_profile_status = "synthetic_test_only".into();
    });
    bad!("configs.gap_profile.sha256", |x| {
        x.gap_profile_sha256 = "f".repeat(64);
    });
    bad!("configs.gap_profile.data_cutoff", |x| {
        x.gap_profile_data_cutoff = ts("2027-01-04T00:00:00Z");
    });

    for (expected_field, input) in cases {
        let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
            &toml, &sha, &input,
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains(expected_field),
            "expected error mentioning '{expected_field}', got: {err}"
        );
    }

    // Undeclared swap_mode rejected naming swap_mode.
    let no_zero_toml = toml.replace(r#"swap_mode = "zero""#, r#"swap_mode = "full""#);
    let no_zero_sha = preregistration_sha256_lf(&no_zero_toml);
    let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
        &no_zero_toml,
        &no_zero_sha,
        &base,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("swap_mode"), "got: {err}");

    // K-41: TOML whose gap_profile data_cutoff >= forward_start rejected directly even with matching input & SHA.
    let bad_cutoff_toml = toml.replace(
        r#"data_cutoff = "2026-12-18T22:00:00.000000Z""#,
        r#"data_cutoff = "2027-01-04T00:00:00Z""#,
    );
    assert_ne!(bad_cutoff_toml, toml);
    let bad_cutoff_sha = preregistration_sha256_lf(&bad_cutoff_toml);
    let mut bad_cutoff_input = base.clone();
    bad_cutoff_input.gap_profile_data_cutoff = ts("2027-01-04T00:00:00Z");
    let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
        &bad_cutoff_toml,
        &bad_cutoff_sha,
        &bad_cutoff_input,
    )
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("data_cutoff") && err.contains("forward_start"),
        "got: {err}"
    );

    // Domain verifier rejects synthetic_fixture row mixed into real provenance directly (K-56).
    let mut mixed_prov_input = base.clone();
    mixed_prov_input.provenance.raw_artifacts.push((
        "run-synth".into(),
        "art-synth".into(),
        Some(DataOriginClass::SyntheticFixture),
    ));
    let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
        &toml,
        &sha,
        &mixed_prov_input,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("synthetic_fixture"), "got: {err}");
}

// Criterion 3 (K-49, K-56, OD-08)
#[test]
fn c3_historical_evaluation_always_rejected_zero_rows() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("hist.sqlite");
    let (cal_path, _) = write_test_calendar(dir.path());
    let inst_path = write_test_instrument_specs(dir.path());
    let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
    let run_cfg = write_forward_run_config(
        dir.path(),
        "fwd_zero.toml",
        "zero",
        &cal_path,
        &inst_path,
        &gp_path,
    );
    seed_minimal_hist_db(&db);

    let out = Command::new(bin_path())
        .args([
            "run-ewmac",
            "--db",
            db.to_str().unwrap(),
            "--config",
            run_cfg.to_str().unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            "2027-01-12T00:00:00Z",
            "--data-purpose",
            "historical_evaluation",
            "--team",
            "fwd-research",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(REASON_HISTORICAL_EVALUATION_LOCKED),
        "got: {stderr}"
    );

    let store = SqliteMarketStore::open(&db).unwrap();
    assert!(store
        .load_strategy_trials(Some(EWMAC_STRATEGY_ID))
        .unwrap()
        .is_empty());
    assert!(store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());
    assert!(store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());

    let param_err = build_ewmac_job_params_with_purpose(
        &run_cfg,
        "EURUSD",
        "2027-01-12T00:00:00Z",
        None,
        Some(false),
        Some(false),
        Some(EwmacDataPurpose::HistoricalEvaluation),
    )
    .unwrap_err();
    assert!(param_err.contains(REASON_HISTORICAL_EVALUATION_LOCKED));
}

// Criterion 8 (K-53): synthetic demo digests unchanged
#[test]
fn c8_synthetic_demo_digests_unchanged() {
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_aiges-worker"))
        .parent()
        .unwrap()
        .join("examples")
        .join(if cfg!(windows) {
            "ewmac_synthetic_demo.exe"
        } else {
            "ewmac_synthetic_demo"
        });
    if !exe.exists() {
        eprintln!("SKIPPED: build example first with `cargo build -p aiges-worker --example ewmac_synthetic_demo`");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(&exe)
        .args(["--output-dir", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "demo failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(&format!(
        "COMBINED_DEMO_DIGEST_ZERO={EXPECTED_DEMO_DIGEST_ZERO}"
    )));
    assert!(stdout.contains(&format!(
        "COMBINED_DEMO_DIGEST_FULL={EXPECTED_DEMO_DIGEST_FULL}"
    )));
    assert!(stdout.contains("SP03_UNIQUE_TRIALS=0"));
}

// Criterion 9 (K-55, K-56): CLI has no bypass flag
#[test]
fn c9_cli_rejects_bypass_flags() {
    for flag in [
        "--skip-preregistration",
        "--preregistration-path",
        "--preregistration-sha256",
        "--allow-historical-evaluation",
    ] {
        let out = Command::new(bin_path())
            .args(["run-ewmac", flag, "anything"])
            .output()
            .unwrap();
        assert!(!out.status.success(), "CLI must reject unknown flag {flag}");
    }
}

// Criterion A (PROMPT-P0B-05-LANJUT, K-55, K-56):
// Research gate rejects non-synthetic without proof, mismatched origin, instrument, calendar, and
// decision_time outside proof window.
#[test]
fn ca_research_gate_enforces_proof_origin_instrument_calendar_and_time() {
    let dir = tempfile::tempdir().unwrap();
    let (_, cal_cfg) = write_test_calendar_with_instruments(
        dir.path(),
        "cal_multi.toml",
        "exness_calendar_v0.3",
        &["EURUSD", "USDJPY"],
    );
    let mut cal_diff_version = cal_cfg.clone();
    cal_diff_version.version = "exness_calendar_v0.4".to_string();
    let mut cal_diff_sha = cal_cfg.clone();
    cal_diff_sha.sha256 = "c".repeat(64);

    let fc = load_forecast_combination_config(
        &ws_root().join("config/forecast_combination.ewmac_v1.toml"),
    )
    .unwrap();
    let (toml, sha) = build_test_preregistration_toml(&cal_cfg);
    let audit_input = make_real_audit_input(&cal_cfg, DataOriginClass::ReconstructedHistorical);
    let proof = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
        &toml,
        &sha,
        &audit_input,
    )
    .unwrap();

    fn make_input<'a>(
        fc: &'a aiges_domain::ForecastCombinationConfig,
        instrument: &'a str,
        calendar: &'a VenueHolidayConfig,
        decision_time: DateTime<Utc>,
        data_origin: DataOriginClass,
    ) -> EwmacDecisionInput<'a> {
        EwmacDecisionInput {
            instrument,
            decision_time,
            calendar,
            forecast_config: fc,
            config_versions_sha256: BTreeMap::new(),
            engine_version: "test",
            tick_size: dec!(0.00001),
            warm_up_active: false,
            warm_up_status: "not_configured",
            event_status: EventDecision::Warning,
            eligible_bars_up_to_prev: &[],
            previous_trading_day_eligible: false,
            signal_quote: None,
            prior_direction: None,
            prior_signal: None,
            prior_exit_seq_state: ExitEventSequenceState {
                last_applied_seq: None,
                position: PositionState::Open,
            },
            data_origin,
        }
    }

    // 1. Synthetic-only `evaluate_ewmac_decision` rejects non-synthetic origins without proof.
    for origin in [
        DataOriginClass::ReconstructedHistorical,
        DataOriginClass::ForwardRecorded,
    ] {
        let inp = make_input(&fc, "EURUSD", &cal_cfg, ts("2027-01-05T00:00:00Z"), origin);
        let err = evaluate_ewmac_decision(&inp).unwrap_err().to_string();
        assert!(err.contains("non_synthetic_input"), "got: {err}");
    }

    // 2. Valid matching input succeeds with proof.
    let ok_inp = make_input(
        &fc,
        "EURUSD",
        &cal_cfg,
        ts("2027-01-05T00:00:00Z"),
        DataOriginClass::ReconstructedHistorical,
    );
    assert!(evaluate_ewmac_decision_with_proof(&ok_inp, &proof).is_ok());

    // 3. Mismatched origin (ForwardRecorded or SyntheticFixture vs proof=ReconstructedHistorical).
    for bad_origin in [
        DataOriginClass::ForwardRecorded,
        DataOriginClass::SyntheticFixture,
    ] {
        let inp = make_input(
            &fc,
            "EURUSD",
            &cal_cfg,
            ts("2027-01-05T00:00:00Z"),
            bad_origin,
        );
        let err = evaluate_ewmac_decision_with_proof(&inp, &proof)
            .unwrap_err()
            .to_string();
        assert!(err.contains("data_origin"), "got: {err}");
    }

    // 4. Mismatched instrument (USDJPY IS in calendar, so only the proof check rejects it).
    let bad_inst = make_input(
        &fc,
        "USDJPY",
        &cal_cfg,
        ts("2027-01-05T00:00:00Z"),
        DataOriginClass::ReconstructedHistorical,
    );
    let err = evaluate_ewmac_decision_with_proof(&bad_inst, &proof)
        .unwrap_err()
        .to_string();
    assert!(err.contains("instrument"), "got: {err}");

    // 5. Mismatched calendar version or SHA-256.
    for bad_cal in [&cal_diff_version, &cal_diff_sha] {
        let inp = make_input(
            &fc,
            "EURUSD",
            bad_cal,
            ts("2027-01-05T00:00:00Z"),
            DataOriginClass::ReconstructedHistorical,
        );
        let err = evaluate_ewmac_decision_with_proof(&inp, &proof)
            .unwrap_err()
            .to_string();
        assert!(err.contains("calendar"), "got: {err}");
    }

    // 6. decision_time outside proof window (before allowed_decision_start & after allowed_decision_end).
    for bad_time in [
        proof.allowed_decision_start() - Duration::days(1),
        proof.allowed_decision_end() + Duration::days(1),
    ] {
        let inp = make_input(
            &fc,
            "EURUSD",
            &cal_cfg,
            bad_time,
            DataOriginClass::ReconstructedHistorical,
        );
        let err = evaluate_ewmac_decision_with_proof(&inp, &proof)
            .unwrap_err()
            .to_string();
        assert!(err.contains("decision_time"), "got: {err}");
    }
}
