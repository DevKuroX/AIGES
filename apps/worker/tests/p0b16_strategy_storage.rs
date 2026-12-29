//! Comprehensive acceptance tests for Batch P0B-16 (Option B general append-only strategy
//! storage, K-56, P0B-06-A8, P0B-06-A9, P0B-06-A10 storage part, AUD-P0-RESEARCH-26).
//!
//! Strictly synthetic data only. Never opens `~/.local/share/AIGES`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::{
    compute_ewmac_decisions_digest, load_venue_holidays_config, AttemptOutcome, BarObservation,
    BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument, CanonicalInstrumentId, Clock,
    ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal, ErrorClass,
    EwmacAccountDecisionRecord, EwmacDecisionKind, EwmacDecisionRecord, ExitEvent,
    ExitEventDisposition, ExitEventFailureRecord, ExitEventRejection, InstrumentRegistration,
    InvocationMode, JobScope, JobStatus, JobType, Listing, MarketClass, NewJob, Observation,
    ObservationKind, ObservationValue, PriceAdjustmentBasis, PriorExitEventStatus, ProviderId,
    RawArtifact, ReportContract, Symbol, TeamLifecycle, TeamPermission, TeamRecord, TeamRole,
    TimestampSet, VenueHolidayConfig, VenueId, VolumeKind, EWMAC_STRATEGY_ID,
    REASON_NON_SYNTHETIC_INPUT, REPORT_SCHEMA_VERSION,
};
use aiges_storage::{
    seed_legacy_v15_option_a_db_for_test, FinishOutcome, NewStrategyRun, NewStrategyTrial,
    ResearchJobSubmitOutcome, SqliteMarketStore, StrategyRunCommit,
};
use aiges_worker::runner::{
    build_ewmac_job_params, finish_job_result, run_cli_research_job, JobRunOutput,
};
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
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

struct TestClock(DateTime<Utc>);
impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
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

/// Listing and instrument registration used by every fixture in this file.
fn demo_registration() -> (aiges_domain::ListingId, InstrumentRegistration) {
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
    (lid, reg)
}

fn seed_demo_db(db: &Path, origin: DataOriginClass) -> aiges_domain::ListingId {
    let cal = demo_cal();
    let (lid, reg) = demo_registration();
    let (sym, _) = exness_listing_id("EURUSD").unwrap();
    let mut trading_days = Vec::new();
    let mut cur = NaiveDate::from_ymd_opt(2023, 9, 1).unwrap();
    let end_day = NaiveDate::from_ymd_opt(2025, 2, 10).unwrap();
    while cur <= end_day {
        if is_demo_trading_day(&cal, &sym, cur) {
            trading_days.push(cur);
        }
        cur += Duration::days(1);
    }

    let mut obs = Vec::new();
    let half_spread = dec!(0.00005);
    for (idx, &day) in trading_days.iter().enumerate() {
        let c = synth_close_for_day(idx, day);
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
                    raw_reference: ObservationValue::missing("synthetic_p0b16"),
                });
            }
        }
    }

    let rec = ts("2025-02-15T00:00:00Z");
    let art = RawArtifact {
        artifact_id: "art-p0b16".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "p0b16_synth.json".into(),
        file_size_bytes: 2,
        sha256_hex: "0".repeat(64),
        origin_class: origin,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec!["synthetic test fixture".into()],
    };
    let mut store = SqliteMarketStore::open(db).unwrap();
    store
        .persist_intraday_page(
            "run-p0b16-seed",
            "p0b16",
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
    store
        .register_team(
            &TeamRecord {
                team_id: "demo-research".into(),
                role: TeamRole::ResearchTeam,
                market_class: MarketClass::Forex,
                allowed_venues: vec!["EXNESS".into()],
                allowed_instruments: vec!["*".into()],
                permissions: vec![TeamPermission::RunResearch],
                lifecycle: TeamLifecycle::Active,
                rules_version: "p0b16-test-v1".into(),
                max_concurrent_jobs: 2,
                last_heartbeat_at: None,
                registered_at: rec,
                updated_at: rec,
            },
            "test",
            "p0b16",
        )
        .unwrap();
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

fn run_ewmac_cli(db: &Path, cfg: &Path, end_utc: &str) -> std::process::Output {
    Command::new(bin_path())
        .args([
            "run-ewmac",
            "--db",
            db.to_str().unwrap(),
            "--config",
            cfg.to_str().unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            end_utc,
            "--team",
            "demo-research",
        ])
        .output()
        .unwrap()
}

fn run_ewmac_in_process(
    store: &mut SqliteMarketStore,
    cfg: &Path,
    end_utc: &str,
    clock_utc: &str,
) -> Result<aiges_worker::runner::CliJobOutcome, String> {
    let params = build_ewmac_job_params(cfg, "EURUSD", end_utc, None, None, None)?;
    run_cli_research_job(
        JobType::RunEwmacStrategy,
        serde_json::to_value(&params).unwrap(),
        vec!["config:p0b16".into()],
        "demo-research",
        store,
        &TestClock(ts(clock_utc)),
    )
}

/// Criterion 2: Trial and run are committed BEFORE the first decision is computed;
/// a forced kill (or dropped/interrupted run) leaves an open run without an outcome row and 0 decisions.
#[test]
fn c2_trial_and_run_committed_before_first_decision_and_interrupted_visible() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c2.sqlite");
    let lid = seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");

    // Part A: Real process spawned and killed as soon as `strategy_runs` row is committed
    // (before commit finishes), verifying pre-decision commit + visibly interrupted run + 0 decisions.
    let mut saw_interrupted = false;
    for attempt in 0..8 {
        let db_kill = dir.path().join(format!("c2_kill_{attempt}.sqlite"));
        std::fs::copy(&db, &db_kill).unwrap();
        let mut child = Command::new(bin_path())
            .args([
                "run-ewmac",
                "--db",
                db_kill.to_str().unwrap(),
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

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            if let Ok(ro) = SqliteMarketStore::open_existing_read_only(&db_kill) {
                let run_cnt = ro
                    .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
                    .map(|v| v.len())
                    .unwrap_or(0);
                if run_cnt >= 1 {
                    let _ = child.kill();
                    break;
                }
            }
            if child.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let _ = child.wait();

        let store = SqliteMarketStore::open(&db_kill).unwrap();
        let runs = store
            .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let decs = store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        if let Some(r) = runs.first() {
            if r.outcome.is_none() {
                // Caught right in the window after pre-decision commit and before final commit!
                assert_eq!(decs.len(), 0, "interrupted run must leave 0 decisions");
                assert_eq!(
                    store
                        .load_strategy_trials(Some(EWMAC_STRATEGY_ID))
                        .unwrap()
                        .len(),
                    1
                );
                // Re-running after crash converges cleanly to the exact digest and leaves
                // the interrupted run intact (no UPDATE) alongside the new succeeded run!
                drop(store);
                let recovery = run_ewmac_cli(&db_kill, &cfg_zero, "2025-01-24T00:00:00Z");
                assert!(recovery.status.success());
                let after = SqliteMarketStore::open(&db_kill).unwrap();
                let runs_after = after
                    .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
                    .unwrap();
                assert_eq!(runs_after.len(), 2);
                assert!(
                    runs_after[0].outcome.is_none(),
                    "original interrupted run must remain without outcome (no UPDATE)"
                );
                assert_eq!(
                    runs_after[1]
                        .outcome
                        .as_ref()
                        .unwrap()
                        .decisions_digest_sha256
                        .as_deref(),
                    Some(EXPECTED_DEMO_DIGEST_ZERO)
                );
                saw_interrupted = true;
                break;
            }
        }
    }
    assert!(
        saw_interrupted,
        "expected to observe trial+run committed BEFORE final decisions commit on SIGKILL"
    );

    // Part B: Deterministic in-process proof via `begin_strategy_run` followed by immediate drop
    // (simulating crash before first decision) — verifies 1 trial, 1 run with outcome=None, 0 decisions.
    let db_det = dir.path().join("c2_det.sqlite");
    std::fs::copy(&db, &db_det).unwrap();
    let params = build_ewmac_job_params(
        &cfg_zero,
        "EURUSD",
        "2025-01-24T00:00:00Z",
        None,
        None,
        None,
    )
    .unwrap();
    {
        let mut store = SqliteMarketStore::open(&db_det).unwrap();
        let sub = store
            .submit_research_job(
                &NewJob {
                    job_type: JobType::RunEwmacStrategy,
                    scope: JobScope {
                        market: "forex".into(),
                        instruments: vec!["*".into()],
                        team: "demo-research".into(),
                        role: "run-ewmac".into(),
                        priority: 0,
                        priority_reason: "c2".into(),
                        requester: "test".into(),
                    },
                    input_refs: vec!["c2".into()],
                    idempotency_key: "c2-det-job".into(),
                    payload: serde_json::to_value(&params).unwrap(),
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 60,
                    max_attempts: 1,
                },
                "demo-research",
                MarketClass::Forex,
                "EXNESS",
                InvocationMode::DirectUser,
                ts("2026-02-10T00:00:00Z"),
            )
            .unwrap();
        let job = match sub {
            ResearchJobSubmitOutcome::Admitted(s) => s.job,
            other => panic!("expected admitted, got {other:?}"),
        };
        let claimed = store
            .claim_job(&job.job_id, ts("2026-02-10T00:00:01Z"))
            .unwrap()
            .unwrap();
        let h1 = store.load_intraday_h1_run_cache(&lid).unwrap();
        let proof = store
            .verify_synthetic_only_db_with_h1_cache(&h1, &h1.all_observation_ids())
            .unwrap();
        store
            .begin_strategy_run(
                &NewStrategyTrial {
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    strategy_id: EWMAC_STRATEGY_ID.into(),
                    strategy_version: "v1".into(),
                    identity_json: serde_json::to_string(&params.trial_identity).unwrap(),
                },
                &NewStrategyRun {
                    run_id: format!("srun-{}-a1", claimed.job_id),
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    job_id: claimed.job_id,
                    attempt_number: 1,
                    strategy_id: EWMAC_STRATEGY_ID.into(),
                    strategy_version: "v1".into(),
                    engine_version: "aiges-worker-ewmac-v0.1.0".into(),
                    instrument: "EURUSD".into(),
                    data_origin: DataOriginClass::SyntheticFixture,
                    calendar_version: "exness_calendar_v0.3".into(),
                    calendar_sha256: demo_cal().sha256,
                    config_versions_json: "{}".into(),
                    range_start_utc: None,
                    range_end_utc: ts("2025-01-24T00:00:00Z"),
                    warm_up_status: "not_configured".into(),
                    provenance_digest_sha256: proof.digest_hex(),
                },
                Some(&proof),
                ts("2026-02-10T00:00:02Z"),
            )
            .unwrap();
    }
    let reopen = SqliteMarketStore::open(&db_det).unwrap();
    let runs = reopen
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].outcome.is_none());
    assert!(reopen
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());
}

