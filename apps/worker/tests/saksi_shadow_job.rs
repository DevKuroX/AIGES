//! AUD-P0-SAKSI-10: the real `run_saksi_shadow` job on the synthetic fixture. Nothing of the
//! research -> risk -> event -> SAKSI -> ledger pipeline is rebuilt here.

use aiges_data::{
    synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, BEI_VENUE,
    DEFAULT_SYNTHETIC_SEED, SYNTHETIC_TICKER_STOP_LOSS,
};
use aiges_domain::{
    utc_from_text, Availability, DailyBar, DataOriginClass, FixedClock, JobType, MarketClass,
    TeamLifecycle, TeamPermission, TeamRecord, TeamRole, VenueCalendar, VenueCalendarDay,
    VenueCalendarSession,
};
use aiges_storage::SqliteMarketStore;
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::runner::{run_cli_research_job, RunSaksiShadowParams};
use chrono::{Duration, NaiveDate};
use rust_decimal_macros::dec;
use serde_json::Value;

const DECISION_TIME: &str = "2026-12-18T00:00:00Z";
const EQUITY: &str = "100000000";

fn config(name: &str) -> String {
    format!("{}/../../config/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Fixture stored under the only source product the job reads.
fn store_with(edit: impl Fn(&mut DailyBar)) -> SqliteMarketStore {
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
        edit(bar);
    }
    let mut store = SqliteMarketStore::open_in_memory().unwrap();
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
        .register_team(&team, "test:saksi_shadow", "register active team for SAKSI")
        .unwrap();
    store
}

fn store() -> SqliteMarketStore {
    store_with(|_| {})
}

fn run(
    store: &mut SqliteMarketStore,
    start: NaiveDate,
    decision_time: Option<&str>,
    equity: &str,
) -> Result<Value, String> {
    let params = RunSaksiShadowParams {
        start_date: start.to_string(),
        end_date: synthetic_decision_date().to_string(),
        decision_time: decision_time.map(str::to_string),
        equity_idr: equity.to_string(),
        horizon_bars: 10,
        rules_config: config("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config("event_gate.idx_exploratory_v0_1.toml"),
    };
    run_cli_research_job(
        JobType::RunSaksiShadow,
        serde_json::to_value(params).unwrap(),
        vec!["db:memory".to_string()],
        "idx-saksi-test",
        store,
        &FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap()),
    )
    .map(|out| serde_json::from_str(&out.output_json).unwrap())
}

fn run_decision_date(store: &mut SqliteMarketStore, equity: &str) -> Value {
    run(
        store,
        synthetic_decision_date(),
        Some(DECISION_TIME),
        equity,
    )
    .unwrap()
}

/// `[candidates, filled, tp, sl, unfilled]` of one cohort.
fn counts(output: &Value, cohort: &str) -> [u64; 5] {
    let c = &output["saksi_report"][cohort];
    [
        "candidates_total",
        "filled_trades",
        "tp_hits",
        "sl_hits",
        "unfilled_expired",
    ]
    .map(|key| c[key].as_u64().unwrap())
}

fn run_id(output: &Value) -> String {
    let id = output["saksi_report"]["manifest"]["run_id"].as_str();
    id.unwrap().to_string()
}

#[test]
fn job_fills_take_profit_stop_loss_and_unfilled_and_writes_the_ledger() {
    let mut store = store();
    let out = run_decision_date(&mut store, EQUITY);

    assert_eq!(
        counts(&out, "primary_signal_quality_cohort"),
        [3, 2, 1, 1, 1]
    );
    // Each order needs 5 lots * 100 * 36_400 = 18.2M of the 30M account margin cap, so only
    // the first (take-profit) order fits while it is still pending.
    assert_eq!(
        counts(&out, "primary_portfolio_constrained_cohort"),
        [3, 1, 1, 0, 0]
    );
    assert_eq!(out["tier2_breakdown"]["margin_cap"], 2);
    assert_eq!(counts(&out, "counterfactual_risk_rejected")[0], 0);
    assert_eq!(counts(&out, "counterfactual_event_lockout")[0], 0);

    // Three candidates in two primary cohorts; read back from the store, not the report.
    assert_eq!(
        store.audit_saksi_ledger_integrity(&run_id(&out)).unwrap(),
        (6, 0)
    );
    assert_eq!(out["evidence_ledger_rows_persisted"], 6);
    assert_eq!(out["golden_replay_exact_match"], true);
}

#[test]
fn job_keeps_risk_rejected_candidates_out_of_the_primary_cohorts() {
    let mut store = store();
    let out = run_decision_date(&mut store, "1000000");
    assert_eq!(counts(&out, "primary_signal_quality_cohort")[0], 0);
    assert_eq!(counts(&out, "primary_portfolio_constrained_cohort")[0], 0);
    assert_eq!(
        counts(&out, "counterfactual_risk_rejected"),
        [3, 2, 1, 1, 1]
    );
    assert_eq!(
        store.audit_saksi_ledger_integrity(&run_id(&out)).unwrap(),
        (3, 0)
    );
}

#[test]
fn job_keeps_event_lockout_candidates_out_of_the_primary_cohorts() {
    // A 100% day move on the stop-loss ticker is an unscheduled shock.
    let mut store = store_with(|bar| {
        if bar.symbol.as_str() == SYNTHETIC_TICKER_STOP_LOSS
            && bar.trade_date == synthetic_decision_date()
        {
            bar.prev_close = Some(bar.close / dec!(2));
        }
    });
    let out = run_decision_date(&mut store, EQUITY);
    assert_eq!(
        counts(&out, "primary_signal_quality_cohort"),
        [2, 1, 1, 0, 1]
    );
    assert_eq!(counts(&out, "primary_portfolio_constrained_cohort")[0], 2);
    assert_eq!(
        counts(&out, "counterfactual_event_lockout"),
        [1, 1, 0, 1, 0]
    );
    assert_eq!(
        store.audit_saksi_ledger_integrity(&run_id(&out)).unwrap(),
        (5, 0)
    );
}

#[test]
fn wider_window_is_a_new_run_and_an_identical_rerun_is_idempotent() {
    let mut store = store();
    let first = run_id(&run_decision_date(&mut store, EQUITY));
    assert_eq!(first, run_id(&run_decision_date(&mut store, EQUITY)));
    let start = synthetic_decision_date() - Duration::days(4);
    let wider = run(&mut store, start, Some(DECISION_TIME), EQUITY).unwrap();
    assert_ne!(first, run_id(&wider));
    assert_eq!(
        store.audit_saksi_ledger_integrity(&first).unwrap(),
        (6, 0),
        "rows of the first run stay as written"
    );
}

#[test]
fn explicit_decision_time_before_the_decision_bar_fails_the_job() {
    let mut store = store();
    let date = synthetic_decision_date();
    let err = run(&mut store, date, Some("2026-02-01T00:00:00Z"), EQUITY).unwrap_err();
    assert!(err.contains("look-ahead"), "{err}");
    assert_eq!(store.count_evaluated_research_records().unwrap(), 0);
}

/// Every date of a range is decided at its own time: an explicit value equal to the session
/// close of the last date gives the same run as deriving each close from the calendar.
#[test]
fn explicit_decision_time_moves_with_each_date_of_the_range() {
    let end = synthetic_decision_date();
    let start = end - Duration::days(4);
    let mut store = store();
    let venue_id = store
        .load_listing_venues()
        .unwrap()
        .values()
        .next()
        .cloned()
        .unwrap();
    let days = start.iter_days().take_while(|d| *d <= end);
    store
        .persist_venue_calendar(&VenueCalendar {
            calendar_id: "cal-test-sessions".to_string(),
            venue_id,
            calendar_version: "test-v1".to_string(),
            source: "test".to_string(),
            source_status: "verified_test".to_string(),
            valid_from: start,
            valid_to: end,
            recorded_at: utc_from_text("2026-01-01T00:00:00Z").unwrap(),
            days: days
                .map(|calendar_date| VenueCalendarDay {
                    calendar_date,
                    availability: Availability::Open,
                    note: None,
                    sessions: vec![VenueCalendarSession {
                        sequence: 1,
                        open_time_local: "09:00".to_string(),
                        close_time_local: "15:00".to_string(),
                        timezone: "Asia/Jakarta".to_string(),
                    }],
                })
                .collect(),
        })
        .unwrap();
    let derived = run(&mut store, start, None, EQUITY).unwrap();
    let close = format!("{end}T08:00:00Z");
    let explicit = run(&mut store, start, Some(&close), EQUITY).unwrap();
    assert_eq!(run_id(&derived), run_id(&explicit));

    let too_early = format!("{end}T07:59:59Z");
    assert!(run(&mut store, start, Some(&too_early), EQUITY).is_err());
}

/// AUD-P0-STORAGE-01: a second run with other equity must not change the decisions the first
/// ledger was built from.
#[test]
fn second_run_with_other_equity_keeps_the_decisions_of_the_first_ledger() {
    let mut store = store();
    let first = run_id(&run_decision_date(&mut store, EQUITY));
    let second = run_id(&run_decision_date(&mut store, "1000000"));
    let decision = |out: &Value, run: &str, cohort: &str| {
        let signal = out["sample_filled_trades"][0]["signal_id"]
            .as_str()
            .unwrap();
        store
            .load_ledger_decision(run, signal, cohort)
            .unwrap()
            .unwrap()
    };
    let mut again = self::store();
    let out = run_decision_date(&mut again, EQUITY);
    let allowed = decision(&out, &first, "primary_signal_quality");
    assert_eq!(allowed.risk.equity_idr, dec!(100000000));
    assert!(allowed.eligible_for_saksi_primary);
    let rejected = decision(&out, &second, "counterfactual_risk_rejected");
    assert_eq!(rejected.risk.equity_idr, dec!(1000000));
    assert!(!rejected.eligible_for_saksi_primary);
}

/// AUD-P0-STORAGE-04/10: decisions read the bars known at their own decision time, so a
/// provider correction received later changes no decision.
#[test]
fn correction_received_after_the_decision_does_not_change_the_decision() {
    let decisions = |correction_received_at: Option<&str>| {
        let mut store = store();
        if let Some(received_at) = correction_received_at {
            let mut bars = store
                .load_daily_bars_by_source("idx_equity_eod_professional")
                .unwrap();
            bars.retain(|b| b.trade_date == synthetic_decision_date());
            for bar in &mut bars {
                bar.close += dec!(1);
                bar.timestamps.received_at = utc_from_text(received_at).unwrap();
                bar.timestamps.recorded_at = None;
            }
            assert!(!bars.is_empty());
            let run = aiges_domain::ProvenanceRecord {
                run_id: "correction".to_string(),
                pipeline_version: "test".to_string(),
                origin_class: DataOriginClass::SyntheticFixture,
                started_at: utc_from_text(received_at).unwrap(),
                artifact_count: 0,
                canonical_digest_sha256: String::new(),
                explicit_limitations: vec![],
            };
            store
                .persist_ingestion(&run, &[], &[], &bars, &[], &[], &[], &[])
                .unwrap();
        }
        let out = run_decision_date(&mut store, EQUITY);
        let id = run_id(&out);
        let signal = out["sample_filled_trades"][0]["signal_id"]
            .as_str()
            .unwrap();
        store
            .load_ledger_decision(&id, signal, "primary_signal_quality")
            .unwrap()
            .unwrap()
    };
    let original = decisions(None);
    // DECISION_TIME is 2026-12-18T00:00:00Z.
    assert_eq!(decisions(Some("2026-12-18T00:00:01Z")), original);
    assert_ne!(decisions(Some("2026-12-17T23:59:59Z")), original);
}
