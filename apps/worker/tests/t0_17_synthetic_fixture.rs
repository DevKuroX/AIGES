//! T0-17 (G-18): synthetic fixture end-to-end test that always runs without any
//! provider data.
//!
//! Flow: synthetic adapter -> ingestion -> SQLite round-trip -> research -> risk ->
//! event -> SAKSI -> evidence ledger -> reproducibility digest computed twice.
//!
//! The fixture must contain at least one TP fill, one SL hit, one unfilled entry,
//! one non-FRESH bar, and one zero-trade bar, and must carry a clear synthetic
//! `DataOriginClass` on every provenance/SAKSI surface.

use std::collections::BTreeMap;

use aiges_data::{
    synthetic_decision_date, HistoricalRequest, IngestionBatch, SyntheticMarketDataAdapter,
    DEFAULT_SYNTHETIC_SEED, SYNTHETIC_SOURCE_PRODUCT, SYNTHETIC_TICKER_INVALID,
    SYNTHETIC_TICKER_NON_FRESH, SYNTHETIC_TICKER_STOP_LOSS, SYNTHETIC_TICKER_TAKE_PROFIT,
    SYNTHETIC_TICKER_UNFILLED, SYNTHETIC_TICKER_ZERO_TRADE,
};
use aiges_domain::{
    config_sha256, utc_from_text, DailyBar, DataOriginClass, DataQuality, Decimal,
    EvaluatedResearchRecord, MarketProfileDerivation, MarketProfileSpec, ObservationKind,
    QuarantineReason, ResearchDecision, RiskDecision, SaksiCohort, SaksiOutcome,
};
use aiges_research::{
    build_market_context, derive_market_profile, evaluate_strategy, ResearchContext,
    BASELINE_PATTERN_ID,
};
use aiges_risk_event::{combine_decisions, evaluate_event_gate, evaluate_risk, PortfolioState};
use aiges_saksi_stats::{run_saksi_simulation, SaksiRunOutput};
use aiges_storage::{SaksiPersistOutcome, SqliteMarketStore, StorageReadbackSummary};
use aiges_worker::fetch_for_research_saksi;
use chrono::Duration;
use rust_decimal_macros::dec;

const RULES_TOML: &str = include_str!("../../../config/master_rules.idx_exploratory_p0.toml");
const COST_TOML: &str = include_str!("../../../config/cost_model.idx_exploratory_v0_2.toml");
const PROFILE_TOML: &str = include_str!("../../../config/market_profile.idx_equity_v0_1.toml");

const INGESTION_RUN1: &str = "2026-12-15T10:00:00Z";
const INGESTION_RUN2: &str = "2026-12-15T12:00:00Z";
const DECISION_TIME: &str = "2026-12-18T00:00:00Z";
const SAKSI_RUN1: &str = "2026-12-16T00:00:00Z";
const SAKSI_RUN2: &str = "2026-12-16T08:00:00Z";

struct FullRun {
    batch: IngestionBatch,
    readback: StorageReadbackSummary,
    derivations: Vec<MarketProfileDerivation>,
    records: Vec<EvaluatedResearchRecord>,
    sim: SaksiRunOutput,
    sim_replay_digest: String,
    replay_persist_outcome: SaksiPersistOutcome,
    ledger_integrity: (usize, usize),
}

fn synthetic_request(received_at: &str) -> HistoricalRequest {
    HistoricalRequest {
        source: "synthetic_fixture".to_string(),
        origin_class: DataOriginClass::SyntheticFixture,
        received_at: utc_from_text(received_at).unwrap(),
    }
}