/// Criterion 3 + SP-03 count: same config twice = 1 trial, 2 runs; swap_full + swap_zero = 2 trials;
/// SP-03 unique trial counter counts ONLY unique configurations with non-synthetic runs.
#[test]
fn c3_trials_dedup_runs_separate_swap_modes_and_sp03_count() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c3.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let cfg_full = ws_root().join("config/ewmac_demo_swap_full.toml");

    let mut store = SqliteMarketStore::open(&db).unwrap();
    run_ewmac_in_process(
        &mut store,
        &cfg_zero,
        "2025-01-24T00:00:00Z",
        "2026-02-10T00:00:00Z",
    )
    .unwrap();
    run_ewmac_in_process(
        &mut store,
        &cfg_zero,
        "2025-01-24T00:00:00Z",
        "2026-02-10T01:00:00Z",
    )
    .unwrap();

    assert_eq!(
        store
            .load_strategy_trials(Some(EWMAC_STRATEGY_ID))
            .unwrap()
            .len(),
        1,
        "same config twice must keep 1 trial row"
    );
    let runs_after_2 = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(
        runs_after_2.len(),
        2,
        "same config twice must record 2 runs"
    );
    assert_eq!(
        runs_after_2[0].trial_hash_sha256,
        runs_after_2[1].trial_hash_sha256
    );
    assert_eq!(
        store
            .count_sp03_unique_trials(Some(EWMAC_STRATEGY_ID))
            .unwrap(),
        0
    );
    assert_eq!(store.count_sp03_unique_trials(None).unwrap(), 0);

    // Swap full is a second distinct trial.
    run_ewmac_in_process(
        &mut store,
        &cfg_full,
        "2025-01-24T00:00:00Z",
        "2026-02-10T02:00:00Z",
    )
    .unwrap();
    let trials = store.load_strategy_trials(Some(EWMAC_STRATEGY_ID)).unwrap();
    assert_eq!(
        trials.len(),
        2,
        "swap_zero and swap_full must produce 2 trials"
    );
    assert_eq!(
        store
            .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        store
            .count_sp03_unique_trials(Some(EWMAC_STRATEGY_ID))
            .unwrap(),
        0
    );
    assert_eq!(store.count_sp03_unique_trials(None).unwrap(), 0);
    assert_ne!(trials[0].trial_hash_sha256, trials[1].trial_hash_sha256);
}

/// Criterion 6: Re-running yields 0 new decision rows; stepped vs single run gives identical state.
#[test]
fn c6_rerun_adds_zero_decisions_and_stepped_matches_single_run() {
    let dir = tempfile::tempdir().unwrap();
    let db_single = dir.path().join("c6_single.sqlite");
    let db_step = dir.path().join("c6_step.sqlite");
    seed_demo_db(&db_single, DataOriginClass::SyntheticFixture);
    run_derive(&db_single);
    std::fs::copy(&db_single, &db_step).unwrap();
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");

    let mut store_s = SqliteMarketStore::open(&db_single).unwrap();
    run_ewmac_in_process(
        &mut store_s,
        &cfg_zero,
        "2025-01-24T00:00:00Z",
        "2026-02-10T00:00:00Z",
    )
    .unwrap();
    let decs_before = store_s
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let accts_before = store_s
        .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
        .unwrap();

    // Rerun same config -> 0 new decisions, 0 new account decisions, 0 new exit events.
    run_ewmac_in_process(
        &mut store_s,
        &cfg_zero,
        "2025-01-24T00:00:00Z",
        "2026-02-10T01:00:00Z",
    )
    .unwrap();
    let runs_s = store_s
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs_s.len(), 2);
    assert_eq!(runs_s[1].outcome.as_ref().unwrap().new_decisions_count, 0);
    assert_eq!(
        runs_s[1]
            .outcome
            .as_ref()
            .unwrap()
            .new_account_decisions_count,
        0
    );
    let empty_digest = compute_ewmac_decisions_digest(&[], &[]).unwrap();
    assert_eq!(
        runs_s[1]
            .outcome
            .as_ref()
            .unwrap()
            .decisions_digest_sha256
            .as_deref(),
        Some(empty_digest.as_str()),
        "rerun must produce 0 new decisions without recomputing prior days"
    );
    assert_eq!(
        store_s
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .len(),
        decs_before.len()
    );
    assert_eq!(
        store_s
            .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
            .unwrap()
            .len(),
        accts_before.len()
    );

    // Direct storage-layer idempotency (Bab 5 #5): committing identical decisions & accounts for
    // already-stored keys inserts 0 new rows and succeeds cleanly.
    {
        let (_, lid) = exness_listing_id("EURUSD").unwrap();
        let params = build_ewmac_job_params(
            &cfg_zero,
            "EURUSD",
            "2025-01-24T00:00:00Z",
            None,
            None,
            None,
        )
        .unwrap();
        let sub = store_s
            .submit_research_job(
                &NewJob {
                    job_type: JobType::RunEwmacStrategy,
                    scope: JobScope {
                        market: "forex".into(),
                        instruments: vec!["*".into()],
                        team: "demo-research".into(),
                        role: "run-ewmac".into(),
                        priority: 0,
                        priority_reason: "c6-idemp".into(),
                        requester: "test".into(),
                    },
                    input_refs: vec!["c6-idemp".into()],
                    idempotency_key: "c6-identical-recommit".into(),
                    payload: serde_json::to_value(&params).unwrap(),
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 60,
                    max_attempts: 1,
                },
                "demo-research",
                MarketClass::Forex,
                "EXNESS",
                InvocationMode::DirectUser,
                ts("2026-02-10T02:00:00Z"),
            )
            .unwrap();
        let job = match sub {
            ResearchJobSubmitOutcome::Admitted(s) => s.job,
            other => panic!("expected admitted, got {other:?}"),
        };
        let claimed = store_s
            .claim_job(&job.job_id, ts("2026-02-10T02:00:01Z"))
            .unwrap()
            .unwrap();
        let h1 = store_s.load_intraday_h1_run_cache(&lid).unwrap();
        let proof = store_s
            .verify_synthetic_only_db_with_h1_cache(&h1, &h1.all_observation_ids())
            .unwrap();
        let run_id = format!("srun-{}-a1", claimed.job_id);
        let id_val = serde_json::to_value(&params.trial_identity).unwrap();
        let id_json = aiges_domain::canonical_json_string(&id_val).unwrap();
        store_s
            .begin_strategy_run(
                &NewStrategyTrial {
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    strategy_id: EWMAC_STRATEGY_ID.into(),
                    strategy_version: "v1".into(),
                    identity_json: id_json,
                },
                &NewStrategyRun {
                    run_id: run_id.clone(),
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    job_id: claimed.job_id.clone(),
                    attempt_number: 1,
                    strategy_id: EWMAC_STRATEGY_ID.into(),
                    strategy_version: "v1".into(),
                    engine_version: "aiges-worker-ewmac-v0.1.0".into(),
                    instrument: "EURUSD".into(),
                    data_origin: DataOriginClass::SyntheticFixture,
                    calendar_version: runs_s[0].calendar_version.clone(),
                    calendar_sha256: runs_s[0].calendar_sha256.clone(),
                    config_versions_json: "{}".into(),
                    range_start_utc: None,
                    range_end_utc: ts("2025-01-24T00:00:00Z"),
                    warm_up_status: "not_configured".into(),
                    provenance_digest_sha256: proof.digest_hex(),
                },
                Some(&proof),
                ts("2026-02-10T02:00:02Z"),
            )
            .unwrap();
        let full_digest = compute_ewmac_decisions_digest(&decs_before, &accts_before).unwrap();
        let rep = ReportContract {
            report_id: "rep-c6-idemp".into(),
            job_id: claimed.job_id.clone(),
            producer: "test".into(),
            schema_version: REPORT_SCHEMA_VERSION.into(),
            scope: claimed.scope.clone(),
            generated_at: ts("2026-02-10T02:00:03Z"),
            decision_time: ts("2025-01-24T00:00:00Z"),
            findings: vec!["storage_profile=strategy_tables_v1".into()],
            supporting_evidence: vec![],
            opposing_evidence: vec![],
            limitations: vec![],
            source_refs: vec!["c6".into()],
            reason: "c6 idemp".into(),
            payload_hash_sha256: String::new(),
            supersedes: None,
        }
        .with_computed_payload_hash()
        .unwrap();
        let fin = store_s
            .commit_strategy_run_and_succeed_job(
                &claimed.job_id,
                1,
                &StrategyRunCommit {
                    run_id: run_id.clone(),
                    strategy_id: EWMAC_STRATEGY_ID.into(),
                    instrument: "EURUSD".into(),
                    calendar_sha256: runs_s[0].calendar_sha256.clone(),
                    trial_hash_sha256: params.trial_hash_sha256,
                    data_origin: DataOriginClass::SyntheticFixture,
                    provenance_digest_sha256: proof.digest_hex(),
                    decisions: decs_before.clone(),
                    account_decisions: accts_before.clone(),
                    counts: Default::default(),
                    decisions_digest_sha256: full_digest,
                    summary_reason: "identical recommit".into(),
                    proof,
                },
                Some(&proof),
                Some("rep-c6-idemp".into()),
                &rep,
                ts("2026-02-10T02:00:03Z"),
            )
            .unwrap();
        assert_eq!(fin, FinishOutcome::Recorded);
        let idemp_run = store_s.load_strategy_run(&run_id).unwrap().unwrap();
        assert_eq!(idemp_run.outcome.as_ref().unwrap().new_decisions_count, 0);
        assert_eq!(
            idemp_run
                .outcome
                .as_ref()
                .unwrap()
                .new_account_decisions_count,
            0
        );
        assert_eq!(
            store_s
                .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
                .unwrap()
                .len(),
            decs_before.len()
        );
    }

    // Stepped across 3 dates (with backward wall clock) matches single run identically.
    let mut store_step = SqliteMarketStore::open(&db_step).unwrap();
    for (end, clk) in [
        ("2025-01-06T00:00:00Z", "2026-02-12T00:00:00Z"),
        ("2025-01-10T00:00:00Z", "2026-02-11T00:00:00Z"),
        ("2025-01-24T00:00:00Z", "2026-02-13T00:00:00Z"),
    ] {
        run_ewmac_in_process(&mut store_step, &cfg_zero, end, clk).unwrap();
    }
    let step_decs = store_step
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let step_accts = store_step
        .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
        .unwrap();
    assert_eq!(step_decs, decs_before);
    assert_eq!(step_accts, accts_before);
    assert_eq!(
        compute_ewmac_decisions_digest(&step_decs, &step_accts).unwrap(),
        EXPECTED_DEMO_DIGEST_ZERO
    );
}

