//! P0C-09 (C-01, K-27): end-to-end tests for SAKSI point-in-time price versions,
//! pre-signal snapshots from decision bars, evidence eligibility, legacy upgrade compatibility,
//! failure paths, and mutations M1-M11.

use std::path::Path;
use std::process::Command;

use aiges_data::{
    synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, BEI_VENUE,
    DEFAULT_SYNTHETIC_SEED, SYNTHETIC_TICKER_TAKE_PROFIT,
};
use aiges_domain::{
    utc_from_text, DailyBar, DataOriginClass, FixedClock, JobType, MarketClass, ProvenanceRecord,
    TeamLifecycle, TeamPermission, TeamRecord, TeamRole,
};
use aiges_storage::{sha256_hex_bytes, SqliteMarketStore, SAKSI_PRICE_VERSION_RULE_V1};
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::runner::{run_cli_research_job, RunSaksiShadowParams};
use chrono::NaiveDate;
use rust_decimal_macros::dec;
use serde_json::Value;

const DECISION_TIME: &str = "2026-12-18T00:00:00Z";
const EQUITY: &str = "100000000";

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn config(name: &str) -> String {
    format!("{}/../../config/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn sqlite_query_lines(db_path: &Path, sql: &str) -> Vec<String> {
    let script = r#"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
for row in c.execute(sys.argv[2]).fetchall():
    print("|".join("" if v is None else str(v) for v in row))
"#;
    for exe in ["python3", "python"] {
        if let Ok(out) = Command::new(exe)
            .args(["-c", script, db_path.to_str().unwrap(), sql])
            .output()
        {
            assert!(
                out.status.success(),
                "sqlite_query_lines failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|s| s.to_string())
                .collect();
        }
    }
    panic!("python3/python unavailable for sqlite inspection");
}

fn sqlite_exec(db_path: &Path, sql: &str) {
    let script = r#"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.executescript(sys.argv[2])
c.commit()
"#;
    for exe in ["python3", "python"] {
        if let Ok(out) = Command::new(exe)
            .args(["-c", script, db_path.to_str().unwrap(), sql])
            .output()
        {
            assert!(
                out.status.success(),
                "sqlite_exec failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }
    }
    panic!("python3/python unavailable for sqlite exec");
}

fn populate_store(store: &mut SqliteMarketStore, with_available_at: bool) {
    let mut batch = fetch_for_research_saksi(
        &SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED),
        &HistoricalRequest {
            source: "synthetic_fixture".to_string(),
            origin_class: DataOriginClass::SyntheticFixture,
            received_at: utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        },
    )
    .unwrap();
    for bar in &mut batch.daily_bars {
        bar.source_product = "idx_equity_eod_professional".to_string();
        if with_available_at {
            bar.timestamps.available_at =
                Some(utc_from_text(&format!("{}T09:00:00Z", bar.trade_date)).unwrap());
        }
    }
    store
        .persist_ingestion(
            &batch.provenance,
            &batch.artifacts,
            &batch.instruments,
            &batch.daily_bars,
            &batch.index_bars,
            &batch.corporate_actions,
            &batch.trading_states,
            &batch.quarantine,
        )
        .unwrap();
    let now = utc_from_text("2026-12-15T00:00:00Z").unwrap();
    let team = TeamRecord {
        team_id: "idx-saksi-test".to_string(),
        role: TeamRole::SaksiEvaluator,
        market_class: MarketClass::Equity,
        allowed_venues: vec![BEI_VENUE.to_string()],
        allowed_instruments: vec!["*".to_string()],
        permissions: vec![TeamPermission::RunResearch, TeamPermission::EvaluateSaksi],
        lifecycle: TeamLifecycle::Active,
        rules_version: "rules-v0.1".to_string(),
        max_concurrent_jobs: 4,
        last_heartbeat_at: None,
        registered_at: now,
        updated_at: now,
    };
    store
        .register_team(&team, "test:p0c09", "register active team for SAKSI")
        .unwrap();
}

fn build_file_store(db_path: &Path, with_available_at: bool) -> SqliteMarketStore {
    let mut store = SqliteMarketStore::open(db_path).unwrap();
    populate_store(&mut store, with_available_at);
    store
}

fn run_saksi_job_at(
    store: &mut SqliteMarketStore,
    decision_time: &str,
) -> (Value, aiges_domain::ReportContract) {
    let params = RunSaksiShadowParams {
        start_date: synthetic_decision_date().to_string(),
        end_date: synthetic_decision_date().to_string(),
        decision_time: Some(decision_time.to_string()),
        equity_idr: EQUITY.to_string(),
        horizon_bars: 10,
        rules_config: config("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config("event_gate.idx_exploratory_v0_1.toml"),
    };
    let out = run_cli_research_job(
        JobType::RunSaksiShadow,
        serde_json::to_value(params).unwrap(),
        vec!["db:test".to_string()],
        "idx-saksi-test",
        store,
        &FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap()),
    )
    .unwrap();
    (serde_json::from_str(&out.output_json).unwrap(), out.report)
}

fn run_saksi_job(store: &mut SqliteMarketStore) -> (Value, aiges_domain::ReportContract) {
    run_saksi_job_at(store, DECISION_TIME)
}

fn cohort_counts(out: &Value, cohort: &str) -> [u64; 5] {
    let c = &out["saksi_report"][cohort];
    [
        "candidates_total",
        "filled_trades",
        "tp_hits",
        "sl_hits",
        "unfilled_expired",
    ]
    .map(|k| c[k].as_u64().unwrap())
}

fn inject_bar_correction(
    store: &mut SqliteMarketStore,
    run_id: &str,
    mut bar: DailyBar,
    received_at: &str,
) {
    bar.timestamps.received_at = utc_from_text(received_at).unwrap();
    bar.timestamps.recorded_at = None;
    let prov = ProvenanceRecord {
        run_id: run_id.to_string(),
        pipeline_version: "test-correction".to_string(),
        origin_class: DataOriginClass::SyntheticFixture,
        started_at: utc_from_text(received_at).unwrap(),
        artifact_count: 0,
        canonical_digest_sha256: String::new(),
        explicit_limitations: vec![],
    };
    store
        .persist_ingestion(&prov, &[], &[], &[bar], &[], &[], &[], &[])
        .unwrap();
}

/// Kriteria 6, M2, M8: uncorrected job produces byte-for-byte identical run_id, golden digest,
/// manifest hashes, report JSON, all 6 ledger rows, and decision payloads as recorded on `b95fa47`
/// before any P0C-09 changes.
#[test]
fn c6_uncorrected_job_matches_pre_change_baseline_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("c6_baseline.sqlite");
    let mut store = build_file_store(&db_path, false);
    let (out, _rep) = run_saksi_job(&mut store);

    let run_id = out["saksi_report"]["manifest"]["run_id"].as_str().unwrap();
    let digest = out["saksi_report"]["golden_replay_digest_sha256"]
        .as_str()
        .unwrap();
    let dataset_sha = out["saksi_report"]["manifest"]["dataset_sha256"]
        .as_str()
        .unwrap();
    let inputs_sha = out["saksi_report"]["manifest"]["inputs_sha256"]
        .as_str()
        .unwrap();
    let report_sha = sha256_hex_bytes(
        serde_json::to_string(&out["saksi_report"])
            .unwrap()
            .as_bytes(),
    );

    // Exact baseline values recorded on unmodified b95fa47 (Step 6a):
    assert_eq!(
        run_id, "saksi-89288af9ba099ba6",
        "run_id must stay frozen (M8)"
    );
    assert_eq!(
        digest, "89288af9ba099ba668e6e57231488c8429adcabb42ad92ae867034f3984de8c7",
        "golden digest must stay frozen (M8)"
    );
    assert_eq!(
        dataset_sha, "ed999d56c4b9ae62b3151ef5d0ed3823144813ad527f6c695a54d4e0de4834d1",
        "dataset_sha256 must stay frozen (M2/M8)"
    );
    assert_eq!(
        inputs_sha, "649b930abff97fa8bfa8150570e5a58e2d45665dfae9dbc80a0e2e3b976f4c9c",
        "inputs_sha256 must stay frozen (M8)"
    );
    assert_eq!(
        report_sha, "39173b9f753ebd1d17c3781ad0acdb9c84f4e3b3a4587b354bda1a1a2b16aeca",
        "SaksiReport JSON must stay unchanged (M8)"
    );
    assert_eq!(
        cohort_counts(&out, "primary_signal_quality_cohort"),
        [3, 2, 1, 1, 1]
    );
    assert_eq!(
        cohort_counts(&out, "primary_portfolio_constrained_cohort"),
        [3, 1, 1, 0, 0]
    );

    // New job output metadata (outside SaksiReport/SimulationManifest):
    assert_eq!(out["price_version_rule"], SAKSI_PRICE_VERSION_RULE_V1);
    assert!(!out["decision_bars_sha256"].as_str().unwrap().is_empty());
    assert!(!out["simulation_bars_sha256"].as_str().unwrap().is_empty());
    assert_eq!(out["bars_corrected_after_simulation"], 0);
    assert_eq!(out["evidence_eligible"], true);

    // Evidence reader succeeds and returns all 3 simulated decision snapshots.
    let evidence = store.load_saksi_run_for_evidence(run_id).unwrap();
    assert_eq!(
        evidence.price_version.price_version_rule,
        SAKSI_PRICE_VERSION_RULE_V1
    );
    assert_eq!(evidence.decision_snapshots.len(), 3);
    drop(store);

    // Verify all 6 ledger rows and decision payload hashes match b95fa47 exactly:
    let ledger_rows = sqlite_query_lines(
        &db_path,
        "SELECT l.signal_id, l.cohort, l.outcome, l.payload_hash_sha256, d.payload_hash_sha256
         FROM saksi_evidence_ledger l
         JOIN research_decision_records d ON d.record_id = l.decision_record_id
         ORDER BY l.signal_id, l.cohort",
    );
    assert_eq!(
        ledger_rows,
        vec![
            "sig-4c02e491709cdb75|primary_portfolio_constrained|take_profit_hit|f2685081118a6770779d680bda4e2618ff5ca44e903910268fbc57ce5f713bba|fb1c6b4afb24e981ef331d071d93616d9f6ece41d6adaa0e535f4939f8e14d5a",
            "sig-4c02e491709cdb75|primary_signal_quality|take_profit_hit|de39d17d254c296a8a971946e8bd3d7e4ceaf73568053cf8b9ca6ef8284aea93|fb1c6b4afb24e981ef331d071d93616d9f6ece41d6adaa0e535f4939f8e14d5a",
            "sig-d4fd5ae43a5aef57|primary_portfolio_constrained|skipped_portfolio_tier2_limit|afe0acadaa874de2ca8782eabdcbd669f071bfa7d98de0257d45c28097b5c13e|66e48a5990ba68c269983a4ead0b03df71dd61edbc9b366f3e3057874207d313",
            "sig-d4fd5ae43a5aef57|primary_signal_quality|unfilled_expired|eebc0fe64ea588e7de80ce451cac2662e0c97bc038f0ac1ecef559d5669eb3e7|66e48a5990ba68c269983a4ead0b03df71dd61edbc9b366f3e3057874207d313",
            "sig-e0101fba8ca06fdc|primary_portfolio_constrained|skipped_portfolio_tier2_limit|568b18b7cc5b3d4b8ad01f99cb550e6f35ca0b4cf72cc9b22ea4e485be122460|a9430a51cc7bca20a7de0c3aa4b1dec7ae41bcd312f17c50de4ca44976193f5c",
            "sig-e0101fba8ca06fdc|primary_signal_quality|stop_loss_hit|72c008860e6f293e5278712966384297d97577843d60d28b4fe9fca524234943|a9430a51cc7bca20a7de0c3aa4b1dec7ae41bcd312f17c50de4ca44976193f5c",
        ]
    );
}

/// Kriteria 1, 3, 4, M1, M2, M6: a post-decision bar corrected after its `available_at` so SL
/// would hit MUST still be simulated using its original version; run_id, golden digest, ledger,
/// and fill numbers match the uncorrected run; corrected bar count = 1; rerun after another late
/// correction stays `duplicate_identical` and reports count = 2.
#[test]
fn c1_c4_post_decision_bar_corrected_to_sl_keeps_identical_run_and_counts_corrected_bar() {
    let dir = tempfile::tempdir().unwrap();
    let base_db = dir.path().join("c1_base.sqlite");
    let corr_db = dir.path().join("c1_corr.sqlite");

    // 1. Run without correction (explicit available_at on every bar), with decision_time equal
    //    to the exact close of decision_date (2026-02-27T09:00:00Z, BEFORE F1..F5 close) so that
    //    filtering simulation bars by decision_time (M2) would drop all future bars and fail!
    let mut base_store = build_file_store(&base_db, true);
    let (base_out, base_report) = run_saksi_job_at(&mut base_store, "2026-02-27T09:00:00Z");
    let base_run_id = base_out["saksi_report"]["manifest"]["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    let base_digest = base_out["saksi_report"]["golden_replay_digest_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        cohort_counts(&base_out, "primary_signal_quality_cohort"),
        [3, 2, 1, 1, 1],
        "future bars must remain visible for simulation (M2)"
    );
    assert_eq!(base_out["bars_corrected_after_simulation"], 0);
    assert_eq!(base_out["bars_without_available_at"], 0);
    assert!(
        !base_report
            .limitations
            .iter()
            .any(|l| l.contains("newer provider correction")),
        "uncorrected run must not emit correction limitation"
    );
    drop(base_store);
    let base_ledger = sqlite_query_lines(
        &base_db,
        "SELECT signal_id, cohort, outcome, fill_price, exit_price, net_pnl_idr, payload_hash_sha256
         FROM saksi_evidence_ledger ORDER BY signal_id, cohort",
    );

    // 2. Identical DB + late correction on SYTP F2 (2026-03-03) dropping low to hit SL.
    let mut corr_store = build_file_store(&corr_db, true);
    let f2 = NaiveDate::from_ymd_opt(2026, 3, 3).unwrap();
    let mut f2_bar = corr_store
        .load_daily_bars_by_source("idx_equity_eod_professional")
        .unwrap()
        .into_iter()
        .find(|b| b.symbol.as_str() == SYNTHETIC_TICKER_TAKE_PROFIT && b.trade_date == f2)
        .unwrap();
    f2_bar.open = Some(dec!(36000));
    f2_bar.high = Some(dec!(36500));
    f2_bar.low = Some(dec!(34000));
    f2_bar.close = dec!(34500);
    inject_bar_correction(
        &mut corr_store,
        "late-corr-f2",
        f2_bar,
        "2026-12-19T00:00:00Z",
    );

    let (corr_out, corr_report) = run_saksi_job_at(&mut corr_store, "2026-02-27T09:00:00Z");
    assert_eq!(
        corr_out["saksi_report"]["manifest"]["run_id"]
            .as_str()
            .unwrap(),
        base_run_id,
        "post-decision correction must not change run_id (M1)"
    );
    assert_eq!(
        corr_out["saksi_report"]["golden_replay_digest_sha256"]
            .as_str()
            .unwrap(),
        base_digest,
        "post-decision correction must not change golden digest (M1)"
    );
    assert_eq!(
        cohort_counts(&corr_out, "primary_signal_quality_cohort"),
        [3, 2, 1, 1, 1],
        "SYTP must still hit TP, not SL (M1)"
    );
    assert_eq!(
        cohort_counts(&corr_out, "primary_portfolio_constrained_cohort"),
        [3, 1, 1, 0, 0]
    );
    assert_eq!(
        corr_out["bars_corrected_after_simulation"], 1,
        "late correction on F2 must be counted (M6)"
    );
    assert_eq!(corr_out["bars_without_available_at"], 0);
    assert_eq!(corr_out["evidence_eligible"], true);
    assert!(
        corr_report
            .limitations
            .iter()
            .any(|l| l.contains("1 daily bar(s) have newer provider correction")),
        "limitations must report corrected bar count: {:?}",
        corr_report.limitations
    );

    // 3. Inject a second late correction on SYTP F3 (2026-03-04) and rerun on the SAME DB ->
    //    must remain duplicate_identical and report bars_corrected_after_simulation = 2.
    let f3 = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
    let mut f3_bar = corr_store
        .load_daily_bars_by_source("idx_equity_eod_professional")
        .unwrap()
        .into_iter()
        .find(|b| b.symbol.as_str() == SYNTHETIC_TICKER_TAKE_PROFIT && b.trade_date == f3)
        .unwrap();
    f3_bar.close -= dec!(500);
    inject_bar_correction(
        &mut corr_store,
        "late-corr-f3",
        f3_bar,
        "2026-12-19T12:00:00Z",
    );

    let (rerun_out, _) = run_saksi_job_at(&mut corr_store, "2026-02-27T09:00:00Z");
    assert_eq!(
        rerun_out["evidence_ledger_persist_outcome"],
        "duplicate_identical"
    );
    assert_eq!(rerun_out["bars_corrected_after_simulation"], 2);
    drop(corr_store);

    let corr_ledger = sqlite_query_lines(
        &corr_db,
        "SELECT signal_id, cohort, outcome, fill_price, exit_price, net_pnl_idr, payload_hash_sha256
         FROM saksi_evidence_ledger ORDER BY signal_id, cohort",
    );
    assert_eq!(
        corr_ledger, base_ledger,
        "ledger rows must match uncorrected run verbatim (M1)"
    );
}

/// Kriteria 2, 3, M3, M5: correcting the decision-date bar:
/// - before decision_time -> decision & pre_signal_snapshot & stored snapshot use new price;
/// - exact decision_time -> same (`received_at <=`, kills M3);
/// - 1 microsecond after decision_time -> decision & snapshots keep original price.
#[test]
fn c2_c3_decision_bar_correction_boundary_and_snapshot_uses_decision_bars() {
    let run_case = |received_at: Option<&str>| {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("c2.sqlite");
        let mut store = build_file_store(&db, true);
        let dec_date = synthetic_decision_date();

        let original_bar = store
            .load_daily_bars_by_source("idx_equity_eod_professional")
            .unwrap()
            .into_iter()
            .find(|b| b.symbol.as_str() == SYNTHETIC_TICKER_TAKE_PROFIT && b.trade_date == dec_date)
            .unwrap();
        let original_close = original_bar.close;
        let corrected_close = original_close + dec!(25);

        let corr_obs_id = if let Some(ts) = received_at {
            let mut revised = original_bar.clone();
            revised.close = corrected_close;
            revised.bid = Some(corrected_close);
            revised.offer = Some(corrected_close + dec!(25));
            inject_bar_correction(&mut store, "dec-bar-corr", revised, ts);
            let vers = store
                .load_daily_bar_versions_by_source("idx_equity_eod_professional")
                .unwrap();
            vers.iter()
                .filter(|v| {
                    v.bar.symbol.as_str() == SYNTHETIC_TICKER_TAKE_PROFIT
                        && v.bar.trade_date == dec_date
                })
                .map(|v| v.observation_id)
                .max()
                .unwrap()
        } else {
            let vers = store
                .load_daily_bar_versions_by_source("idx_equity_eod_professional")
                .unwrap();
            vers.iter()
                .find(|v| {
                    v.bar.symbol.as_str() == SYNTHETIC_TICKER_TAKE_PROFIT
                        && v.bar.trade_date == dec_date
                })
                .unwrap()
                .observation_id
        };

        let (out, _) = run_saksi_job(&mut store);
        let run_id = out["saksi_report"]["manifest"]["run_id"]
            .as_str()
            .unwrap()
            .to_string();
        let evidence = store.load_saksi_run_for_evidence(&run_id).unwrap();
        let sytp_snap = evidence
            .decision_snapshots
            .into_iter()
            .find(|s| s.symbol == SYNTHETIC_TICKER_TAKE_PROFIT)
            .expect("SYTP snapshot must exist");
        let sytp_trade = out["sample_filled_trades"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["symbol"] == SYNTHETIC_TICKER_TAKE_PROFIT)
            .expect("SYTP filled trade must exist")
            .clone();
        (
            original_close,
            corrected_close,
            corr_obs_id,
            sytp_snap,
            sytp_trade,
            out,
        )
    };

    let (orig_close, corr_close, orig_obs, base_snap, base_trade, _) = run_case(None);
    assert_eq!(base_snap.close, orig_close);
    assert_eq!(base_snap.observation_id, orig_obs);
    assert_eq!(
        base_trade["pre_signal_snapshot"]["last_price"]
            .as_str()
            .unwrap(),
        orig_close.to_string()
    );

    // 1. Received 1us BEFORE decision_time -> corrected price in BOTH pre_signal_snapshot (M5)
    //    and saksi_decision_price_snapshots!
    let (_, _, before_obs, before_snap, before_trade, before_out) =
        run_case(Some("2026-12-17T23:59:59.999999Z"));
    assert_eq!(before_snap.close, corr_close);
    assert_eq!(before_snap.bid, Some(corr_close));
    assert_eq!(before_snap.offer, Some(corr_close + dec!(25)));
    assert_eq!(before_snap.trade_date, synthetic_decision_date());
    assert_eq!(
        before_snap.available_at,
        Some(utc_from_text(&format!("{}T09:00:00Z", synthetic_decision_date())).unwrap())
    );
    assert_eq!(
        before_snap.received_at,
        utc_from_text("2026-12-17T23:59:59.999999Z").unwrap()
    );
    assert_eq!(before_snap.source_product, "idx_equity_eod_professional");
    assert!(!before_snap.source_file.is_empty());
    assert_eq!(before_snap.observation_id, before_obs);
    assert_ne!(before_obs, orig_obs);
    assert_eq!(
        before_trade["pre_signal_snapshot"]["last_price"]
            .as_str()
            .unwrap(),
        corr_close.to_string(),
        "capture_pre_signal_snapshot must use decision-time bars, not simulation bars (M5)"
    );
    // Simulation still used the original bar at available_at, so corrected bar count == 1.
    assert_eq!(before_out["bars_corrected_after_simulation"], 1);

    // 2. Received AT EXACT decision_time -> corrected price used (`received_at <=`, kills M3).
    let (_, _, exact_obs, exact_snap, exact_trade, _) =
        run_case(Some("2026-12-18T00:00:00.000000Z"));
    assert_eq!(
        exact_snap.close, corr_close,
        "exact decision_time must include correction (M3)"
    );
    assert_eq!(exact_snap.observation_id, exact_obs);
    assert_eq!(
        exact_trade["pre_signal_snapshot"]["last_price"]
            .as_str()
            .unwrap(),
        corr_close.to_string()
    );

    // 3. Received 1us AFTER decision_time -> old price used.
    let (_, _, after_obs, after_snap, after_trade, _) =
        run_case(Some("2026-12-18T00:00:00.000001Z"));
    assert_eq!(after_snap.close, orig_close);
    assert_eq!(after_snap.observation_id, orig_obs);
    assert_ne!(after_snap.observation_id, after_obs);
    assert_eq!(
        after_trade["pre_signal_snapshot"]["last_price"]
            .as_str()
            .unwrap(),
        orig_close.to_string()
    );
}

/// Kriteria 4 & M11: bars without `available_at` use their first stored version (never dropped)
/// and are counted in `bars_without_available_at`.
#[test]
fn c4_bars_without_available_at_use_first_version_and_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c4_no_avail.sqlite");
    let mut store = build_file_store(&db, false);
    let total_bars = store
        .load_daily_bar_versions_by_source("idx_equity_eod_professional")
        .unwrap()
        .len();
    assert!(total_bars > 0);

    // Late correction on SYTP F2 without available_at -> simulation keeps first version!
    let f2 = NaiveDate::from_ymd_opt(2026, 3, 3).unwrap();
    let mut f2_bar = store
        .load_daily_bars_by_source("idx_equity_eod_professional")
        .unwrap()
        .into_iter()
        .find(|b| b.symbol.as_str() == SYNTHETIC_TICKER_TAKE_PROFIT && b.trade_date == f2)
        .unwrap();
    f2_bar.low = Some(dec!(34000));
    f2_bar.close = dec!(34500);
    inject_bar_correction(&mut store, "late-no-avail", f2_bar, "2026-12-19T00:00:00Z");

    let (out, _) = run_saksi_job(&mut store);
    assert_eq!(
        out["bars_without_available_at"].as_u64().unwrap(),
        total_bars as u64,
        "every bar without available_at must be kept and counted (M11)"
    );
    assert_eq!(out["bars_corrected_after_simulation"], 1);
    assert_eq!(
        out["saksi_report"]["manifest"]["run_id"].as_str().unwrap(),
        "saksi-89288af9ba099ba6",
        "bars without available_at must simulate from first stored version (M11)"
    );
    let evidence = store
        .load_saksi_run_for_evidence("saksi-89288af9ba099ba6")
        .unwrap();
    assert!(evidence
        .decision_snapshots
        .iter()
        .all(|s| s.available_at.is_none()));
}

/// Kriteria 5 & 8 (M7): a legacy run persisted via `persist_saksi_run` without price versions is
/// refused by `load_saksi_run_for_evidence`; re-running the real SAKSI job returns
/// `duplicate_identical`, attaches the price version record and snapshots, and makes it eligible.
#[test]
fn c5_c8_legacy_run_without_price_versions_rejected_as_evidence_then_upgraded_on_rerun() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c5_c8_legacy.sqlite");

    // 1. Run once cleanly to obtain the real report/results, then copy into a second DB using
    //    the legacy `persist_saksi_run` (no price-version rows).
    let ref_db = dir.path().join("ref.sqlite");
    let mut ref_store = build_file_store(&ref_db, false);
    let (ref_out, _) = run_saksi_job(&mut ref_store);
    let run_id = ref_out["saksi_report"]["manifest"]["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    drop(ref_store);

    // Clone the DB, then simulate a pre-0012 legacy state by recreating a fresh DB and copying
    // only the legacy tables (`saksi_runs`, `saksi_evidence_ledger`, `evaluated_research_records`,
    // `research_decision_records`) WITHOUT `saksi_run_price_versions` / `saksi_decision_price_snapshots`.
    let mut legacy_store = build_file_store(&db, false);
    drop(legacy_store);
    sqlite_exec(
        &db,
        &format!(
            "ATTACH DATABASE '{}' AS src;
             INSERT INTO evaluated_research_records SELECT * FROM src.evaluated_research_records;
             INSERT INTO research_decision_records SELECT * FROM src.research_decision_records;
             INSERT INTO saksi_runs SELECT * FROM src.saksi_runs;
             INSERT INTO saksi_evidence_ledger SELECT * FROM src.saksi_evidence_ledger;
             DETACH DATABASE src;",
            ref_db.display()
        ),
    );
    legacy_store = SqliteMarketStore::open(&db).unwrap();

    // Evidence reader MUST reject the legacy run (M7).
    let err = legacy_store
        .load_saksi_run_for_evidence(&run_id)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("missing price version record"),
        "legacy run without price versions must be rejected (M7): {err}"
    );

    // Re-running the real SAKSI job returns `duplicate_identical` and attaches K-27 records.
    let (rerun_out, _) = run_saksi_job(&mut legacy_store);
    assert_eq!(
        rerun_out["evidence_ledger_persist_outcome"],
        "duplicate_identical"
    );
    assert_eq!(rerun_out["evidence_eligible"], true);

    let evidence = legacy_store.load_saksi_run_for_evidence(&run_id).unwrap();
    assert_eq!(evidence.decision_snapshots.len(), 3);
    assert_eq!(
        evidence.price_version.price_version_rule,
        SAKSI_PRICE_VERSION_RULE_V1
    );
}