fn run_full_pipeline(seed: u64, ingestion_received_at: &str) -> FullRun {
    let decision_date = synthetic_decision_date();
    let decision_time = utc_from_text(DECISION_TIME).unwrap();
    let recorded_at = utc_from_text(DECISION_TIME).unwrap();

    // 1. Adapter -> consumer capability gate -> ingestion.
    let adapter = SyntheticMarketDataAdapter::new(seed);
    let batch = fetch_for_research_saksi(&adapter, &synthetic_request(ingestion_received_at))
        .expect("synthetic fixture must pass the worker capability gate");

    // 2. SQLite persistence + round-trip.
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
    let readback = store.readback_summary().unwrap();

    let stored_bars: Vec<DailyBar> = store
        .load_daily_bars_by_source(SYNTHETIC_SOURCE_PRODUCT)
        .unwrap();
    let stored_index = store.load_index_bars_by_name("Composite Index").unwrap();
    let corporate_actions = store.load_corporate_actions().unwrap();
    let calendars = store.load_venue_calendars().unwrap();
    let listing_venues = store.load_listing_venues().unwrap();

    // 3. Research -> Risk -> Event from stored (round-tripped) data only.
    let ctx = build_market_context(decision_date, decision_time, &stored_index, &stored_bars);
    let rules = aiges_domain::load_master_rules_from_str(RULES_TOML).unwrap();
    let cost = aiges_domain::load_cost_model_from_str(COST_TOML).unwrap();
    let event_config = aiges_domain::load_event_gate_config_from_str(include_str!(
        "../../../config/event_gate.idx_exploratory_v0_1.toml"
    ))
    .unwrap();
    let profile_spec: MarketProfileSpec =
        aiges_domain::load_market_profile_spec_from_str(PROFILE_TOML).unwrap();
    let portfolio = PortfolioState::empty(dec!(100_000_000));

    let mut by_listing: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
    for bar in &stored_bars {
        by_listing
            .entry(bar.listing_id.as_str().to_string())
            .or_default()
            .push(bar.clone());
    }

    let mut derivations = Vec::new();
    let mut records = Vec::new();
    for bars in by_listing.values() {
        let decision_bar = bars
            .iter()
            .find(|b| b.trade_date == decision_date)
            .expect("every synthetic listing must have a decision-date bar");
        let isin = bars.iter().find_map(|b| b.isin.clone());
        let derivation = derive_market_profile(
            &profile_spec,
            decision_bar.listing_id.clone(),
            decision_bar.symbol.clone(),
            isin.clone(),
            bars,
            decision_date,
            decision_time,
            false,
            recorded_at,
        );
        let research = evaluate_strategy(
            BASELINE_PATTERN_ID,
            &ResearchContext {
                ticker: &decision_bar.symbol,
                isin: isin.as_ref(),
                board: &decision_bar.segment,
                bars_all: bars,
                decision_date,
                profile: &derivation.profile,
                derived: &derivation.derived,
                market_context: &ctx,
            },
        )
        .unwrap();
        let risk = evaluate_risk(&research, &derivation.profile, &rules, &cost, &portfolio);
        let clock = aiges_risk_event::evaluate_market_clock(
            &decision_bar.listing_id,
            listing_venues.get(&decision_bar.listing_id),
            decision_date,
            decision_time,
            &calendars,
        );
        let event = evaluate_event_gate(
            decision_date,
            decision_time,
            Some(decision_bar),
            &derivation.profile,
            &corporate_actions,
            &clock,
            &event_config,
        );
        let rec = combine_decisions(research, risk, event);
        if rec.research.research_decision != ResearchDecision::SignalCandidate {
            assert!(rec.research.candidate.is_none());
            assert!(!rec.eligible_for_saksi_primary);
            assert!(!rec.counterfactual_eligible);
        } else {
            assert!(rec.research.candidate.is_some());
            assert!(rec.eligible_for_saksi_primary ^ rec.counterfactual_eligible);
        }
        derivations.push(derivation);
        records.push(rec);
    }

    let decision_ids = store
        .persist_research_evaluation(&derivations, &records)
        .unwrap();
    assert_eq!(
        store.count_evaluated_research_records().unwrap(),
        records.len()
    );

    // 4. SAKSI shadow simulation over stored bars, run twice at different wall-clock
    //    timestamps to prove golden replay determinism.
    let mut bars_by_listing: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
    for bar in &stored_bars {
        bars_by_listing
            .entry(bar.listing_id.as_str().to_string())
            .or_default()
            .push(bar.clone());
    }
    let mut profiles_by_listing = BTreeMap::new();
    for d in &derivations {
        profiles_by_listing.insert(d.profile.listing_id.as_str().to_string(), d.profile.clone());
    }

    let sim = run_saksi_simulation(
        &records,
        &bars_by_listing,
        &profiles_by_listing,
        &rules,
        &cost,
        dec!(100_000_000),
        DataOriginClass::SyntheticFixture,
        10,
        utc_from_text(SAKSI_RUN1).unwrap(),
    )
    .unwrap();
    let sim_replay = run_saksi_simulation(
        &records,
        &bars_by_listing,
        &profiles_by_listing,
        &rules,
        &cost,
        dec!(100_000_000),
        DataOriginClass::SyntheticFixture,
        10,
        utc_from_text(SAKSI_RUN2).unwrap(),
    )
    .unwrap();

    assert_eq!(
        store
            .persist_saksi_run(&sim.report, &sim.results, &decision_ids)
            .unwrap(),
        SaksiPersistOutcome::Inserted
    );
    let replay_persist_outcome = store
        .persist_saksi_run(&sim_replay.report, &sim_replay.results, &decision_ids)
        .unwrap();
    let ledger_integrity = store
        .audit_saksi_ledger_integrity(&sim.report.manifest.run_id)
        .unwrap();

    FullRun {
        batch,
        readback,
        derivations,
        records,
        sim,
        sim_replay_digest: sim_replay.report.golden_replay_digest_sha256,
        replay_persist_outcome,
        ledger_integrity,
    }
}