/// Criterion 7 & P0B-06-A8: Conflicting content for the same key (`signal_id` or
/// `(signal_id, account_id, trial_hash_sha256)`) is rejected with a clear error, transitions the
/// job to `FAILED_PERMANENT` (NEVER left `RUNNING`), records `'failed'` in `strategy_run_outcomes`,
/// and commits 0 partial rows from the conflicting batch.
#[test]
fn c7_conflicting_content_rejected_job_failed_permanent_no_partial_rows() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c7.sqlite");
    let lid = seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");

    let mut store = SqliteMarketStore::open(&db).unwrap();
    run_ewmac_in_process(
        &mut store,
        &cfg_zero,
        "2025-01-24T00:00:00Z",
        "2026-02-10T00:00:00Z",
    )
    .unwrap();
    let runs = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let orig_decs = store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let orig_accts = store
        .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
        .unwrap();
    let orig_dec_count = orig_decs.len();
    let orig_acct_count = orig_accts.len();

    // Helper: create a RUNNING EWMAC job + pre-committed strategy_runs row.
    let start_running_job = |store: &mut SqliteMarketStore, key: &str| {
        let params = build_ewmac_job_params(
            &cfg_zero,
            "EURUSD",
            "2025-01-24T00:00:00Z",
            None,
            None,
            None,
        )
        .unwrap();
        let sub = store
            .submit_research_job(
                &NewJob {
                    job_type: JobType::RunEwmacStrategy,
                    scope: JobScope {
                        market: "forex".into(),
                        instruments: vec!["*".into()],
                        team: "demo-research".into(),
                        role: "run-ewmac".into(),
                        priority: 0,
                        priority_reason: "c7".into(),
                        requester: "test".into(),
                    },
                    input_refs: vec!["c7".into()],
                    idempotency_key: key.into(),
                    payload: serde_json::to_value(&params).unwrap(),
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 60,
                    max_attempts: 1,
                },
                "demo-research",
                MarketClass::Forex,
                "EXNESS",
                InvocationMode::DirectUser,
                ts("2026-02-11T00:00:00Z"),
            )
            .unwrap();
        let job = match sub {
            ResearchJobSubmitOutcome::Admitted(s) => s.job,
            other => panic!("expected admitted, got {other:?}"),
        };
        let claimed = store
            .claim_job(&job.job_id, ts("2026-02-11T00:00:01Z"))
            .unwrap()
            .unwrap();
        let h1 = store.load_intraday_h1_run_cache(&lid).unwrap();
        let proof = store
            .verify_synthetic_only_db_with_h1_cache(&h1, &h1.all_observation_ids())
            .unwrap();
        let run_id = format!("srun-{}-a1", claimed.job_id);
        let id_val = serde_json::to_value(&params.trial_identity).unwrap();
        let id_json = aiges_domain::canonical_json_string(&id_val).unwrap();
        store
            .begin_strategy_run(
                &NewStrategyTrial {
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    strategy_id: EWMAC_STRATEGY_ID.into(),
                    strategy_version: "v1".into(),
                    identity_json: id_json,
                },
                &NewStrategyRun {
                    run_id: run_id.clone(),
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    job_id: claimed.job_id.clone(),
                    attempt_number: 1,
                    strategy_id: EWMAC_STRATEGY_ID.into(),
                    strategy_version: "v1".into(),
                    engine_version: "aiges-worker-ewmac-v0.1.0".into(),
                    instrument: "EURUSD".into(),
                    data_origin: DataOriginClass::SyntheticFixture,
                    calendar_version: runs[0].calendar_version.clone(),
                    calendar_sha256: runs[0].calendar_sha256.clone(),
                    config_versions_json: "{}".into(),
                    range_start_utc: None,
                    range_end_utc: ts("2025-01-24T00:00:00Z"),
                    warm_up_status: "not_configured".into(),
                    provenance_digest_sha256: proof.digest_hex(),
                },
                Some(&proof),
                ts("2026-02-11T00:00:02Z"),
            )
            .unwrap();
        (claimed, run_id, params.trial_hash_sha256, proof)
    };

    // Case 1: Batch contains 1 brand-new valid decision followed by 1 conflicting decision for an
    // existing `signal_id`. Must reject, roll back the brand-new decision (0 partial rows!), and
    // transition the job to FAILED_PERMANENT via `finish_job_result` (closes P0B-06-A8).
    let (job1, run_id1, trial_hash, proof1) = start_running_job(&mut store, "c7-conflict-dec");
    let mut brand_new_dec = orig_decs[0].clone();
    brand_new_dec.signal_id = "sig-partial-must-rollback".into();
    let mut conflicting_dec = orig_decs[0].clone();
    conflicting_dec.eligible_bar_count += 1;

    let batch_decs = vec![brand_new_dec, conflicting_dec];
    let digest1 = compute_ewmac_decisions_digest(&batch_decs, &[]).unwrap();
    store.stage_strategy_commit(
        job1.job_id.clone(),
        1,
        StrategyRunCommit {
            run_id: run_id1.clone(),
            strategy_id: EWMAC_STRATEGY_ID.into(),
            instrument: "EURUSD".into(),
            calendar_sha256: runs[0].calendar_sha256.clone(),
            trial_hash_sha256: trial_hash.clone(),
            data_origin: DataOriginClass::SyntheticFixture,
            provenance_digest_sha256: proof1.digest_hex(),
            decisions: batch_decs,
            account_decisions: vec![],
            counts: Default::default(),
            decisions_digest_sha256: digest1,
            summary_reason: "conflict test".into(),
            proof: proof1,
        },
    );
    let rep1 = ReportContract {
        report_id: "rep-c7-1".into(),
        job_id: job1.job_id.clone(),
        producer: "test".into(),
        schema_version: REPORT_SCHEMA_VERSION.into(),
        scope: job1.scope.clone(),
        generated_at: ts("2026-02-11T00:00:03Z"),
        decision_time: ts("2025-01-24T00:00:00Z"),
        findings: vec!["storage_profile=strategy_tables_v1".into()],
        supporting_evidence: vec![],
        opposing_evidence: vec![],
        limitations: vec![],
        source_refs: vec!["c7".into()],
        reason: "c7".into(),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()
    .unwrap();
    let finish1 = finish_job_result(
        &mut store,
        &job1,
        Ok(JobRunOutput {
            output_json: "{}".into(),
            report: rep1,
            result_ref: "rep-c7-1".into(),
        }),
        &TestClock(ts("2026-02-11T00:00:03Z")),
    )
    .unwrap();
    assert_eq!(finish1, FinishOutcome::Recorded);

    let stored_job1 = store.get_job(&job1.job_id).unwrap().unwrap();
    assert_eq!(
        stored_job1.status,
        JobStatus::Failed,
        "conflicting commit must NEVER leave job RUNNING (P0B-06-A8)"
    );
    assert_eq!(stored_job1.error_class, Some(ErrorClass::Permanent));
    assert!(stored_job1
        .error_message
        .as_deref()
        .unwrap()
        .contains("conflicting strategy decision"));
    let attempts1 = store.load_job_attempts(&job1.job_id).unwrap();
    assert_eq!(attempts1[0].outcome, Some(AttemptOutcome::FailedPermanent));

    let run1_after = store.load_strategy_run(&run_id1).unwrap().unwrap();
    let outcome1 = run1_after.outcome.as_ref().unwrap();
    assert_eq!(outcome1.status, "failed");
    assert!(outcome1.reason.contains("conflicting strategy decision"));
    assert_eq!(outcome1.new_decisions_count, 0);
    assert_eq!(
        store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .len(),
        orig_dec_count,
        "brand-new decision in conflicting batch must be rolled back (0 partial rows)"
    );

    // Case 2: Conflicting account decision for existing (signal_id, account_id, trial_hash_sha256)
    // paired with a new account decision -> rolled back, FAILED_PERMANENT, 0 partial rows.
    let (job2, run_id2, trial_hash2, proof2) = start_running_job(&mut store, "c7-conflict-acct");
    let mut new_acct = orig_accts[0].clone();
    new_acct.account_id = "acct-partial-must-rollback".into();
    let mut bad_acct = orig_accts[0].clone();
    bad_acct.reasons.push("tampered_reason".into());

    let batch_accts = vec![new_acct, bad_acct];
    let digest2 = compute_ewmac_decisions_digest(&[], &batch_accts).unwrap();
    store.stage_strategy_commit(
        job2.job_id.clone(),
        1,
        StrategyRunCommit {
            run_id: run_id2.clone(),
            strategy_id: EWMAC_STRATEGY_ID.into(),
            instrument: "EURUSD".into(),
            calendar_sha256: runs[0].calendar_sha256.clone(),
            trial_hash_sha256: trial_hash2,
            data_origin: DataOriginClass::SyntheticFixture,
            provenance_digest_sha256: proof2.digest_hex(),
            decisions: vec![],
            account_decisions: batch_accts,
            counts: Default::default(),
            decisions_digest_sha256: digest2,
            summary_reason: "acct conflict".into(),
            proof: proof2,
        },
    );
    let rep2 = ReportContract {
        report_id: "rep-c7-2".into(),
        job_id: job2.job_id.clone(),
        producer: "test".into(),
        schema_version: REPORT_SCHEMA_VERSION.into(),
        scope: job2.scope.clone(),
        generated_at: ts("2026-02-11T00:00:04Z"),
        decision_time: ts("2025-01-24T00:00:00Z"),
        findings: vec!["storage_profile=strategy_tables_v1".into()],
        supporting_evidence: vec![],
        opposing_evidence: vec![],
        limitations: vec![],
        source_refs: vec!["c7".into()],
        reason: "c7".into(),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()
    .unwrap();
    let finish2 = finish_job_result(
        &mut store,
        &job2,
        Ok(JobRunOutput {
            output_json: "{}".into(),
            report: rep2,
            result_ref: "rep-c7-2".into(),
        }),
        &TestClock(ts("2026-02-11T00:00:04Z")),
    )
    .unwrap();
    assert_eq!(finish2, FinishOutcome::Recorded);

    let stored_job2 = store.get_job(&job2.job_id).unwrap().unwrap();
    assert_eq!(stored_job2.status, JobStatus::Failed);
    assert_eq!(stored_job2.error_class, Some(ErrorClass::Permanent));
    assert!(stored_job2
        .error_message
        .as_deref()
        .unwrap()
        .contains("conflicting strategy account decision"));
    assert_eq!(
        store
            .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
            .unwrap()
            .len(),
        orig_acct_count,
        "new account decision in conflicting batch must roll back"
    );
}

/// Criterion 8 & AUD-P0-RESEARCH-26: Strategy exit events are recorded in `strategy_exit_events`
/// and `strategy_exit_event_journal` via the domain validator `validate_exit_event`; duplicates do
/// not add rows; invalid deliveries are rejected & journaled; D-2 exit event failures are recorded.
#[test]
fn c8_strategy_exit_events_validator_dedup_journal_and_failures() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c8.sqlite");
    let lid = seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");

    let mut store = SqliteMarketStore::open(&db).unwrap();
    run_ewmac_in_process(
        &mut store,
        &cfg_zero,
        "2025-01-24T00:00:00Z",
        "2026-02-10T00:00:00Z",
    )
    .unwrap();

    let decs = store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let emitted: Vec<&ExitEvent> = decs.iter().filter_map(|d| d.exit_event.as_ref()).collect();
    assert_eq!(emitted.len(), 3, "demo produces 3 reversal exit events");

    for ev in &emitted {
        let stored = store.load_strategy_exit_events(&ev.signal_id).unwrap();
        assert_eq!(stored, vec![(*ev).clone()]);
        let journal = store
            .load_strategy_exit_event_journal(&ev.signal_id)
            .unwrap();
        assert_eq!(journal.len(), 1);
        assert_eq!(journal[0].disposition, ExitEventDisposition::Applied);
        // Legacy exit_events must stay untouched (0 rows).
        assert!(store.load_exit_events(&ev.signal_id).unwrap().is_empty());
    }

    // Re-delivering exact same event -> IgnoredDuplicate, 0 new rows in strategy_exit_events,
    // +1 journal entry.
    let first = emitted[0];
    let dup = store
        .record_strategy_exit_event(None, first, first.issued_at)
        .unwrap();
    assert_eq!(dup.disposition, ExitEventDisposition::IgnoredDuplicate);
    assert_eq!(
        store
            .load_strategy_exit_events(&first.signal_id)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        store
            .load_strategy_exit_event_journal(&first.signal_id)
            .unwrap()
            .len(),
        2
    );

    // Validator rejections: SequenceConflict, OutOfSequence, Expired, NotYetValid, UnknownSignal, NoPosition, EventIdConflict.
    let mut seq_conflict = first.clone();
    seq_conflict.event_id = "evt-conflict-same-seq".into();
    assert_eq!(
        store
            .record_strategy_exit_event(None, &seq_conflict, first.issued_at)
            .unwrap()
            .disposition,
        ExitEventDisposition::Rejected(ExitEventRejection::SequenceConflict)
    );
    let out_of_seq = ExitEvent::new(
        "evt-oos",
        &first.signal_id,
        5,
        first.issued_at,
        first.valid_until,
        "oos",
    );
    assert_eq!(
        store
            .record_strategy_exit_event(None, &out_of_seq, first.issued_at)
            .unwrap()
            .disposition,
        ExitEventDisposition::Rejected(ExitEventRejection::OutOfSequence {
            expected: 2,
            actual: 5
        })
    );
    let expired = ExitEvent::new(
        "evt-exp",
        &first.signal_id,
        2,
        first.issued_at,
        first.valid_until,
        "exp",
    );
    assert_eq!(
        store
            .record_strategy_exit_event(None, &expired, first.valid_until + Duration::seconds(1))
            .unwrap()
            .disposition,
        ExitEventDisposition::Rejected(ExitEventRejection::Expired)
    );
    assert_eq!(
        store
            .record_strategy_exit_event(None, &expired, first.issued_at - Duration::seconds(1))
            .unwrap()
            .disposition,
        ExitEventDisposition::Rejected(ExitEventRejection::NotYetValid)
    );
    let unknown = ExitEvent::new(
        "evt-unk",
        "sig-does-not-exist",
        1,
        first.issued_at,
        first.valid_until,
        "unk",
    );
    assert_eq!(
        store
            .record_strategy_exit_event(None, &unknown, first.issued_at)
            .unwrap()
            .disposition,
        ExitEventDisposition::Rejected(ExitEventRejection::UnknownSignal)
    );
    let abstain_sig = decs
        .iter()
        .find(|d| d.decision != EwmacDecisionKind::SignalCandidate)
        .unwrap();
    let no_pos = ExitEvent::new(
        "evt-nopos",
        &abstain_sig.signal_id,
        1,
        first.issued_at,
        first.valid_until,
        "nopos",
    );
    assert_eq!(
        store
            .record_strategy_exit_event(None, &no_pos, first.issued_at)
            .unwrap()
            .disposition,
        ExitEventDisposition::Rejected(ExitEventRejection::NoPosition)
    );
    let eid_conflict = ExitEvent::new(
        &first.event_id,
        &first.signal_id,
        2,
        first.issued_at,
        first.valid_until,
        "dup-id",
    );
    assert_eq!(
        store
            .record_strategy_exit_event(None, &eid_conflict, first.issued_at)
            .unwrap()
            .disposition,
        ExitEventDisposition::Rejected(ExitEventRejection::EventIdConflict)
    );

    // D-2 ExitEventFailureRecord persisted via Option B commit path.
    let cands: Vec<_> = decs
        .iter()
        .filter(|d| d.decision == EwmacDecisionKind::SignalCandidate)
        .collect();
    let prior_sig = cands[0];
    let mut synthetic_new_sig = cands[1].clone();
    synthetic_new_sig.signal_id = "sig-d2-fail-test".into();
    synthetic_new_sig.exit_event = None;
    synthetic_new_sig.prior_signal_exit_status = PriorExitEventStatus::FailedTimeoutWithin24h;
    synthetic_new_sig.exit_event_failure = Some(ExitEventFailureRecord {
        reason: PriorExitEventStatus::FailedTimeoutWithin24h,
        prior_signal_id: prior_sig.signal_id.clone(),
        new_signal_id: "sig-d2-fail-test".into(),
        prior_timeout_utc: ts("2025-01-06T12:00:00Z"),
        remaining_seconds_at_issue: 43200,
        issued_at: ts("2025-01-06T00:00:00Z"),
    });

    let params = build_ewmac_job_params(
        &cfg_zero,
        "EURUSD",
        "2025-01-24T00:00:00Z",
        None,
        None,
        None,
    )
    .unwrap();
    let sub = store
        .submit_research_job(
            &NewJob {
                job_type: JobType::RunEwmacStrategy,
                scope: JobScope {
                    market: "forex".into(),
                    instruments: vec!["*".into()],
                    team: "demo-research".into(),
                    role: "run-ewmac".into(),
                    priority: 0,
                    priority_reason: "c8-fail".into(),
                    requester: "test".into(),
                },
                input_refs: vec!["c8".into()],
                idempotency_key: "c8-fail-job".into(),
                payload: serde_json::to_value(&params).unwrap(),
                scheduled_at: None,
                deadline: None,
                timeout_seconds: 60,
                max_attempts: 1,
            },
            "demo-research",
            MarketClass::Forex,
            "EXNESS",
            InvocationMode::DirectUser,
            ts("2026-02-12T00:00:00Z"),
        )
        .unwrap();
    let job = match sub {
        ResearchJobSubmitOutcome::Admitted(s) => s.job,
        other => panic!("expected admitted, got {other:?}"),
    };
    let claimed = store
        .claim_job(&job.job_id, ts("2026-02-12T00:00:01Z"))
        .unwrap()
        .unwrap();
    let h1 = store.load_intraday_h1_run_cache(&lid).unwrap();
    let proof = store
        .verify_synthetic_only_db_with_h1_cache(&h1, &h1.all_observation_ids())
        .unwrap();
    let run_id = format!("srun-{}-a1", claimed.job_id);
    let id_val = serde_json::to_value(&params.trial_identity).unwrap();
    let id_json = aiges_domain::canonical_json_string(&id_val).unwrap();
    store
        .begin_strategy_run(
            &NewStrategyTrial {
                trial_hash_sha256: params.trial_hash_sha256.clone(),
                strategy_id: EWMAC_STRATEGY_ID.into(),
                strategy_version: "v1".into(),
                identity_json: id_json,
            },
            &NewStrategyRun {
                run_id: run_id.clone(),
                trial_hash_sha256: params.trial_hash_sha256.clone(),
                job_id: claimed.job_id.clone(),
                attempt_number: 1,
                strategy_id: EWMAC_STRATEGY_ID.into(),
                strategy_version: "v1".into(),
                engine_version: "aiges-worker-ewmac-v0.1.0".into(),
                instrument: "EURUSD".into(),
                data_origin: DataOriginClass::SyntheticFixture,
                calendar_version: "exness_calendar_v0.3".into(),
                calendar_sha256: demo_cal().sha256,
                config_versions_json: "{}".into(),
                range_start_utc: None,
                range_end_utc: ts("2025-01-24T00:00:00Z"),
                warm_up_status: "not_configured".into(),
                provenance_digest_sha256: proof.digest_hex(),
            },
            Some(&proof),
            ts("2026-02-12T00:00:02Z"),
        )
        .unwrap();
    let fail_decs = vec![synthetic_new_sig];
    let fail_digest = compute_ewmac_decisions_digest(&fail_decs, &[]).unwrap();
    let rep = ReportContract {
        report_id: "rep-c8-fail".into(),
        job_id: claimed.job_id.clone(),
        producer: "test".into(),
        schema_version: REPORT_SCHEMA_VERSION.into(),
        scope: claimed.scope.clone(),
        generated_at: ts("2026-02-12T00:00:03Z"),
        decision_time: ts("2025-01-24T00:00:00Z"),
        findings: vec!["storage_profile=strategy_tables_v1".into()],
        supporting_evidence: vec![],
        opposing_evidence: vec![],
        limitations: vec![],
        source_refs: vec!["c8".into()],
        reason: "c8".into(),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()
    .unwrap();
    store
        .commit_strategy_run_and_succeed_job(
            &claimed.job_id,
            1,
            &StrategyRunCommit {
                run_id,
                strategy_id: EWMAC_STRATEGY_ID.into(),
                instrument: "EURUSD".into(),
                calendar_sha256: demo_cal().sha256,
                trial_hash_sha256: params.trial_hash_sha256,
                data_origin: DataOriginClass::SyntheticFixture,
                provenance_digest_sha256: proof.digest_hex(),
                decisions: fail_decs,
                account_decisions: vec![],
                counts: Default::default(),
                decisions_digest_sha256: fail_digest,
                summary_reason: "c8 failure record".into(),
                proof,
            },
            Some(&proof),
            Some("rep-c8-fail".into()),
            &rep,
            ts("2026-02-12T00:00:03Z"),
        )
        .unwrap();
    let failures = store
        .load_strategy_exit_event_failures(&prior_sig.signal_id)
        .unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(
        failures[0].reason,
        PriorExitEventStatus::FailedTimeoutWithin24h
    );
    assert_eq!(failures[0].new_signal_id, "sig-d2-fail-test");
}

/// Criterion 9 & P0B-06-A10 (storage part): non-synthetic H1 (full or partial) rejected with 0
/// saved decisions; generic `finish_attempt` refuses EWMAC Succeeded and legacy Option A payload;
/// commit refuses mismatched SyntheticOriginProof or DB mutated to non-synthetic between start & commit.
#[test]
fn c9_non_synthetic_h1_rejected_and_a10_finish_attempt_and_proof_matching() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");

    // 1. Full non-synthetic DB rejected with 0 decisions and 0 runs.
    let db_real = dir.path().join("c9_real.sqlite");
    seed_demo_db(&db_real, DataOriginClass::ReconstructedHistorical);
    run_derive(&db_real);
    let out_real = run_ewmac_cli(&db_real, &cfg_zero, "2025-01-24T00:00:00Z");
    assert!(!out_real.status.success());
    assert!(String::from_utf8_lossy(&out_real.stderr).contains(REASON_NON_SYNTHETIC_INPUT));
    let store_real = SqliteMarketStore::open(&db_real).unwrap();
    assert!(store_real
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());
    assert!(store_real
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .is_empty());

    // 2. A10: generic `finish_attempt` refuses `RunEwmacStrategy` attempting `Succeeded`.
    let db_a10 = dir.path().join("c9_a10.sqlite");
    let lid = seed_demo_db(&db_a10, DataOriginClass::SyntheticFixture);
    run_derive(&db_a10);
    let mut store = SqliteMarketStore::open(&db_a10).unwrap();
    let params = build_ewmac_job_params(
        &cfg_zero,
        "EURUSD",
        "2025-01-24T00:00:00Z",
        None,
        None,
        None,
    )
    .unwrap();
    let sub = store
        .submit_research_job(
            &NewJob {
                job_type: JobType::RunEwmacStrategy,
                scope: JobScope {
                    market: "forex".into(),
                    instruments: vec!["*".into()],
                    team: "demo-research".into(),
                    role: "run-ewmac".into(),
                    priority: 0,
                    priority_reason: "a10".into(),
                    requester: "test".into(),
                },
                input_refs: vec!["a10".into()],
                idempotency_key: "a10-generic-finish".into(),
                payload: serde_json::to_value(&params).unwrap(),
                scheduled_at: None,
                deadline: None,
                timeout_seconds: 60,
                max_attempts: 1,
            },
            "demo-research",
            MarketClass::Forex,
            "EXNESS",
            InvocationMode::DirectUser,
            ts("2026-02-10T00:00:00Z"),
        )
        .unwrap();
    let job = match sub {
        ResearchJobSubmitOutcome::Admitted(s) => s.job,
        other => panic!("expected admitted, got {other:?}"),
    };
    let claimed = store
        .claim_job(&job.job_id, ts("2026-02-10T00:00:01Z"))
        .unwrap()
        .unwrap();
    let generic_rep = ReportContract {
        report_id: "rep-a10-generic".into(),
        job_id: claimed.job_id.clone(),
        producer: "test".into(),
        schema_version: REPORT_SCHEMA_VERSION.into(),
        scope: claimed.scope.clone(),
        generated_at: ts("2026-02-10T00:00:02Z"),
        decision_time: ts("2025-01-24T00:00:00Z"),
        findings: vec!["storage_profile=strategy_tables_v1".into()],
        supporting_evidence: vec![],
        opposing_evidence: vec![],
        limitations: vec![],
        source_refs: vec!["a10".into()],
        reason: "bypass attempt".into(),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()
    .unwrap();
    let err_generic = store
        .finish_attempt(
            &claimed.job_id,
            1,
            AttemptOutcome::Succeeded,
            None,
            None,
            Some("rep-a10-generic".into()),
            Some(&generic_rep),
            ts("2026-02-10T00:00:02Z"),
        )
        .unwrap_err();
    assert!(
        err_generic.to_string().contains(REASON_NON_SYNTHETIC_INPUT),
        "generic finish_attempt must refuse RunEwmacStrategy Succeeded, got: {err_generic}"
    );

    // 3. A10: commit rejects a mismatched SyntheticOriginProof (different provenance digest).
    let h1 = store.load_intraday_h1_run_cache(&lid).unwrap();
    let proof_real = store
        .verify_synthetic_only_db_with_h1_cache(&h1, &h1.all_observation_ids())
        .unwrap();
    let proof_other = aiges_domain::SyntheticOriginProof::from_verified_db_audit(
        &aiges_domain::SyntheticProvenanceAuditInput {
            raw_artifacts: vec![(
                "other-run".into(),
                "other-art".into(),
                Some(DataOriginClass::SyntheticFixture),
            )],
            raw_payload_pages: vec![],
            read_h1_bars: vec![(
                999,
                "other-run".into(),
                "other-art".into(),
                Some(DataOriginClass::SyntheticFixture),
            )],
        },
    )
    .unwrap();
    let run_id = format!("srun-{}-a1", claimed.job_id);
    let id_val = serde_json::to_value(&params.trial_identity).unwrap();
    let id_json = aiges_domain::canonical_json_string(&id_val).unwrap();
    store
        .begin_strategy_run(
            &NewStrategyTrial {
                trial_hash_sha256: params.trial_hash_sha256.clone(),
                strategy_id: EWMAC_STRATEGY_ID.into(),
                strategy_version: "v1".into(),
                identity_json: id_json,
            },
            &NewStrategyRun {
                run_id: run_id.clone(),
                trial_hash_sha256: params.trial_hash_sha256.clone(),
                job_id: claimed.job_id.clone(),
                attempt_number: 1,
                strategy_id: EWMAC_STRATEGY_ID.into(),
                strategy_version: "v1".into(),
                engine_version: "aiges-worker-ewmac-v0.1.0".into(),
                instrument: "EURUSD".into(),
                data_origin: DataOriginClass::SyntheticFixture,
                calendar_version: "exness_calendar_v0.3".into(),
                calendar_sha256: demo_cal().sha256,
                config_versions_json: "{}".into(),
                range_start_utc: None,
                range_end_utc: ts("2025-01-24T00:00:00Z"),
                warm_up_status: "not_configured".into(),
                provenance_digest_sha256: proof_real.digest_hex(),
            },
            Some(&proof_real),
            ts("2026-02-10T00:00:02Z"),
        )
        .unwrap();
    let empty_digest = compute_ewmac_decisions_digest(&[], &[]).unwrap();
    let err_mismatch = store
        .commit_strategy_run_and_succeed_job(
            &claimed.job_id,
            1,
            &StrategyRunCommit {
                run_id,
                strategy_id: EWMAC_STRATEGY_ID.into(),
                instrument: "EURUSD".into(),
                calendar_sha256: demo_cal().sha256,
                trial_hash_sha256: params.trial_hash_sha256,
                data_origin: DataOriginClass::SyntheticFixture,
                provenance_digest_sha256: proof_other.digest_hex(),
                decisions: vec![],
                account_decisions: vec![],
                counts: Default::default(),
                decisions_digest_sha256: empty_digest,
                summary_reason: "mismatch".into(),
                proof: proof_other,
            },
            Some(&proof_other),
            Some("rep-a10-generic".into()),
            &generic_rep,
            ts("2026-02-10T00:00:03Z"),
        )
        .unwrap_err();
    assert!(
        err_mismatch
            .to_string()
            .contains(REASON_NON_SYNTHETIC_INPUT),
        "mismatched proof must be rejected with non_synthetic_input, got: {err_mismatch}"
    );
}

/// Criterion 10: Synthetic demo gives the EXACT canonical digests for swap_zero and swap_full
/// via Option B strategy tables, with legacy tables untouched.
#[test]
fn c10_demo_exact_digests_via_option_b_tables() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c10_demo.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let cfg_full = ws_root().join("config/ewmac_demo_swap_full.toml");

    assert!(run_ewmac_cli(&db, &cfg_zero, "2025-01-24T00:00:00Z")
        .status
        .success());
    assert!(run_ewmac_cli(&db, &cfg_full, "2025-01-24T00:00:00Z")
        .status
        .success());

    let store = SqliteMarketStore::open(&db).unwrap();
    let runs = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs.len(), 2);

    let decs_z = store
        .load_strategy_decisions_for_run(&runs[0].run_id)
        .unwrap();
    let accts_z = store
        .load_strategy_account_decisions_for_run(&runs[0].run_id)
        .unwrap();
    let decs_f = store
        .load_strategy_decisions_for_run(&runs[1].run_id)
        .unwrap();
    let accts_f = store
        .load_strategy_account_decisions_for_run(&runs[1].run_id)
        .unwrap();

    assert_eq!(
        runs[0]
            .outcome
            .as_ref()
            .unwrap()
            .decisions_digest_sha256
            .as_deref(),
        Some(EXPECTED_DEMO_DIGEST_ZERO)
    );
    assert_eq!(
        compute_ewmac_decisions_digest(&decs_z, &accts_z).unwrap(),
        EXPECTED_DEMO_DIGEST_ZERO
    );
    assert_eq!(
        runs[1]
            .outcome
            .as_ref()
            .unwrap()
            .decisions_digest_sha256
            .as_deref(),
        Some(EXPECTED_DEMO_DIGEST_FULL)
    );
    assert_eq!(
        compute_ewmac_decisions_digest(&decs_f, &accts_f).unwrap(),
        EXPECTED_DEMO_DIGEST_FULL
    );
    assert!(decs_f.is_empty());
    assert_eq!(accts_z.len(), 8);
    assert_eq!(accts_f.len(), 8);
    assert_eq!(
        store
            .count_sp03_unique_trials(Some(EWMAC_STRATEGY_ID))
            .unwrap(),
        0
    );
    for (tbl, cnt) in store.ewmac_legacy_table_counts().unwrap() {
        assert_eq!(cnt, 0, "legacy table {tbl} must have 0 rows");
    }
}