/// Failure paths & crash recovery (Prompt Section 7 & Bab 5):
/// - Real CLI `run-saksi-shadow` failing on look-ahead or conflicting price-version record exits
///   with non-zero status and leaves no partial run/ledger;
/// - A run interrupted after simulation and before commit (and a real CLI process killed before
///   commit) leaves zero run/ledger/snapshot rows, and re-running completes cleanly with 1 run,
///   1 price-version record, complete snapshots, and complete ledger.
#[test]
fn c_cli_failure_exits_nonzero_and_process_killed_before_commit_recovers_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("cli_fail_and_kill.sqlite");
    let store = build_file_store(&db, false);
    drop(store);

    let date_s = synthetic_decision_date().to_string();
    let run_cli = |decision_time: &str| {
        Command::new(bin())
            .args([
                "run-saksi-shadow",
                "--db",
                db.to_str().unwrap(),
                "--start-date",
                &date_s,
                "--end-date",
                &date_s,
                "--decision-time",
                decision_time,
                "--equity-idr",
                EQUITY,
                "--rules-config",
                &config("master_rules.idx_exploratory_p0.toml"),
                "--cost-model-config",
                &config("cost_model.idx_exploratory_v0_2.toml"),
                "--market-profile-config",
                &config("market_profile.idx_equity_v0_1.toml"),
                "--event-gate-config",
                &config("event_gate.idx_exploratory_v0_1.toml"),
                "--team",
                "idx-saksi-test",
            ])
            .output()
            .unwrap()
    };

    // 1. CLI failure (look-ahead decision_time) -> non-zero exit, 0 rows persisted.
    let fail = run_cli("2026-02-01T00:00:00Z");
    assert!(!fail.status.success(), "CLI failure must exit non-zero");
    assert_eq!(
        sqlite_query_lines(&db, "SELECT COUNT(*) FROM saksi_runs"),
        vec!["0"]
    );
    assert_eq!(
        sqlite_query_lines(&db, "SELECT COUNT(*) FROM saksi_evidence_ledger"),
        vec!["0"]
    );

    // 2. Kill child process deterministically BEFORE commit: wait until the child has claimed
    //    its job (`status = 'RUNNING'`), hold a SQLite `BEGIN IMMEDIATE` write lock so the child
    //    finishes simulation and blocks right before persisting the run, send `kill()` (SIGKILL /
    //    TerminateProcess), release the lock, verify ZERO partial run/ledger/snapshot rows, then
    //    re-run cleanly.
    let kill_db = dir.path().join("kill_before_commit.sqlite");
    let kill_store = build_file_store(&kill_db, true);
    drop(kill_store);

    let kill_script = r#"
