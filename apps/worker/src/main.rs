use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use aiges_data::{BeiMarketDataAdapter, HistoricalRequest};
use aiges_domain::{
    DailyBar, DataOriginClass, Decimal, EvaluatedResearchRecord, MarketProfile,
    MarketProfileDerivation,
};
use aiges_research::{
    build_market_context, derive_market_profile, evaluate_strategy, ResearchContext,
    BASELINE_PATTERN_ID, ENGINE_VERSION,
};
use aiges_risk_event::{
    combine_decisions, evaluate_event_gate, evaluate_market_clock, evaluate_risk, PortfolioState,
};
use aiges_saksi_stats::{run_saksi_simulation, DEFAULT_HORIZON_BARS};
use aiges_storage::{SqliteMarketStore, StorageReadbackSummary};
use aiges_worker::fetch_for_research_saksi;
use chrono::{NaiveDate, Utc};
use clap::{Parser, Subcommand};
use rust_decimal_macros::dec;
use serde::Serialize;

#[derive(Debug, Parser)]
#[command(
    name = "aiges-worker",
    version,
    about = "AIGES P0-A Headless Data Foundation CLI (BEI Ingestion, Validation, SQLite & Reproducibility)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Ingest official BEI sample directory into SQLite and emit an auditable IntegrityReport.
    IngestBei {
        /// Directory containing official BEI sample files (e.g., research/p0-a/bei)
        #[arg(long)]
        dir: PathBuf,
        /// Destination SQLite database file
        #[arg(long)]
        db: PathBuf,
        /// Optional JSON output path for the full integrity + readback report
        #[arg(long)]
        report_out: Option<PathBuf>,
    },
    /// Runs BEI ingestion twice with distinct timestamps into two independent in-memory SQLite DBs
    /// and proves deterministic byte-level canonical digest reproducibility.
    VerifyReproducibility {
        /// Directory containing official BEI sample files
        #[arg(long)]
        dir: PathBuf,
    },
    /// Runs P0-B exploratory Research Baseline + 2-tier Risk Guard + IDX Event Gate on SQLite BEI data.
    RunResearchBaseline {
        /// Existing SQLite database populated by `ingest-bei`
        #[arg(long)]
        db: PathBuf,
        /// Close decision date (YYYY-MM-DD, e.g. 2021-02-05)
        #[arg(long)]
        date: String,
        /// Hypothetical portfolio equity in IDR (exploratory screening parameter)
        #[arg(long, default_value_t = dec!(100_000_000))]
        equity_idr: Decimal,
        /// Versioned master rules TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/master_rules.idx_exploratory_p0.toml")]
        rules_config: PathBuf,
        /// Versioned IDX cost model TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/cost_model.idx_exploratory_v0_2.toml")]
        cost_model_config: PathBuf,
        /// Versioned Market Profile specification TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/market_profile.idx_equity_v0_1.toml")]
        market_profile_config: PathBuf,
        /// Versioned Event Gate TOML config (shock thresholds; fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/event_gate.idx_exploratory_v0_1.toml")]
        event_gate_config: PathBuf,
    },
    /// Runs P0-C end-to-end Research -> Tier-1 Risk/Event -> SAKSI Shadow Simulation + Tier-2 Portfolio
    /// -> Append-Only Evidence Ledger + Golden Replay verification on SQLite BEI data.
    RunSaksiShadow {
        /// Existing SQLite database populated by `ingest-bei`
        #[arg(long)]
        db: PathBuf,
        /// First signal evaluation date (YYYY-MM-DD, e.g. 2021-01-18)
        #[arg(long)]
        start_date: String,
        /// Last signal evaluation date (YYYY-MM-DD, e.g. 2021-02-05)
        #[arg(long)]
        end_date: String,
        /// Hypothetical portfolio equity in IDR
        #[arg(long, default_value_t = dec!(100_000_000))]
        equity_idr: Decimal,
        /// Maximum active holding bars before timeout close
        #[arg(long, default_value_t = DEFAULT_HORIZON_BARS)]
        horizon_bars: u32,
        /// Versioned master rules TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/master_rules.idx_exploratory_p0.toml")]
        rules_config: PathBuf,
        /// Versioned IDX cost model TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/cost_model.idx_exploratory_v0_2.toml")]
        cost_model_config: PathBuf,
        /// Versioned Market Profile specification TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/market_profile.idx_equity_v0_1.toml")]
        market_profile_config: PathBuf,
        /// Versioned Event Gate TOML config (shock thresholds; fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/event_gate.idx_exploratory_v0_1.toml")]
        event_gate_config: PathBuf,
    },
}