fn assert_card_evidence_matches_decision(
    acct: &EwmacAccountDecisionRecord,
    dec: &EwmacDecisionRecord,
) {
    let card_raw = acct
        .signal_card_json
        .as_deref()
        .expect("account decision must carry signal_card_json");
    let card: serde_json::Value = serde_json::from_str(card_raw).unwrap();
    let proposal_raw = acct
        .proposal_json
        .as_deref()
        .expect("account decision must carry proposal_json");
    let proposal: serde_json::Value = serde_json::from_str(proposal_raw).unwrap();
    for (label, rationale) in [
        ("signal_card_json", &card["rationale"]),
        ("proposal_json.card", &proposal["card"]["rationale"]),
    ] {
        for (field, expected, unavailable_reason) in [
            (
                "supporting_evidence",
                &dec.supporting_evidence,
                "no_supporting_evidence_recorded",
            ),
            (
                "opposing_evidence",
                &dec.opposing_evidence,
                "no_opposing_evidence_recorded",
            ),
        ] {
            let got = &rationale[field];
            if expected.is_empty() {
                assert_eq!(
                    got["status"], "unavailable",
                    "{label}.{field} must stay unavailable when the decision has no evidence"
                );
                assert_eq!(
                    got["reason"], unavailable_reason,
                    "{label}.{field} must keep the existing unavailable reason"
                );
            } else {
                assert_eq!(
                    got["status"], "available",
                    "{label}.{field} must be available when the decision has evidence"
                );
                assert_eq!(
                    got["value"],
                    serde_json::to_value(expected).unwrap(),
                    "{label}.{field} must equal the decision evidence"
                );
            }
        }
    }
}