import sqlite3, subprocess, sys, time
db_path = sys.argv[1]
cmd = sys.argv[2:]
reader = sqlite3.connect(db_path, timeout=0.05)
locker = sqlite3.connect(db_path, isolation_level=None, timeout=5.0)
proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
deadline = time.monotonic() + 10.0
locked = False
while time.monotonic() < deadline:
    if proc.poll() is not None:
        break
    try:
        n = reader.execute("SELECT COUNT(*) FROM jobs WHERE status = 'RUNNING'").fetchone()[0]
    except sqlite3.OperationalError:
        n = 0
    if n >= 1:
        try:
            locker.execute("BEGIN IMMEDIATE")
            locked = True
            break
        except sqlite3.OperationalError:
            pass
    time.sleep(0.002)
if locked:
    time.sleep(0.25)
proc.kill()
proc.wait()
if locked:
    locker.execute("ROLLBACK")
reader.close()
locker.close()
print(f"LOCKED={int(locked)} RC={proc.returncode}")
"#;
    let kill_args = vec![
        "-c".to_string(),
        kill_script.to_string(),
        kill_db.to_str().unwrap().to_string(),
        bin().to_string(),
        "run-saksi-shadow".to_string(),
        "--db".to_string(),
        kill_db.to_str().unwrap().to_string(),
        "--start-date".to_string(),
        date_s.clone(),
        "--end-date".to_string(),
        date_s.clone(),
        "--decision-time".to_string(),
        DECISION_TIME.to_string(),
        "--equity-idr".to_string(),
        EQUITY.to_string(),
        "--rules-config".to_string(),
        config("master_rules.idx_exploratory_p0.toml"),
        "--cost-model-config".to_string(),
        config("cost_model.idx_exploratory_v0_2.toml"),
        "--market-profile-config".to_string(),
        config("market_profile.idx_equity_v0_1.toml"),
        "--event-gate-config".to_string(),
        config("event_gate.idx_exploratory_v0_1.toml"),
        "--team".to_string(),
        "idx-saksi-test".to_string(),
    ];
    let kill_out = ["python3", "python"]
        .iter()
        .find_map(|exe| Command::new(exe).args(&kill_args).output().ok())
        .expect("python3/python must be available");
    assert!(
        kill_out.status.success(),
        "kill harness failed: {}",
        String::from_utf8_lossy(&kill_out.stderr)
    );
    let kill_stdout = String::from_utf8_lossy(&kill_out.stdout);
    let runs_n: usize = sqlite_query_lines(&kill_db, "SELECT COUNT(*) FROM saksi_runs")[0]
        .parse()
        .unwrap();
    let pv_n: usize = sqlite_query_lines(&kill_db, "SELECT COUNT(*) FROM saksi_run_price_versions")
        [0]
    .parse()
    .unwrap();
    let snap_n: usize = sqlite_query_lines(
        &kill_db,
        "SELECT COUNT(*) FROM saksi_decision_price_snapshots",
    )[0]
    .parse()
    .unwrap();
    let ledger_n: usize =
        sqlite_query_lines(&kill_db, "SELECT COUNT(*) FROM saksi_evidence_ledger")[0]
            .parse()
            .unwrap();
    if kill_stdout.contains("LOCKED=1") {
        assert_eq!(
            (runs_n, pv_n, snap_n, ledger_n),
            (0, 0, 0, 0),
            "process killed while blocked before commit must leave 0 rows: {kill_stdout}"
        );
    } else {
        assert!(
            (runs_n == 0 && pv_n == 0 && snap_n == 0 && ledger_n == 0)
                || (runs_n == 1 && pv_n == 1 && snap_n == 3 && ledger_n == 6),
            "SIGKILL must leave either 0 rows or 1 complete atomic run, got ({runs_n},{pv_n},{snap_n},{ledger_n}): {kill_stdout}"
        );
    }

    // Re-running on `kill_db` always succeeds cleanly with exact 1 run, 1 price_version, 3 snapshots, 6 ledger rows!
    let ok = Command::new(bin())
        .args([
            "run-saksi-shadow",
            "--db",
            kill_db.to_str().unwrap(),
            "--start-date",
            &date_s,
            "--end-date",
            &date_s,
            "--decision-time",
            DECISION_TIME,
            "--equity-idr",
            EQUITY,
            "--rules-config",
            &config("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-saksi-test",
        ])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "rerun after SIGKILL must succeed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(
        sqlite_query_lines(&kill_db, "SELECT COUNT(*) FROM saksi_runs"),
        vec!["1"]
    );
    assert_eq!(
        sqlite_query_lines(&kill_db, "SELECT COUNT(*) FROM saksi_run_price_versions"),
        vec!["1"]
    );
    assert_eq!(
        sqlite_query_lines(
            &kill_db,
            "SELECT COUNT(*) FROM saksi_decision_price_snapshots"
        ),
        vec!["3"]
    );
    assert_eq!(
        sqlite_query_lines(&kill_db, "SELECT COUNT(*) FROM saksi_evidence_ledger"),
        vec!["6"]
    );

    // 3. Real CLI run on `db` succeeds, then attempting a conflicting price version row rejects
    //    via CLI with non-zero exit code!
    let first_ok = run_cli(DECISION_TIME);
    assert!(
        first_ok.status.success(),
        "first CLI run must succeed: {}",
        String::from_utf8_lossy(&first_ok.stderr)
    );
    let out_val: Value = serde_json::from_slice(&first_ok.stdout).unwrap();
    let run_id = out_val["saksi_report"]["manifest"]["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    let store_check = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(
        store_check.audit_saksi_ledger_integrity(&run_id).unwrap(),
        (6, 0)
    );
    assert!(store_check.load_saksi_run_for_evidence(&run_id).is_ok());

    // Simulate a conflicting price_version record in DB for that run_id (by checking directly
    // via a fresh store with an already-stored different hash) -> CLI must exit non-zero.
    let conflict_db = dir.path().join("cli_conflict.sqlite");
    drop(build_file_store(&conflict_db, false));
    sqlite_exec(
        &conflict_db,
        &format!(
            "ATTACH DATABASE '{}' AS src;
             INSERT INTO evaluated_research_records SELECT * FROM src.evaluated_research_records;
             INSERT INTO research_decision_records SELECT * FROM src.research_decision_records;
             INSERT INTO saksi_runs SELECT * FROM src.saksi_runs;
             INSERT INTO saksi_evidence_ledger SELECT * FROM src.saksi_evidence_ledger;
             INSERT INTO saksi_run_price_versions
                 (run_id, price_version_rule, decision_bars_sha256, simulation_bars_sha256, recorded_at)
             SELECT run_id, price_version_rule, 'tampered_hash', simulation_bars_sha256, recorded_at
             FROM src.saksi_run_price_versions;
             INSERT INTO saksi_decision_price_snapshots SELECT * FROM src.saksi_decision_price_snapshots;
             DETACH DATABASE src;",
            db.display()
        ),
    );
    let conflict_cli = Command::new(bin())
        .args([
            "run-saksi-shadow",
            "--db",
            conflict_db.to_str().unwrap(),
            "--start-date",
            &date_s,
            "--end-date",
            &date_s,
            "--decision-time",
            DECISION_TIME,
            "--equity-idr",
            EQUITY,
            "--rules-config",
            &config("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-saksi-test",
        ])
        .output()
        .unwrap();
    assert!(
        !conflict_cli.status.success(),
        "CLI must exit non-zero when conflicting price version record exists (M10)"
    );
}