#[derive(Debug, Serialize)]
struct FullExecutionOutput {
    integrity_report: aiges_domain::IntegrityReport,
    sqlite_readback: StorageReadbackSummary,
    spot_checks: SpotChecks,
}

#[derive(Debug, Serialize)]
struct SpotChecks {
    bbca_isin_lookup: Vec<(String, String, String)>,
    bbca_sample_bars: Vec<aiges_storage::StoredBarSample>,
    cowl_sample_bars: Vec<aiges_storage::StoredBarSample>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ERROR: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Commands::IngestBei {
            dir,
            db,
            report_out,
        } => {
            let received_at = Utc::now();
            let batch = fetch_for_research_saksi(
                &BeiMarketDataAdapter::new(),
                &HistoricalRequest::local_directory(
                    &dir,
                    DataOriginClass::OfficialSchemaSample,
                    received_at,
                ),
            )?;

            let mut store = SqliteMarketStore::open(&db)?;
            store.persist_ingestion(
                &batch.provenance,
                &batch.artifacts,
                &batch.instruments,
                &batch.daily_bars,
                &batch.index_bars,
                &batch.corporate_actions,
                &batch.trading_states,
                &batch.quarantine,
            )?;

            let readback = store.readback_summary()?;
            let spot_checks = SpotChecks {
                bbca_isin_lookup: store.query_tickers_by_isin("ID1000109507")?,
                bbca_sample_bars: store.query_daily_bars_by_ticker("BBCA", 3)?,
                cowl_sample_bars: store.query_daily_bars_by_ticker("COWL", 3)?,
            };

            let payload = FullExecutionOutput {
                integrity_report: batch.report,
                sqlite_readback: readback,
                spot_checks,
            };
            let json = serde_json::to_string_pretty(&payload)?;
            if let Some(out_path) = report_out {
                if let Some(parent) = out_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                fs::write(&out_path, &json)?;
            }
            println!("{json}");
            Ok(())
        }
        Commands::VerifyReproducibility { dir } => {
            let b1 = fetch_for_research_saksi(
                &BeiMarketDataAdapter::new(),
                &HistoricalRequest::local_directory(
                    &dir,
                    DataOriginClass::OfficialSchemaSample,
                    aiges_domain::utc_from_text("2026-12-15T10:00:00Z")?,
                ),
            )?;
            let b2 = fetch_for_research_saksi(
                &BeiMarketDataAdapter::new(),
                &HistoricalRequest::local_directory(
                    &dir,
                    DataOriginClass::OfficialSchemaSample,
                    aiges_domain::utc_from_text("2026-12-15T11:30:45Z")?,
                ),
            )?;

            if b1.provenance.canonical_digest_sha256 != b2.provenance.canonical_digest_sha256 {
                return Err(format!(
                    "pipeline canonical digest mismatch: {} != {}",
                    b1.provenance.canonical_digest_sha256, b2.provenance.canonical_digest_sha256
                )
                .into());
            }

            let mut s1 = SqliteMarketStore::open_in_memory()?;
            s1.persist_ingestion(
                &b1.provenance,
                &b1.artifacts,
                &b1.instruments,
                &b1.daily_bars,
                &b1.index_bars,
                &b1.corporate_actions,
                &b1.trading_states,
                &b1.quarantine,
            )?;
            let mut s2 = SqliteMarketStore::open_in_memory()?;
            s2.persist_ingestion(
                &b2.provenance,
                &b2.artifacts,
                &b2.instruments,
                &b2.daily_bars,
                &b2.index_bars,
                &b2.corporate_actions,
                &b2.trading_states,
                &b2.quarantine,
            )?;

            let r1 = s1.readback_summary()?;
            let r2 = s2.readback_summary()?;
            if r1 != r2 {
                return Err("SQLite readback summary mismatch across runs".into());
            }

            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "reproducible": true,
                    "pipeline_canonical_digest_sha256": b1.provenance.canonical_digest_sha256,
                    "sqlite_canonical_digest_sha256": r1.db_canonical_digest_sha256,
                    "artifacts_ingested": r1.raw_artifacts,
                    "instruments_total": r1.instruments_total,
                    "daily_bars_total": r1.daily_bars_total,
                    "index_bars_total": r1.index_bars_total,
                    "corporate_actions_total": r1.corporate_actions_total,
                    "trading_state_events_total": r1.trading_state_events_total,
                    "quarantine_total": r1.quarantine_total,
                }))?
            );
            Ok(())
        }
        Commands::RunResearchBaseline {
            db,
            date,
            equity_idr,
            rules_config,
            cost_model_config,
            market_profile_config,
            event_gate_config,
        } => {
            let decision_date = NaiveDate::parse_from_str(&date, "%Y-%m-%d")?;
            let mut store = SqliteMarketStore::open(&db)?;
            // The instant this run makes its decision. Replays that need a simulated
            // decision instant pass it explicitly (P0-B/P0-C harness).
            let decision_time = Utc::now();
            let bars = store.load_daily_bars_by_source("idx_equity_eod_professional")?;
            let ihsg_bars = store.load_index_bars_by_name("Composite Index")?;
            let corporate_actions = store.load_corporate_actions()?;
            let calendars = store.load_venue_calendars()?;
            let listing_venues = store.load_listing_venues()?;

            let context = build_market_context(decision_date, decision_time, &ihsg_bars, &bars);
            let rules = aiges_domain::load_master_rules(&rules_config)?;
            let cost_model = aiges_domain::load_cost_model(&cost_model_config)?;
            let profile_spec = aiges_domain::load_market_profile_spec(&market_profile_config)?;
            let event_config = aiges_domain::load_event_gate_config(&event_gate_config)?;
            let portfolio = PortfolioState::empty(equity_idr);

            let mut by_listing: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
            for b in bars {
                by_listing
                    .entry(b.listing_id.as_str().to_string())
                    .or_default()
                    .push(b);
            }

            let mut derivations: Vec<MarketProfileDerivation> = Vec::new();
            let mut records: Vec<EvaluatedResearchRecord> = Vec::new();

            for (_t, t_bars) in by_listing {
                let Some(last_bar) = t_bars.last() else {
                    continue;
                };
                let ticker = last_bar.symbol.clone();
                let isin = t_bars.iter().find_map(|b| b.isin.clone());
                let board = last_bar.segment.clone();
                let derivation = derive_market_profile(
                    &profile_spec,
                    last_bar.listing_id.clone(),
                    ticker.clone(),
                    isin.clone(),
                    &t_bars,
                    decision_date,
                    false,
                    decision_time,
                );
                let profile = &derivation.profile;
                let derived = &derivation.derived;
                let research = evaluate_strategy(
                    BASELINE_PATTERN_ID,
                    &ResearchContext {
                        ticker: &ticker,
                        isin: isin.as_ref(),
                        board: &board,
                        bars_all: &t_bars,
                        decision_date,
                        profile,
                        derived,
                        market_context: &context,
                    },
                )?;
                let decision_bar = t_bars.iter().find(|b| b.trade_date == decision_date);
                let risk = evaluate_risk(&research, profile, &rules, &cost_model, &portfolio);
                let clock = evaluate_market_clock(
                    &last_bar.listing_id,
                    listing_venues.get(&last_bar.listing_id),
                    decision_date,
                    decision_time,
                    &calendars,
                );
                let event = evaluate_event_gate(
                    decision_date,
                    decision_bar,
                    profile,
                    &corporate_actions,
                    &clock,
                    &event_config,
                );
                let combined = combine_decisions(research, risk, event);
                derivations.push(derivation);
                records.push(combined);
            }

            store.persist_research_evaluation(&derivations, &records)?;
            let persisted_count = store.count_evaluated_research_records()?;

            let mut by_research: BTreeMap<String, usize> = BTreeMap::new();
            let mut by_risk: BTreeMap<String, usize> = BTreeMap::new();
            let mut by_event: BTreeMap<String, usize> = BTreeMap::new();
            let mut primary_eligible = 0usize;
            let mut counterfactual_eligible = 0usize;
            for rec in &records {
                *by_research
                    .entry(rec.research.research_decision.as_str().to_string())
                    .or_insert(0) += 1;
                *by_risk
                    .entry(rec.risk.risk_decision.as_str().to_string())
                    .or_insert(0) += 1;
                *by_event
                    .entry(rec.event.event_decision.as_str().to_string())
                    .or_insert(0) += 1;
                if rec.eligible_for_saksi_primary {
                    primary_eligible += 1;
                }
                if rec.counterfactual_eligible {
                    counterfactual_eligible += 1;
                }
            }

            let sample_candidates: Vec<_> = records
                .iter()
                .filter(|r| {
                    r.research.research_decision == aiges_domain::ResearchDecision::SignalCandidate
                })
                .take(5)
                .map(|r| {
                    serde_json::json!({
                        "signal_id": r.research.signal_id,
                        "listing_id": r.research.listing_id.as_str(),
                        "symbol": r.research.symbol.as_str(),
                        "isin": r.research.isin.as_ref().map(|i| i.as_str()),
                        "research_decision": r.research.research_decision,
                        "risk_decision": r.risk.risk_decision,
                        "event_decision": r.event.event_decision,
                        "eligible_for_saksi_primary": r.eligible_for_saksi_primary,
                        "counterfactual_eligible": r.counterfactual_eligible,
                        "entry_mode": r.research.candidate.as_ref().map(|c| c.entry_mode),
                        "entry_price": r.research.candidate.as_ref().map(|c| c.entry_price),
                        "stop_loss": r.research.candidate.as_ref().map(|c| c.stop_loss),
                        "take_profit_gross": r.research.candidate.as_ref().map(|c| c.take_profit_gross),
                        "lots": r.risk.lot_size_calculated,
                        "allocated_capital_idr": r.risk.allocated_capital_idr,
                        "planned_risk_idr": r.risk.planned_risk_idr,
                        "stressed_risk_idr": r.risk.stressed_risk_idr,
                        "net_tp_idr": r.risk.net_tp_idr,
                        "net_rr": r.risk.net_rr,
                        "risk_reasons": r.risk.reasons,
                        "event_reasons": r.event.reasons,
                    })
                })
                .collect();

            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "engine_version": ENGINE_VERSION,
                    "pattern_id": BASELINE_PATTERN_ID,
                    "decision_date": decision_date.to_string(),
                    "equity_idr": equity_idr,
                    "rules_version": rules.rules_version,
                    "rules_sha256": rules.rules_sha256,
                    "cost_model_version": cost_model.version,
                    "cost_model_sha256": cost_model.sha256,
                    "event_gate_config_version": event_config.version,
                    "event_gate_config_sha256": event_config.sha256,
                    "market_context": context,
                    "instruments_evaluated": records.len(),
                    "persisted_in_sqlite": persisted_count,
                    "counts_by_research_decision": by_research,
                    "counts_by_risk_decision": by_risk,
                    "counts_by_event_decision": by_event,
                    "eligible_for_saksi_primary": primary_eligible,
                    "counterfactual_eligible": counterfactual_eligible,
                    "sample_candidates": sample_candidates,
                    "evidence_caveat": "EXPLORATORY TECHNICAL PROOF ONLY on 26-day BEI schema sample (NOT Statistical PASS; macro calendar deferred_no_provider; news metadata optional_not_loaded)."
                }))?
            );
            Ok(())
        }
        Commands::RunSaksiShadow {
            db,
            start_date,
            end_date,
            equity_idr,
            horizon_bars,
            rules_config,
            cost_model_config,
            market_profile_config,
            event_gate_config,
        } => {
            let start = NaiveDate::parse_from_str(&start_date, "%Y-%m-%d")?;
            let end = NaiveDate::parse_from_str(&end_date, "%Y-%m-%d")?;
            let mut store = SqliteMarketStore::open(&db)?;
            let bars = store.load_daily_bars_by_source("idx_equity_eod_professional")?;
            let ihsg_bars = store.load_index_bars_by_name("Composite Index")?;
            let corporate_actions = store.load_corporate_actions()?;
            let calendars = store.load_venue_calendars()?;
            let listing_venues = store.load_listing_venues()?;

            let mut by_listing: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
            let mut all_dates: std::collections::BTreeSet<NaiveDate> =
                std::collections::BTreeSet::new();
            for b in &bars {
                if b.trade_date >= start && b.trade_date <= end {
                    all_dates.insert(b.trade_date);
                }
                by_listing
                    .entry(b.listing_id.as_str().to_string())
                    .or_default()
                    .push(b.clone());
            }

            let rules = aiges_domain::load_master_rules(&rules_config)?;
            let cost_model = aiges_domain::load_cost_model(&cost_model_config)?;
            let profile_spec = aiges_domain::load_market_profile_spec(&market_profile_config)?;
            let event_config = aiges_domain::load_event_gate_config(&event_gate_config)?;
            let screening_portfolio = PortfolioState::empty(equity_idr);

            let mut all_derivations: Vec<MarketProfileDerivation> = Vec::new();
            let mut latest_profiles_map: BTreeMap<String, MarketProfile> = BTreeMap::new();
            let mut all_records: Vec<EvaluatedResearchRecord> = Vec::new();

            let decision_time = Utc::now();
            for decision_date in all_dates {
                let context = build_market_context(decision_date, decision_time, &ihsg_bars, &bars);
                for (t_key, t_bars) in &by_listing {
                    let Some(d_bar) = t_bars.iter().find(|b| b.trade_date == decision_date) else {
                        continue;
                    };
                    let ticker = d_bar.symbol.clone();
                    let isin = t_bars.iter().find_map(|b| b.isin.clone());
                    let derivation = derive_market_profile(
                        &profile_spec,
                        d_bar.listing_id.clone(),
                        ticker.clone(),
                        isin.clone(),
                        t_bars,
                        decision_date,
                        false,
                        decision_time,
                    );
                    let profile = &derivation.profile;
                    let derived = &derivation.derived;
                    let research = evaluate_strategy(
                        BASELINE_PATTERN_ID,
                        &ResearchContext {
                            ticker: &ticker,
                            isin: isin.as_ref(),
                            board: &d_bar.segment,
                            bars_all: t_bars,
                            decision_date,
                            profile,
                            derived,
                            market_context: &context,
                        },
                    )?;
                    let risk = evaluate_risk(
                        &research,
                        profile,
                        &rules,
                        &cost_model,
                        &screening_portfolio,
                    );
                    let event = evaluate_event_gate(
                        decision_date,
                        Some(d_bar),
                        profile,
                        &corporate_actions,
                        &evaluate_market_clock(
                            &d_bar.listing_id,
                            listing_venues.get(&d_bar.listing_id),
                            decision_date,
                            decision_time,
                            &calendars,
                        ),
                        &event_config,
                    );
                    let combined = combine_decisions(research, risk, event);
                    latest_profiles_map.insert(t_key.clone(), profile.clone());
                    all_derivations.push(derivation);
                    all_records.push(combined);
                }
            }

            // Persist all evaluated research records first (enforces FK integrity for Evidence Ledger)
            store.persist_research_evaluation(&all_derivations, &all_records)?;

            let received_at = Utc::now();
            let sim = run_saksi_simulation(
                &all_records,
                &by_listing,
                &latest_profiles_map,
                &rules,
                &cost_model,
                equity_idr,
                DataOriginClass::OfficialSchemaSample,
                horizon_bars,
                received_at,
            );

            // Independent Golden Replay check with distinct timestamp
            let replay = run_saksi_simulation(
                &all_records,
                &by_listing,
                &latest_profiles_map,
                &rules,
                &cost_model,
                equity_idr,
                DataOriginClass::OfficialSchemaSample,
                horizon_bars,
                aiges_domain::utc_from_text("2099-01-01T00:00:00Z")?,
            );
            let golden_replay_exact_match =
                sim.report.golden_replay_digest_sha256 == replay.report.golden_replay_digest_sha256;

            let persist_outcome = store.persist_saksi_run(&sim.report, &sim.results)?;
            let (ledger_rows, orphan_rows) =
                store.audit_saksi_ledger_integrity(&sim.report.manifest.run_id)?;

            let sample_results: Vec<_> = sim
                .results
                .iter()
                .filter(|r| r.outcome.is_filled_trade())
                .take(5)
                .collect();

            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "event_gate_config_version": event_config.version,
                    "event_gate_config_sha256": event_config.sha256,
                    "tier2_breakdown": sim.report.primary_portfolio_constrained_cohort.as_ref().map(|c| c.tier2_breakdown),
                    "saksi_report": sim.report,
                    "golden_replay_exact_match": golden_replay_exact_match,
                    "evidence_ledger_persist_outcome": persist_outcome,
                    "evidence_ledger_rows_persisted": ledger_rows,
                    "evidence_ledger_orphan_rows": orphan_rows,
                    "sample_filled_trades": sample_results,
                }))?
            );
            Ok(())
        }
    }
}