fn decision_by_signal<'a>(
    decisions: &'a [EwmacDecisionRecord],
    signal_id: &str,
) -> &'a EwmacDecisionRecord {
    decisions
        .iter()
        .find(|d| d.signal_id == signal_id)
        .unwrap_or_else(|| panic!("missing stored decision for signal_id={signal_id}"))
}

/// P0B-20 Criterion 1 (`P14-08-F1`): the card of every new decision carries the exact
/// supporting/opposing evidence of its research decision (empty opposing stays unavailable).
#[test]
fn p0b20_criterion1_new_decision_card_carries_decision_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("p0b20_c1.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    assert!(run_ewmac_cli(&db, &cfg_zero, "2025-01-24T00:00:00Z")
        .status
        .success());

    let store = SqliteMarketStore::open(&db).unwrap();
    let runs = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs.len(), 1);
    let decisions = store
        .load_strategy_decisions_for_run(&runs[0].run_id)
        .unwrap();
    let accts = store
        .load_strategy_account_decisions_for_run(&runs[0].run_id)
        .unwrap();
    assert_eq!(accts.len(), 8);
    let mut saw_supporting = false;
    for acct in &accts {
        let dec = decision_by_signal(&decisions, &acct.signal_id);
        assert!(!dec.supporting_evidence.is_empty());
        saw_supporting = true;
        assert_card_evidence_matches_decision(acct, dec);
    }
    assert!(saw_supporting);
}