/// Kriteria 7 over several decision dates: with bars corrected before some of those decisions,
/// every stored decision equals what `load_daily_bars_as_of` per date produced on `b95fa47`.
#[test]
fn c7_multi_date_decisions_with_corrections_match_pre_change_code() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("c7_multi.sqlite");
    let mut store = build_file_store(&db, true);
    let start = synthetic_decision_date();
    let end = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
    let bars = store
        .load_daily_bars_by_source("idx_equity_eod_professional")
        .unwrap();
    // Received one hour after each bar closed and one hour before that date's decision.
    for (i, mut bar) in bars
        .into_iter()
        .filter(|b| b.trade_date >= start && b.trade_date <= end)
        .enumerate()
    {
        bar.close += dec!(25);
        let received_at = format!("{}T10:00:00Z", bar.trade_date);
        inject_bar_correction(&mut store, &format!("early-{i}"), bar, &received_at);
    }
    let params = RunSaksiShadowParams {
        start_date: start.to_string(),
        end_date: end.to_string(),
        decision_time: Some(format!("{end}T11:00:00Z")),
        equity_idr: EQUITY.to_string(),
        horizon_bars: 10,
        rules_config: config("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config("event_gate.idx_exploratory_v0_1.toml"),
    };
    run_cli_research_job(
        JobType::RunSaksiShadow,
        serde_json::to_value(params).unwrap(),
        vec!["db:test".to_string()],
        "idx-saksi-test",
        &mut store,
        &FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap()),
    )
    .unwrap();
    drop(store);
    let decisions = sqlite_query_lines(
        &db,
        "SELECT signal_id, payload_hash_sha256 FROM research_decision_records ORDER BY 1, 2",
    );
    assert_eq!(
        (
            decisions.len(),
            sha256_hex_bytes(decisions.join("\n").as_bytes()).as_str()
        ),
        (
            14,
            "7a8b2276d832464bb2ce375007660c038fd4acd5fc52b42b65cbf4fd883c4b41"
        )
    );
}