#[test]
fn synthetic_fixture_end_to_end_always_runs_without_provider_data() {
    let run = run_full_pipeline(DEFAULT_SYNTHETIC_SEED, INGESTION_RUN1);
    let decision_date = synthetic_decision_date();

    // --- Ingestion provenance and fixture content ---
    assert_eq!(
        run.batch.provenance.origin_class,
        DataOriginClass::SyntheticFixture
    );
    assert!(run
        .batch
        .artifacts
        .iter()
        .all(|a| a.origin_class == DataOriginClass::SyntheticFixture));
    assert_eq!(run.batch.provenance.canonical_digest_sha256.len(), 64);
    assert_eq!(
        run.batch.report.canonical_digest_sha256,
        run.batch.provenance.canonical_digest_sha256
    );
    assert_eq!(run.batch.observations.len(), run.batch.daily_bars.len());
    assert!(run
        .batch
        .observations
        .iter()
        .all(|o| matches!(o.kind, ObservationKind::Bar(_))));

    // Fixture must contain one non-FRESH bar and one zero-trade bar.
    assert!(run.batch.daily_bars.iter().any(|b| {
        b.symbol.as_str() == SYNTHETIC_TICKER_NON_FRESH
            && b.trade_date == decision_date
            && b.data_quality == DataQuality::Stale
    }));
    let zero_trade = run
        .batch
        .daily_bars
        .iter()
        .find(|b| b.symbol.as_str() == SYNTHETIC_TICKER_ZERO_TRADE && b.trade_date == decision_date)
        .expect("zero-trade bar must exist");
    assert!(zero_trade.is_unverified_zero_trade());
    assert_eq!(zero_trade.high, Some(Decimal::ZERO));
    assert_eq!(zero_trade.low, Some(Decimal::ZERO));
    assert_eq!(zero_trade.volume, Some(0));
    assert_eq!(zero_trade.frequency, Some(0));
    assert_eq!(run.batch.report.daily_bars_unverified_zero_trade, 1);

    // Invalid OHLC row is quarantined fail-closed.
    assert!(run.batch.quarantine.iter().any(|q| {
        q.reason == QuarantineReason::OhlcInvariantViolation
            && q.symbol.as_deref() == Some(SYNTHETIC_TICKER_INVALID)
    }));
    assert!(!run
        .batch
        .daily_bars
        .iter()
        .any(|b| b.symbol.as_str() == SYNTHETIC_TICKER_INVALID));

    // --- Storage round-trip ---
    assert_eq!(run.readback.raw_artifacts, 1);
    assert_eq!(run.readback.ingestion_runs, 1);
    assert_eq!(run.readback.daily_bars_total, run.batch.daily_bars.len());
    assert_eq!(run.readback.index_bars_total, run.batch.index_bars.len());
    assert_eq!(run.readback.instruments_total, run.batch.instruments.len());
    assert_eq!(run.readback.quarantine_total, run.batch.quarantine.len());
    assert_eq!(run.readback.db_canonical_digest_sha256.len(), 64);

    let stored_bars: Vec<DailyBar> = {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        store
            .persist_ingestion(
                &run.batch.provenance,
                &run.batch.artifacts,
                &run.batch.instruments,
                &run.batch.daily_bars,
                &run.batch.index_bars,
                &run.batch.corporate_actions,
                &run.batch.trading_states,
                &run.batch.quarantine,
            )
            .unwrap();
        let tickers = store.query_tickers_by_isin("ZZ0000000004").unwrap();
        assert!(tickers
            .iter()
            .any(|(t, _, _)| t == SYNTHETIC_TICKER_TAKE_PROFIT));
        store
            .load_daily_bars_by_source(SYNTHETIC_SOURCE_PRODUCT)
            .unwrap()
    };
    assert!(stored_bars.iter().any(|b| {
        b.symbol.as_str() == SYNTHETIC_TICKER_NON_FRESH && b.data_quality == DataQuality::Stale
    }));
    assert!(stored_bars.iter().any(|b| {
        b.symbol.as_str() == SYNTHETIC_TICKER_ZERO_TRADE
            && b.is_unverified_zero_trade()
            && b.high == Some(Decimal::ZERO)
            && b.low == Some(Decimal::ZERO)
            && b.volume == Some(0)
    }));

    // --- Research / Risk / Event outcomes ---
    let by_symbol: BTreeMap<&str, &EvaluatedResearchRecord> = run
        .records
        .iter()
        .map(|r| (r.research.symbol.as_str(), r))
        .collect();
    for ticker in [
        SYNTHETIC_TICKER_TAKE_PROFIT,
        SYNTHETIC_TICKER_STOP_LOSS,
        SYNTHETIC_TICKER_UNFILLED,
    ] {
        let rec = by_symbol
            .get(ticker)
            .unwrap_or_else(|| panic!("missing record for {ticker}"));
        assert_eq!(
            rec.research.research_decision,
            ResearchDecision::SignalCandidate,
            "{ticker} must be a SIGNAL_CANDIDATE"
        );
        assert!(matches!(
            rec.risk.risk_decision,
            RiskDecision::Allow | RiskDecision::Reduce
        ));
        assert!(rec.eligible_for_saksi_primary);
        assert!(rec.research.candidate.is_some());
    }

    let non_fresh = by_symbol.get(SYNTHETIC_TICKER_NON_FRESH).unwrap();
    assert_eq!(
        non_fresh.research.research_decision,
        ResearchDecision::AbstainInsufficientData
    );
    let non_fresh_reason = non_fresh.research.abstain_reason.as_deref().unwrap_or("");
    assert!(
        non_fresh_reason.contains("not FRESH") && non_fresh_reason.contains("STALE"),
        "unexpected non-FRESH reason: {non_fresh_reason}"
    );
    assert!(non_fresh.research.candidate.is_none());
    assert!(!non_fresh.eligible_for_saksi_primary);

    let zero = by_symbol.get(SYNTHETIC_TICKER_ZERO_TRADE).unwrap();
    assert_eq!(
        zero.research.research_decision,
        ResearchDecision::AbstainInsufficientData
    );
    assert!(zero
        .research
        .abstain_reason
        .as_deref()
        .unwrap_or("")
        .contains("unverified suspension"));
    assert!(zero.research.candidate.is_none());

    // --- SAKSI outcomes: one TP fill, one SL hit, one unfilled ---
    let quality_results: Vec<_> = run
        .sim
        .results
        .iter()
        .filter(|r| r.cohort == SaksiCohort::PrimarySignalQuality)
        .collect();
    let outcome_of = |ticker: &str| -> Option<SaksiOutcome> {
        quality_results
            .iter()
            .find(|r| r.symbol.as_str() == ticker)
            .map(|r| r.outcome)
    };
    assert_eq!(
        outcome_of(SYNTHETIC_TICKER_TAKE_PROFIT),
        Some(SaksiOutcome::TakeProfitHit)
    );
    assert_eq!(
        outcome_of(SYNTHETIC_TICKER_STOP_LOSS),
        Some(SaksiOutcome::StopLossHit)
    );
    assert_eq!(
        outcome_of(SYNTHETIC_TICKER_UNFILLED),
        Some(SaksiOutcome::UnfilledExpired)
    );
    assert!(quality_results
        .iter()
        .all(|r| r.symbol.as_str() != SYNTHETIC_TICKER_NON_FRESH
            && r.symbol.as_str() != SYNTHETIC_TICKER_ZERO_TRADE));
    assert!(quality_results.iter().all(|r| {
        !r.pre_signal_snapshot.recorder_pre_signal_available
            && r.pre_signal_snapshot.evidence_limitation.is_some()
            && r.pre_signal_snapshot.data_freshness == "historical_eod_close:synthetic_fixture"
    }));

    let tp = quality_results
        .iter()
        .find(|r| r.symbol.as_str() == SYNTHETIC_TICKER_TAKE_PROFIT)
        .unwrap();
    let sl = quality_results
        .iter()
        .find(|r| r.symbol.as_str() == SYNTHETIC_TICKER_STOP_LOSS)
        .unwrap();
    let uf = quality_results
        .iter()
        .find(|r| r.symbol.as_str() == SYNTHETIC_TICKER_UNFILLED)
        .unwrap();
    let fill_day = decision_date + Duration::days(3); // Monday 2026-03-02
    let exit_day = decision_date + Duration::days(4); // Tuesday 2026-03-03
    assert_eq!(tp.fill_date, Some(fill_day));
    assert_eq!(tp.exit_date, Some(exit_day));
    assert_eq!(sl.fill_date, Some(fill_day));
    assert_eq!(sl.exit_date, Some(exit_day));
    assert_eq!(uf.fill_date, None);
    assert_eq!(uf.outcome, SaksiOutcome::UnfilledExpired);

    // SAKSI manifest carries synthetic origin and config hashes.
    assert_eq!(
        run.sim.report.manifest.data_origin_class,
        DataOriginClass::SyntheticFixture
    );
    assert_eq!(
        run.sim.report.manifest.rules_sha256,
        config_sha256(RULES_TOML)
    );
    assert_eq!(
        run.sim.report.manifest.cost_model_sha256,
        config_sha256(COST_TOML)
    );
    assert_eq!(
        run.sim.report.manifest.run_id,
        format!(
            "saksi-{}",
            &run.sim.report.golden_replay_digest_sha256[..16]
        )
    );
    assert_eq!(
        run.sim.report.golden_replay_digest_sha256, run.sim_replay_digest,
        "SAKSI golden replay digest must be deterministic across wall-clock timestamps"
    );
    assert_eq!(
        run.replay_persist_outcome,
        SaksiPersistOutcome::DuplicateIdentical
    );
    assert_eq!(
        run.ledger_integrity,
        (run.sim.results.len(), 0),
        "Evidence Ledger must contain every result and zero orphans"
    );

    // --- Reproducibility: full pipeline twice with different received_at ---
    let replay = run_full_pipeline(DEFAULT_SYNTHETIC_SEED, INGESTION_RUN2);
    assert_eq!(
        run.batch.provenance.canonical_digest_sha256,
        replay.batch.provenance.canonical_digest_sha256,
        "ingestion canonical digest must be identical across runs"
    );
    assert_eq!(run.batch.provenance.run_id, replay.batch.provenance.run_id);
    assert_eq!(
        run.batch.artifacts[0].sha256_hex, replay.batch.artifacts[0].sha256_hex,
        "synthetic raw artifact bytes must be deterministic"
    );
    assert_eq!(
        run.readback, replay.readback,
        "SQLite readback summary and DB canonical digest must match identically"
    );
    assert_eq!(run.derivations, replay.derivations);
    assert_eq!(run.records, replay.records);
    assert_eq!(
        run.sim.report.golden_replay_digest_sha256,
        replay.sim.report.golden_replay_digest_sha256
    );
    assert_eq!(run.sim.results, replay.sim.results);
}