/// P0B-20 Criterion 2 (`P14-08-F1`): a second trial (swap full then swap zero) evaluates
/// already-stored SIGNAL_CANDIDATEs via `existing_dec`; its cards must also carry the stored
/// decision's exact evidence.
#[test]
fn p0b20_criterion2_stored_decision_second_trial_card_carries_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("p0b20_c2.sqlite");
    seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let cfg_full = ws_root().join("config/ewmac_demo_swap_full.toml");
    assert!(run_ewmac_cli(&db, &cfg_full, "2025-01-24T00:00:00Z")
        .status
        .success());
    assert!(run_ewmac_cli(&db, &cfg_zero, "2025-01-24T00:00:00Z")
        .status
        .success());

    let store = SqliteMarketStore::open(&db).unwrap();
    let runs = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs.len(), 2);
    let decisions = store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let second_decisions = store
        .load_strategy_decisions_for_run(&runs[1].run_id)
        .unwrap();
    assert!(
        second_decisions.is_empty(),
        "second trial must evaluate stored candidates, not add decisions"
    );
    let accts_second = store
        .load_strategy_account_decisions_for_run(&runs[1].run_id)
        .unwrap();
    assert_eq!(accts_second.len(), 8);
    for acct in &accts_second {
        let dec = decision_by_signal(&decisions, &acct.signal_id);
        assert!(!dec.supporting_evidence.is_empty());
        assert_card_evidence_matches_decision(acct, dec);
    }
}

/// Criterion 11: A legacy database containing Option A `job_reports` (`demo_synthetic_v1` /
/// `EWMAC_REPORT_PAYLOAD_V1:`) opens cleanly under v16, its Option A report is NOT read as state
/// and NOT counted as a trial, and a fresh run writes cleanly to Option B tables.
#[test]
fn c11_legacy_option_a_db_opens_and_reports_not_read_as_state() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c11_legacy_opt_a.sqlite");
    // Create a genuine schema-v15 DB containing a legacy Option A `job_reports` row (`demo_synthetic_v1`).
    seed_legacy_v15_option_a_db_for_test(&db).unwrap();

    // Opening under v16 upgrades cleanly, preserves the legacy Option A report, and does NOT
    // migrate it into strategy_trials / strategy_decisions or count it for SP-03.
    {
        let store = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(store.current_schema_version().unwrap(), 17);
        assert!(store
            .load_report_json("rep-legacy-opt-a")
            .unwrap()
            .is_some());
        assert!(store.load_strategy_trials(None).unwrap().is_empty());
        assert!(store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .is_empty());
        assert_eq!(store.count_sp03_unique_trials(None).unwrap(), 0);
    }

    // Seed synthetic H1 + derived daily bars on that upgraded DB and run EWMAC:
    // the legacy Option A report (which claims calendar 0000... and 2025-01-24 decided) must be
    // completely ignored as state, producing the exact canonical Option B digest.
    seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let out = run_ewmac_cli(&db, &cfg_zero, "2025-01-24T00:00:00Z");
    assert!(
        out.status.success(),
        "run-ewmac failed on DB with legacy Option A report:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let after = SqliteMarketStore::open(&db).unwrap();
    let runs = after
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0]
            .outcome
            .as_ref()
            .unwrap()
            .decisions_digest_sha256
            .as_deref(),
        Some(EXPECTED_DEMO_DIGEST_ZERO)
    );
    // Legacy Option A report is still intact and readable in job_reports.
    assert!(after
        .load_report_json("rep-legacy-opt-a")
        .unwrap()
        .is_some());
}

/// Criterion 13 & P0B-06-A9: Number of H1 queries per run is O(1) (= 1), independent of the
/// number of decision days, AND in-memory `IntradayH1RunCache::bars_as_of` matches SQL K-27
/// `load_intraday_bars_as_of_with_origin` identically across corrections, late bars, and availability.
#[test]
fn c13_h1_read_count_constant_across_decision_day_counts_and_pit_parity() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_zero = ws_root().join("config/ewmac_demo_swap_zero.toml");

    // Part A: Query count does NOT scale with decision days (5 days vs 20 days vs 65 days).
    let mut query_counts = Vec::new();
    let mut decision_counts = Vec::new();
    for (label, end_utc) in [
        ("short", "2024-11-04T00:00:00Z"),
        ("medium", "2024-12-02T00:00:00Z"),
        ("full", "2025-01-24T00:00:00Z"),
    ] {
        let db = dir.path().join(format!("c13_{label}.sqlite"));
        seed_demo_db(&db, DataOriginClass::SyntheticFixture);
        run_derive(&db);
        let mut store = SqliteMarketStore::open(&db).unwrap();
        store.reset_h1_read_query_count();
        run_ewmac_in_process(&mut store, &cfg_zero, end_utc, "2026-02-10T00:00:00Z").unwrap();
        let q = store.h1_read_query_count();
        let n_decs = store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .len();
        query_counts.push(q);
        decision_counts.push(n_decs);
    }
    assert!(
        decision_counts[0] < decision_counts[1] && decision_counts[1] < decision_counts[2],
        "expected strictly increasing decision days, got {decision_counts:?}"
    );
    assert_eq!(
        query_counts,
        vec![1, 1, 1],
        "H1 read query count must be exactly 1 per run regardless of decision-day count ({decision_counts:?}), got {query_counts:?}"
    );

    // Part B: Exact K-27 PIT parity between `IntradayH1RunCache::bars_as_of` and SQL
    // `load_intraday_bars_as_of_with_origin` across corrections, late H1, and available_at bounds.
    let db_pit = dir.path().join("c13_pit.sqlite");
    let lid = seed_demo_db(&db_pit, DataOriginClass::SyntheticFixture);
    {
        let (sym, _) = exness_listing_id("EURUSD").unwrap();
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
        // Insert a correction to 2025-01-03T12:00Z received at 2025-01-06T00:00Z (after Jan 5, at Jan 6)
        // AND a late bar with available_at = 2025-01-08T00:00Z.
        let mut store = SqliteMarketStore::open(&db_pit).unwrap();
        let mk_bar = |start_s: &str, rec_s: &str, av_s: Option<&str>, px: Decimal| {
            let start = ts(start_s);
            let end = start + Duration::hours(1);
            let mut tset = TimestampSet::received(ts(rec_s));
            tset.event_time = Some(start);
            tset.valid_from = Some(start);
            tset.valid_to = Some(end);
            tset.available_at = av_s.map(ts);
            Observation {
                listing_id: lid.clone(),
                kind: ObservationKind::Bar(BarObservation {
                    period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                    price_basis: ObservationValue::present(BarPriceBasis::Bid),
                    adjustment_basis: ObservationValue::present(
                        PriceAdjustmentBasis::RawUnadjusted,
                    ),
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
                timestamps: tset,
                raw_reference: ObservationValue::missing("pit-test"),
            }
        };
        let art = RawArtifact {
            artifact_id: "art-pit-corr".into(),
            provider: "exness".into(),
            source_product: "bars_h1".into(),
            file_name: "pit_corr.json".into(),
            file_size_bytes: 2,
            sha256_hex: "b".repeat(64),
            origin_class: DataOriginClass::SyntheticFixture,
            schema_version: "1".into(),
            received_at: ts("2025-01-06T00:00:00Z"),
            limitations: vec![],
        };
        store
            .persist_intraday_page(
                "run-pit-corr",
                "pit",
                DataOriginClass::SyntheticFixture,
                ts("2025-01-06T00:00:00Z"),
                &art,
                &reg,
                "H1",
                &[
                    mk_bar(
                        "2025-01-03T12:00:00Z",
                        "2025-01-06T00:00:00Z",
                        Some("2025-01-03T13:00:00Z"),
                        dec!(1.23456),
                    ),
                    mk_bar(
                        "2025-01-07T00:00:00Z",
                        "2025-01-07T01:00:00Z",
                        Some("2025-01-08T00:00:00Z"),
                        dec!(1.34567),
                    ),
                ],
                &[],
                None,
            )
            .unwrap();
    }
    let store = SqliteMarketStore::open(&db_pit).unwrap();
    let cache = store.load_intraday_h1_run_cache(&lid).unwrap();
    for check_t in [
        "2025-01-03T13:00:00Z",
        "2025-01-05T23:59:59Z",
        "2025-01-06T00:00:00Z",
        "2025-01-07T01:00:00Z",
        "2025-01-08T00:00:00Z",
        "2025-01-24T00:00:00Z",
    ] {
        let t = ts(check_t);
        let mem: Vec<_> = cache.bars_as_of(t).into_iter().cloned().collect();
        let sql = store
            .load_intraday_bars_as_of_with_origin(&lid, "H1", t)
            .unwrap();
        assert_eq!(
            mem, sql,
            "in-memory K-27 PIT diverged from SQL at {check_t}"
        );
    }
}

/// Audit P0B-16: the storage functions enforce three guards themselves, without the worker's
/// earlier checks: one calendar per (strategy, instrument), a cancel requested before the commit,
/// and data origin that changed after the run started.
#[test]
fn audit_storage_guards_calendar_cancel_and_late_origin_change() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("audit_guards.sqlite");
    let lid = seed_demo_db(&db, DataOriginClass::SyntheticFixture);
    run_derive(&db);
    let cfg = ws_root().join("config/ewmac_demo_swap_zero.toml");
    let end = "2025-01-24T00:00:00Z";
    let mut store = SqliteMarketStore::open(&db).unwrap();
    run_ewmac_in_process(&mut store, &cfg, end, "2026-02-10T00:00:00Z").unwrap();
    let first = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap()
        .remove(0);
    let stored = store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    let params = build_ewmac_job_params(&cfg, "EURUSD", end, None, None, None).unwrap();
    let now = ts("2026-02-11T00:00:02Z");
    let h1 = store.load_intraday_h1_run_cache(&lid).unwrap();
    let proof = store
        .verify_synthetic_only_db_with_h1_cache(&h1, &h1.all_observation_ids())
        .unwrap();

    let start = |store: &mut SqliteMarketStore, key: &str, calendar_sha256: &str| {
        let submitted = store
            .submit_research_job(
                &NewJob {
                    job_type: JobType::RunEwmacStrategy,
                    scope: JobScope {
                        market: "forex".into(),
                        instruments: vec!["*".into()],
                        team: "demo-research".into(),
                        role: "run-ewmac".into(),
                        priority: 0,
                        priority_reason: key.into(),
                        requester: "test".into(),
                    },
                    input_refs: vec![key.into()],
                    idempotency_key: key.into(),
                    payload: serde_json::to_value(&params).unwrap(),
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 60,
                    max_attempts: 1,
                },
                "demo-research",
                MarketClass::Forex,
                "EXNESS",
                InvocationMode::DirectUser,
                ts("2026-02-11T00:00:00Z"),
            )
            .unwrap();
        let ResearchJobSubmitOutcome::Admitted(submitted) = submitted else {
            panic!("expected admitted");
        };
        let job = store
            .claim_job(&submitted.job.job_id, ts("2026-02-11T00:00:01Z"))
            .unwrap()
            .unwrap();
        let identity = serde_json::to_value(&params.trial_identity).unwrap();
        let run_id = format!("srun-{}-a1", job.job_id);
        let begun = store.begin_strategy_run(
            &NewStrategyTrial {
                trial_hash_sha256: params.trial_hash_sha256.clone(),
                strategy_id: EWMAC_STRATEGY_ID.into(),
                strategy_version: "v1".into(),
                identity_json: aiges_domain::canonical_json_string(&identity).unwrap(),
            },
            &NewStrategyRun {
                run_id: run_id.clone(),
                trial_hash_sha256: params.trial_hash_sha256.clone(),
                job_id: job.job_id.clone(),
                attempt_number: 1,
                strategy_id: EWMAC_STRATEGY_ID.into(),
                strategy_version: "v1".into(),
                engine_version: "aiges-worker-ewmac-v0.1.0".into(),
                instrument: "EURUSD".into(),
                data_origin: DataOriginClass::SyntheticFixture,
                calendar_version: first.calendar_version.clone(),
                calendar_sha256: calendar_sha256.into(),
                config_versions_json: "{}".into(),
                range_start_utc: None,
                range_end_utc: ts(end),
                warm_up_status: "not_configured".into(),
                provenance_digest_sha256: proof.digest_hex(),
            },
            Some(&proof),
            now,
        );
        (job, run_id, begun)
    };
    let commit = |store: &mut SqliteMarketStore, job: &aiges_domain::JobContract, run_id: &str| {
        let mut dec = stored[0].clone();
        dec.signal_id = format!("sig-audit-{run_id}");
        let decisions = vec![dec];
        let report = ReportContract {
            report_id: format!("rep-{run_id}"),
            job_id: job.job_id.clone(),
            producer: "test".into(),
            schema_version: REPORT_SCHEMA_VERSION.into(),
            scope: job.scope.clone(),
            generated_at: now,
            decision_time: ts(end),
            findings: vec!["storage_profile=strategy_tables_v1".into()],
            supporting_evidence: vec![],
            opposing_evidence: vec![],
            limitations: vec![],
            source_refs: vec!["audit".into()],
            reason: "audit".into(),
            payload_hash_sha256: String::new(),
            supersedes: None,
        }
        .with_computed_payload_hash()
        .unwrap();
        store.commit_strategy_run_and_succeed_job(
            &job.job_id,
            1,
            &StrategyRunCommit {
                run_id: run_id.into(),
                strategy_id: EWMAC_STRATEGY_ID.into(),
                instrument: "EURUSD".into(),
                calendar_sha256: first.calendar_sha256.clone(),
                trial_hash_sha256: params.trial_hash_sha256.clone(),
                data_origin: DataOriginClass::SyntheticFixture,
                provenance_digest_sha256: proof.digest_hex(),
                decisions_digest_sha256: compute_ewmac_decisions_digest(&decisions, &[]).unwrap(),
                decisions,
                account_decisions: vec![],
                counts: Default::default(),
                summary_reason: "audit".into(),
                proof,
            },
            Some(&proof),
            None,
            &report,
            now,
        )
    };
    let decisions_now = |store: &SqliteMarketStore| {
        store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .len()
    };

    // 1. A second calendar for the same strategy and instrument never gets a run (K-46).
    let (_, _, begun) = start(&mut store, "audit-calendar", &"f".repeat(64));
    assert!(begun.unwrap_err().to_string().contains("calendar conflict"));
    let runs = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
        .unwrap();
    assert_eq!(runs.len(), 1, "a rejected run must not be stored");

    // 2. Cancel requested before the commit: job CANCELLED, no decision, run closed as failed.
    let (job, run_id, begun) = start(&mut store, "audit-cancel", &first.calendar_sha256);
    begun.unwrap();
    store.request_cancel(&job.job_id, now).unwrap();
    commit(&mut store, &job, &run_id).unwrap();
    let after = store.get_job(&job.job_id).unwrap().unwrap();
    assert_eq!(after.status, JobStatus::Cancelled);
    assert_eq!(decisions_now(&store), stored.len());
    let run = store.load_strategy_run(&run_id).unwrap().unwrap();
    assert_eq!(run.outcome.unwrap().status, "failed");

    // 3. A non-synthetic artifact that appears after the run started blocks the commit (K-56).
    let (job, run_id, begun) = start(&mut store, "audit-origin", &first.calendar_sha256);
    begun.unwrap();
    let (_, reg) = demo_registration();
    store
        .persist_intraday_page(
            "run-late-real",
            "audit",
            DataOriginClass::ForwardRecorded,
            now,
            &RawArtifact {
                artifact_id: "art-late-real".into(),
                provider: "exness".into(),
                source_product: "bars_h1".into(),
                file_name: "late_real.json".into(),
                file_size_bytes: 2,
                sha256_hex: "c".repeat(64),
                origin_class: DataOriginClass::ForwardRecorded,
                schema_version: "1".into(),
                received_at: now,
                limitations: vec![],
            },
            &reg,
            "H1",
            &[],
            &[],
            None,
        )
        .unwrap();
    let err = commit(&mut store, &job, &run_id).unwrap_err();
    assert!(
        err.to_string().contains(REASON_NON_SYNTHETIC_INPUT),
        "{err}"
    );
    assert_eq!(decisions_now(&store), stored.len());
}
