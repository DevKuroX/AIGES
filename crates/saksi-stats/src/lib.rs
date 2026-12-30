use std::collections::BTreeMap;

use aiges_domain::{
    replay_json_text, CandidateLifecycle, CohortSummary, CostModel, DailyBar, DataOriginClass,
    Decimal, Direction, DomainError, EvaluatedResearchRecord, EventDecision, MarketProfile,
    PreSignalSnapshot, ResearchCandidate, ResearchDecision, RiskDecision, RiskMasterRules,
    SaksiCohort, SaksiOutcome, SaksiReport, SaksiTradeResult, SimulationManifest, Tier2Audit,
    Tier2Breakdown, Tier2PortfolioSnapshot, Tier2SkipReason,
};
use chrono::NaiveDate;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal_macros::dec;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub mod fill;
pub mod reconstruct;

pub const SIMULATOR_VERSION: &str = "aiges-saksi-p0c-v0.3.0";
/// v2 covers the whole manifest (config, dataset, and input hashes) and every result field.
/// Runs without a recorded digest version use `aiges_domain::LEGACY_DIGEST_VERSION`.
pub const DIGEST_VERSION: &str = "saksi-digest-v2";
pub const DEFAULT_HORIZON_BARS: u32 = 10;

#[derive(Debug)]
pub struct SaksiRunOutput {
    pub report: SaksiReport,
    pub results: Vec<SaksiTradeResult>,
}

/// Captures exact observable conditions at decision time without fabricating missing pre-signal data.
pub fn capture_pre_signal_snapshot(
    rec: &EvaluatedResearchRecord,
    bars_for_ticker: &[DailyBar],
    profile: Option<&MarketProfile>,
    origin_class: DataOriginClass,
    received_at: chrono::DateTime<chrono::Utc>,
) -> PreSignalSnapshot {
    let available_bars: Vec<&DailyBar> = bars_for_ticker
        .iter()
        .filter(|b| b.trade_date <= rec.research.decision_date)
        .collect();
    let decision_bar = available_bars
        .iter()
        .copied()
        .find(|b| b.trade_date == rec.research.decision_date);

    let (bid, ask, spread_bps, last_price, source_published_at, instrument_state) =
        if let Some(b) = decision_bar {
            let sp = match (b.bid, b.offer) {
                (Some(bd), Some(ak)) if bd > Decimal::ZERO && ak > bd => {
                    Some((ak - bd) / ((ak + bd) / dec!(2)) * dec!(10_000))
                }
                _ => None,
            };
            (
                b.bid,
                b.offer,
                sp,
                Some(b.close),
                b.timestamps.source_published_at,
                b.availability_label().to_string(),
            )
        } else {
            (
                None,
                None,
                None,
                None,
                None,
                "missing_decision_bar".to_string(),
            )
        };

    let recorder_pre_signal_available = origin_class == DataOriginClass::ForwardRecorded;
    let evidence_limitation = if recorder_pre_signal_available {
        None
    } else {
        Some(
            "Pre-signal recorder stream unavailable for historical EoD sample; snapshot reflects EoD close quote only and is NOT retroactively fabricated intraday pre-signal data."
                .to_string(),
        )
    };

    let data_freshness = if recorder_pre_signal_available {
        "live_recorded_pre_signal".to_string()
    } else {
        format!("historical_eod_close:{}", origin_class.as_str())
    };

    PreSignalSnapshot {
        recorder_pre_signal_available,
        evidence_limitation,
        bid,
        ask,
        spread_bps,
        last_price,
        available_bars_count: available_bars.len(),
        source_published_at,
        received_at,
        instrument_state,
        session_timezone: profile.map(|p| p.session_timezone.clone()),
        data_freshness,
        engine_version: rec.research.engine_version.clone(),
        pattern_id: rec.research.pattern_id.clone(),
        pattern_version: rec.research.pattern_version.clone(),
    }
}

/// Maps an evaluated record into its strict SAKSI cohort.
/// Returns `None` for `ABSTAIN_NO_SETUP` and `ABSTAIN_INSUFFICIENT_DATA` (never simulated as trades).
pub fn classify_cohort(rec: &EvaluatedResearchRecord) -> Option<SaksiCohort> {
    if rec.research.research_decision != ResearchDecision::SignalCandidate {
        return None;
    }
    let risk_ok = matches!(
        rec.risk.risk_decision,
        RiskDecision::Allow | RiskDecision::Reduce
    );
    let event_ok = matches!(
        rec.event.event_decision,
        EventDecision::Clear | EventDecision::Warning
    );

    match (risk_ok, event_ok) {
        (true, true) => Some(SaksiCohort::PrimaryPortfolioConstrained),
        (false, true) => Some(SaksiCohort::CounterfactualRiskRejected),
        (true, false) => Some(SaksiCohort::CounterfactualEventLockout),
        (false, false) => Some(SaksiCohort::CounterfactualRiskAndEventRejected),
    }
}

/// Floating PnL of an open simulated position at `mark`, by direction (short profits
/// when the mark falls). Costs are not included: they are realized at exit.
fn position_floating_pnl(p: &OpenPortfolioPos, mark: Decimal) -> Decimal {
    p.direction.pnl_per_unit(p.fill_price, mark) * p.shares
}

#[derive(Debug, Clone)]
struct OpenPortfolioPos {
    ticker: String,
    listing_key: String,
    /// Margin of the filled position.
    allocated_capital_idr: Decimal,
    /// Margin requested at acceptance; reserved until the order fills or dies.
    reserved_capital_idr: Decimal,
    shares: Decimal,
    fill_price: Decimal,
    /// `None` when the order never fills in the observed data.
    fill_date: Option<NaiveDate>,
    /// First date on which an unfilled order is known to be dead.
    order_release_date: NaiveDate,
    direction: Direction,
    exit_date: Option<NaiveDate>,
    net_pnl_idr: Decimal,
    realized: bool,
}

impl OpenPortfolioPos {
    /// The simulated outcome is already known in full, so every read of the book must go
    /// through the decision date: a fill after `date` has not happened yet.
    fn filled_by(&self, date: NaiveDate) -> bool {
        self.fill_date.is_some_and(|fill| fill <= date)
    }

    fn capital_used_at(&self, date: NaiveDate) -> Decimal {
        if self.filled_by(date) {
            self.allocated_capital_idr
        } else {
            self.reserved_capital_idr
        }
    }
}

fn bar_is_blocked(bar: &DailyBar) -> bool {
    bar.has_known_availability_block() || bar.has_data_quality_block()
}

/// First date at whose close the unfilled order can no longer fill: the `expiry_bars`-th
/// tradable bar after the decision, or `valid_until`, whichever comes first.
fn order_release_date(
    cand: &ResearchCandidate,
    decision_date: NaiveDate,
    bars: &[DailyBar],
) -> NaiveDate {
    if cand.expiry_bars == 0 {
        return decision_date;
    }
    let mut dates: Vec<NaiveDate> = bars
        .iter()
        .filter(|b| b.trade_date > decision_date && !bar_is_blocked(b))
        .map(|b| b.trade_date)
        .collect();
    dates.sort_unstable();
    dates
        .get(cand.expiry_bars as usize - 1)
        .map_or(cand.valid_until, |d| (*d).min(cand.valid_until))
}

/// Runs deterministic conservative P0-C shadow simulation across evaluated records:
/// - Enforces Tier-2 Portfolio Risk Control (overlap, duplicate ticker, allocation cap, soft/hard daily loss)
///   strictly on the Primary cohort in deterministic `(decision_date, signal_id)` order.
/// - Evaluates Risk-Rejected and Event-Lockout candidates separately as counterfactual cohorts.
/// - `bars_by_listing` and `profiles_by_listing` are keyed by `listing_id`; a candidate whose
///   listing is missing from either map is an error, never an empty price history.
/// - Preserves `ABSTAIN_NO_SETUP` and `ABSTAIN_INSUFFICIENT_DATA` strictly outside trade statistics.
#[allow(clippy::too_many_arguments)]
pub fn run_saksi_simulation(
    records: &[EvaluatedResearchRecord],
    bars_by_listing: &BTreeMap<String, Vec<DailyBar>>,
    profiles_by_listing: &BTreeMap<String, MarketProfile>,
    rules: &RiskMasterRules,
    cost_model: &CostModel,
    initial_equity_idr: Decimal,
    origin_class: DataOriginClass,
    horizon_bars: u32,
    received_at: chrono::DateTime<chrono::Utc>,
) -> aiges_domain::DomainResult<SaksiRunOutput> {
    run_saksi_simulation_with_decision_bars(
        records,
        bars_by_listing,
        None,
        profiles_by_listing,
        rules,
        cost_model,
        initial_equity_idr,
        origin_class,
        horizon_bars,
        received_at,
    )
}

/// Same as [`run_saksi_simulation`], except when `decision_bars_by_signal` is `Some`,
/// [`capture_pre_signal_snapshot`] reads the exact bar versions seen by each decision instead of
/// the simulation bars (`P0C-09`, `K-27`).
#[allow(clippy::too_many_arguments)]
pub fn run_saksi_simulation_with_decision_bars(
    records: &[EvaluatedResearchRecord],
    bars_by_listing: &BTreeMap<String, Vec<DailyBar>>,
    decision_bars_by_signal: Option<&BTreeMap<String, Vec<DailyBar>>>,
    profiles_by_listing: &BTreeMap<String, MarketProfile>,
    rules: &RiskMasterRules,
    cost_model: &CostModel,
    initial_equity_idr: Decimal,
    origin_class: DataOriginClass,
    horizon_bars: u32,
    received_at: chrono::DateTime<chrono::Utc>,
) -> aiges_domain::DomainResult<SaksiRunOutput> {
    let mut sorted_records: Vec<&EvaluatedResearchRecord> = records.iter().collect();
    sorted_records.sort_by(|a, b| {
        (a.research.decision_date, a.research.signal_id.as_str())
            .cmp(&(b.research.decision_date, b.research.signal_id.as_str()))
    });

    let mut abstain_no_setup_count = 0usize;
    let mut abstain_insufficient_data_count = 0usize;
    let mut evaluation_sequence = 0usize;
    let mut results: Vec<SaksiTradeResult> = Vec::new();

    // Tier-2 Portfolio state strictly for Primary Portfolio-Constrained.
    // Primary Signal Quality is simulated from the same ordered candidates
    // but never reads or mutates this book.
    let mut equity_idr = initial_equity_idr;
    let mut open_positions: Vec<OpenPortfolioPos> = Vec::new();
    let mut realized_pnl_by_date: BTreeMap<NaiveDate, Decimal> = BTreeMap::new();

    for rec in &sorted_records {
        match rec.research.research_decision {
            ResearchDecision::AbstainNoSetup => {
                abstain_no_setup_count += 1;
                continue;
            }
            ResearchDecision::AbstainInsufficientData => {
                abstain_insufficient_data_count += 1;
                continue;
            }
            ResearchDecision::SignalCandidate => {}
        }

        let Some(cohort) = classify_cohort(rec) else {
            continue;
        };
        let Some(cand) = &rec.research.candidate else {
            continue;
        };
        evaluation_sequence += 1;

        let ticker_key = rec.research.symbol.as_str();
        let listing_key = rec.research.listing_id.as_str();
        let missing = |what: &str| {
            DomainError::ValidationError(format!(
                "SAKSI input has no {what} for listing {listing_key} (signal {})",
                rec.research.signal_id
            ))
        };
        let ticker_bars = bars_by_listing
            .get(listing_key)
            .ok_or_else(|| missing("price bars"))?;
        let profile = profiles_by_listing
            .get(listing_key)
            .ok_or_else(|| missing("market profile"))?;
        if profile.lot_size <= Decimal::ZERO {
            return Err(missing("positive lot size"));
        }

        let snapshot_bars: &[DailyBar] = match decision_bars_by_signal {
            Some(map) => map
                .get(&rec.research.signal_id)
                .map(Vec::as_slice)
                .ok_or_else(|| missing("decision-time price bars"))?,
            None => ticker_bars,
        };
        let pre_snapshot = capture_pre_signal_snapshot(
            rec,
            snapshot_bars,
            Some(profile),
            origin_class,
            received_at,
        );

        let sim_lots = if rec.risk.lot_size_calculated > Decimal::ZERO {
            rec.risk.lot_size_calculated
        } else if cohort == SaksiCohort::PrimaryPortfolioConstrained {
            return Err(missing("Risk lot size"));
        } else {
            Decimal::ONE // Reference 1-lot unit for counterfactual R-multiple calculation only
        };
        let sim_shares = sim_lots * profile.lot_size;

        if cohort == SaksiCohort::PrimaryPortfolioConstrained {
            // Isolated signal-quality evaluation: identical candidate, order,
            // fill contract, sizing, horizon, and cost model; only Tier-2 is absent.
            let mut quality = simulate_single_candidate(
                rec,
                SaksiCohort::PrimarySignalQuality,
                pre_snapshot.clone(),
                ticker_bars,
                cost_model,
                sim_lots,
                sim_shares,
                horizon_bars,
            )?;
            quality.evaluation_sequence = evaluation_sequence;
            results.push(quality);

            // Settle positions that already exited on or before `decision_date`.
            for pos in &mut open_positions {
                if !pos.realized {
                    if let Some(ex_d) = pos.exit_date {
                        if ex_d <= rec.research.decision_date {
                            pos.realized = true;
                            equity_idr += pos.net_pnl_idr;
                            *realized_pnl_by_date.entry(ex_d).or_insert(Decimal::ZERO) +=
                                pos.net_pnl_idr;
                        }
                    }
                }
            }
            let today = rec.research.decision_date;
            open_positions
                .retain(|p| !p.realized && (p.filled_by(today) || today < p.order_release_date));

            // Compute the exact pre-decision Tier-2 state.
            let open_alloc: Decimal = open_positions
                .iter()
                .map(|p| p.capital_used_at(today))
                .sum();
            let realized_today = realized_pnl_by_date
                .get(&rec.research.decision_date)
                .copied()
                .unwrap_or(Decimal::ZERO);
            let floating_pnl: Decimal = open_positions
                .iter()
                .filter(|p| p.filled_by(today))
                .map(|p| {
                    // Last tradable close known today (the stale mark while frozen).
                    let mark = bars_by_listing
                        .get(&p.listing_key)
                        .and_then(|bs| {
                            bs.iter()
                                .rfind(|b| b.trade_date <= today && !bar_is_blocked(b))
                                .map(|b| b.close)
                        })
                        .unwrap_or(p.fill_price);
                    position_floating_pnl(p, mark)
                })
                .sum();
            let daily_loss_pct = if equity_idr > Decimal::ZERO {
                (-(realized_today + floating_pnl)).max(Decimal::ZERO) / equity_idr
            } else {
                Decimal::ONE
            };
            let margin_cap_idr = equity_idr * rules.max_margin_utilization_pct;
            let conflicting_ticker = open_positions
                .iter()
                .any(|p| p.ticker == ticker_key)
                .then(|| ticker_key.to_string());

            let portfolio_snapshot = Tier2PortfolioSnapshot {
                evaluation_sequence,
                decision_date: rec.research.decision_date,
                decision_timestamp: pre_snapshot.source_published_at,
                equity_idr,
                open_positions_count: open_positions.len(),
                max_concurrent_positions: rules.max_concurrent_positions,
                open_tickers: open_positions.iter().map(|p| p.ticker.clone()).collect(),
                conflicting_ticker,
                allocated_capital_used_idr: open_alloc,
                allocated_capital_requested_idr: rec.risk.allocated_capital_idr,
                margin_cap_idr,
                realized_pnl_today_idr: realized_today,
                floating_pnl_idr: floating_pnl,
                daily_loss_pct,
                soft_daily_loss_pct: rules.soft_daily_loss_pct,
                hard_daily_loss_pct: rules.hard_daily_loss_pct,
            };

            // Baseline first-blocker order. Do not reorder without a measured
            // comparison against research/p0-c/tier2-first-blocker-baseline.json.
            let tier2_block = if daily_loss_pct >= rules.hard_daily_loss_pct {
                Some((
                    Tier2SkipReason::HardDailyLoss,
                    format!(
                        "Tier-2 HARD daily loss stop active ({:.2}% >= {:.2}%)",
                        (daily_loss_pct * dec!(100)).round_dp(2),
                        (rules.hard_daily_loss_pct * dec!(100)).round_dp(2)
                    ),
                ))
            } else if daily_loss_pct >= rules.soft_daily_loss_pct {
                Some((
                    Tier2SkipReason::SoftDailyLoss,
                    format!(
                        "Tier-2 SOFT daily loss stop active ({:.2}% >= {:.2}%)",
                        (daily_loss_pct * dec!(100)).round_dp(2),
                        (rules.soft_daily_loss_pct * dec!(100)).round_dp(2)
                    ),
                ))
            } else if open_positions.len() >= rules.max_concurrent_positions {
                Some((
                    Tier2SkipReason::MaxConcurrentPositions,
                    format!(
                        "Tier-2 max concurrent positions reached ({}/{})",
                        open_positions.len(),
                        rules.max_concurrent_positions
                    ),
                ))
            } else if portfolio_snapshot.conflicting_ticker.is_some() {
                Some((
                    Tier2SkipReason::DuplicateTicker,
                    format!("Tier-2 duplicate open exposure on {ticker_key}"),
                ))
            } else if open_alloc + rec.risk.allocated_capital_idr > margin_cap_idr {
                Some((
                    Tier2SkipReason::MarginCap,
                    format!(
                        "Tier-2 portfolio margin limit exhausted (open={:.0} + req={:.0} > cap={:.0})",
                        open_alloc.round_dp(0),
                        rec.risk.allocated_capital_idr.round_dp(0),
                        margin_cap_idr.round_dp(0)
                    ),
                ))
            } else {
                None
            };

            let tier2_audit = Tier2Audit {
                skip_reason: tier2_block.as_ref().map(|(reason, _)| *reason),
                portfolio_snapshot,
            };

            if let Some((_, reason)) = tier2_block {
                results.push(SaksiTradeResult {
                    signal_id: rec.research.signal_id.clone(),
                    cohort,
                    lifecycle_final: CandidateLifecycle::Invalidated,
                    listing_id: rec.research.listing_id.clone(),
                    symbol: rec.research.symbol.clone(),
                    isin: rec.research.isin.clone(),
                    segment: rec.research.segment.clone(),
                    decision_date: rec.research.decision_date,
                    evaluation_sequence,
                    pre_signal_snapshot: pre_snapshot.clone(),
                    tier2_audit: Some(tier2_audit.clone()),
                    entry_zone_low: cand.entry_zone_low,
                    entry_zone_high: cand.entry_zone_high,
                    stop_loss: cand.stop_loss,
                    take_profit_gross: cand.take_profit_gross,
                    fill_date: None,
                    fill_price: None,
                    exit_date: None,
                    exit_price: None,
                    outcome: SaksiOutcome::SkippedPortfolioTier2Limit,
                    is_ambiguous: false,
                    stale_mark_price: None,
                    exposure_retained_while_suspended: false,
                    lots: Decimal::ZERO,
                    shares: Decimal::ZERO,
                    gross_pnl_idr: Decimal::ZERO,
                    total_cost_idr: Decimal::ZERO,
                    net_pnl_idr: Decimal::ZERO,
                    planned_risk_idr: rec.risk.planned_risk_idr,
                    actual_simulated_risk_idr: Decimal::ZERO,
                    r_multiple_net: None,
                    mfe_r: None,
                    mae_r: None,
                    bars_held: 0,
                    audit_note: reason,
                });
                continue;
            }

            let mut constrained = simulate_single_candidate(
                rec,
                cohort,
                pre_snapshot,
                ticker_bars,
                cost_model,
                sim_lots,
                sim_shares,
                horizon_bars,
            )?;
            constrained.evaluation_sequence = evaluation_sequence;
            constrained.tier2_audit = Some(tier2_audit);

            // Every accepted order enters the book; whether and when it filled is only read
            // through `filled_by(decision_date)`.
            let fill_px = constrained.fill_price.unwrap_or(cand.entry_price);
            open_positions.push(OpenPortfolioPos {
                ticker: ticker_key.to_string(),
                listing_key: listing_key.to_string(),
                // Margin used = notional / leverage (IDX leverage 1 => full notional).
                allocated_capital_idr: cost_model.margin_required(fill_px * constrained.shares),
                reserved_capital_idr: rec.risk.allocated_capital_idr,
                shares: constrained.shares,
                fill_price: fill_px,
                fill_date: constrained.fill_date,
                order_release_date: order_release_date(cand, today, ticker_bars),
                direction: cand.direction,
                exit_date: constrained.exit_date,
                net_pnl_idr: constrained.net_pnl_idr,
                realized: false,
            });
            results.push(constrained);
            continue;
        }

        let mut res = simulate_single_candidate(
            rec,
            cohort,
            pre_snapshot,
            ticker_bars,
            cost_model,
            sim_lots,
            sim_shares,
            horizon_bars,
        )?;
        res.evaluation_sequence = evaluation_sequence;
        results.push(res);
    }

    let engine_version = sorted_records
        .first()
        .map(|r| r.research.engine_version.clone())
        .unwrap_or_else(|| "unknown".to_string());

    let mut manifest = SimulationManifest {
        run_id: String::new(),
        simulator_version: SIMULATOR_VERSION.to_string(),
        engine_version,
        rules_version: rules.rules_version.clone(),
        rules_sha256: rules.rules_sha256.clone(),
        cost_model_version: cost_model.version.clone(),
        cost_model_sha256: cost_model.sha256.clone(),
        data_origin_class: origin_class,
        fill_policy: "limit_order_strictly_after_decision_date_worst_consistent_zone_price"
            .to_string(),
        tp_sl_ambiguity_policy:
            "deterministic_conservative_sl_first_flagged_ambiguous_not_path_proof".to_string(),
        suspension_policy:
            "freeze_no_fill_tp_sl_timeout_retain_exposure_record_stale_mark_gap_on_reopen"
                .to_string(),
        horizon_bars,
        digest_version: DIGEST_VERSION.to_string(),
        dataset_sha256: Some(hash_bars(bars_by_listing.values().flatten())?),
        inputs_sha256: Some({
            let mut hasher = Sha256::new();
            hash_replay_item(&mut hasher, rules)?;
            hash_replay_item(&mut hasher, cost_model)?;
            hash_replay_item(&mut hasher, &initial_equity_idr)?;
            for profile in profiles_by_listing.values() {
                hash_replay_item(&mut hasher, profile)?;
            }
            for rec in &sorted_records {
                hash_replay_item(&mut hasher, rec)?;
            }
            hex::encode(hasher.finalize())
        }),
    };

    let golden_replay_digest_sha256 = compute_golden_replay_digest(&manifest, &results)?;
    manifest.run_id = format!("saksi-{}", &golden_replay_digest_sha256[..16]);

    let report = SaksiReport {
        manifest,
        golden_replay_digest_sha256,
        total_evaluated_records: records.len(),
        abstain_no_setup_count,
        abstain_insufficient_data_count,
        primary_cohort: summarize_cohort(SaksiCohort::PrimaryPortfolioConstrained, &results),
        primary_signal_quality_cohort: Some(summarize_cohort(
            SaksiCohort::PrimarySignalQuality,
            &results,
        )),
        primary_portfolio_constrained_cohort: Some(summarize_cohort(
            SaksiCohort::PrimaryPortfolioConstrained,
            &results,
        )),
        counterfactual_risk_rejected: summarize_cohort(
            SaksiCohort::CounterfactualRiskRejected,
            &results,
        ),
        counterfactual_event_lockout: summarize_cohort(
            SaksiCohort::CounterfactualEventLockout,
            &results,
        ),
        counterfactual_risk_and_event_rejected: summarize_cohort(
            SaksiCohort::CounterfactualRiskAndEventRejected,
            &results,
        ),
        assumption_validity_notes: vec![
            "OHLCV bars do not prove order-book queue priority; limit fills are modeled conservatively on worst-consistent zone price.".to_string(),
            "TP and SL occurring inside the same bar are resolved conservatively as SL-first and explicitly flagged ambiguous (policy, not intra-candle path proof).".to_string(),
            "Orders or positions still active when the data ends are reported as pending_at_data_end/open_at_data_end and excluded from win rate, expectancy, and MFE/MAE averages.".to_string(),
            "Accepted limit orders reserve a Tier-2 slot and their requested margin until they fill or expire.".to_string(),
            "Suspended bars freeze positions while retaining exposure and recording last valid price as stale_mark (distinguished from economic liquidation).".to_string(),
            "Primary Signal Quality, Primary Portfolio-Constrained, Risk-Rejected, and Event-Lockout cohorts are reported strictly separately and never pooled.".to_string(),
            "Primary Signal Quality is a counterfactual without Portfolio Tier-2; it is not realizable portfolio performance.".to_string(),
        ],
        gate_separation_notice: "Technical PASS != Simulation Assumption Validity != Statistical PASS. Exploratory run on short BEI sample proves deterministic simulator & ledger mechanics only, NOT predictive edge.".to_string(),
    };

    Ok(SaksiRunOutput { report, results })
}

#[allow(clippy::too_many_arguments)]
pub fn simulate_single_candidate(
    rec: &EvaluatedResearchRecord,
    cohort: SaksiCohort,
    pre_signal_snapshot: PreSignalSnapshot,
    bars_all: &[DailyBar],
    cost_model: &CostModel,
    lots: Decimal,
    shares: Decimal,
    horizon_bars: u32,
) -> aiges_domain::DomainResult<SaksiTradeResult> {
    let cand = rec
        .research
        .candidate
        .as_ref()
        .expect("simulate_single_candidate requires Some(candidate)");

    // Strictly future bars only (anti-lookahead: bar.trade_date > decision_date)
    let mut future_bars: Vec<&DailyBar> = bars_all
        .iter()
        .filter(|b| b.trade_date > rec.research.decision_date)
        .collect();
    future_bars.sort_by_key(|b| b.trade_date);

    let dir = cand.direction;
    // Worst limit price of the entry zone: upper bound for long, lower bound for short
    // (PRD SAKSI-C02).
    let worst_entry = match dir {
        Direction::Long => cand.entry_zone_high,
        Direction::Short => cand.entry_zone_low,
    };
    let planned_risk_per_share = dir.risk_per_unit(cand.entry_price, cand.stop_loss);
    if planned_risk_per_share <= Decimal::ZERO
        || dir.risk_per_unit(worst_entry, cand.stop_loss) <= Decimal::ZERO
    {
        return Err(DomainError::ValidationError(format!(
            "candidate {} has a stop loss {} that is not on the losing side of entry {}",
            rec.research.signal_id, cand.stop_loss, worst_entry
        )));
    }
    let planned_cost_at_sl =
        cost_model.roundtrip_cost_for(dir, cand.entry_price, cand.stop_loss, shares)?;
    let planned_risk_idr = planned_risk_per_share * shares + planned_cost_at_sl;

    // --- PHASE 1: LIMIT FILL SEARCH (until valid_until or expiry_bars active bars) ---
    let mut fill_idx: Option<usize> = None;
    let mut fill_price_opt: Option<Decimal> = None;
    let mut active_bars_checked = 0u32;

    for (idx, bar) in future_bars.iter().enumerate() {
        if bar.trade_date > cand.valid_until || active_bars_checked >= cand.expiry_bars {
            break;
        }
        if bar_is_blocked(bar) {
            // Cannot fill on suspended/inactive bars or non-FRESH data (STALE/GAP/...).
            continue;
        }
        active_bars_checked += 1;

        let bar_low = bar.low.filter(|&v| v > Decimal::ZERO).unwrap_or(bar.close);
        let bar_high = bar.high.filter(|&v| v > Decimal::ZERO).unwrap_or(bar.close);
        // Long buys when price trades down to the worst limit; short sells when it trades up.
        let reached = match dir {
            Direction::Long => bar_low <= worst_entry,
            Direction::Short => bar_high >= worst_entry,
        };
        if reached {
            // Conservative worst-consistent fill price: an open already beyond the limit on the
            // favourable side fills at the open; otherwise at the limit (never the bar extreme).
            // An open at or past the stop is not a better entry: the resting limit was gapped
            // through and fills at the limit (SAKSI-C02), then the stop exits below.
            let fill_px = match bar.open.filter(|&o| o > Decimal::ZERO) {
                Some(open_px)
                    if dir.pnl_per_unit(open_px, worst_entry) > Decimal::ZERO
                        && dir.risk_per_unit(open_px, cand.stop_loss) > Decimal::ZERO =>
                {
                    open_px
                }
                _ => worst_entry,
            };
            fill_idx = Some(idx);
            fill_price_opt = Some(fill_px);
            break;
        }
    }

    let (Some(start_idx), Some(fill_price)) = (fill_idx, fill_price_opt) else {
        // Without bars up to the release date the order is neither filled nor expired.
        let release_date = order_release_date(cand, rec.research.decision_date, bars_all);
        let expired = future_bars
            .last()
            .is_some_and(|b| b.trade_date >= release_date);
        let (lifecycle_final, outcome, audit_note) = if expired {
            (
                CandidateLifecycle::Expired,
                SaksiOutcome::UnfilledExpired,
                format!(
                    "{} limit {:.0} not reached within expiry ({} bars / {})",
                    dir.as_str(),
                    worst_entry.round_dp(0),
                    cand.expiry_bars,
                    cand.valid_until
                ),
            )
        } else {
            (
                CandidateLifecycle::Armed,
                SaksiOutcome::PendingAtDataEnd,
                format!(
                    "data ended after {active_bars_checked}/{} active bars, before expiry {}: {} limit {:.0} still pending",
                    cand.expiry_bars,
                    cand.valid_until,
                    dir.as_str(),
                    worst_entry.round_dp(0)
                ),
            )
        };
        return Ok(SaksiTradeResult {
            signal_id: rec.research.signal_id.clone(),
            cohort,
            lifecycle_final,
            listing_id: rec.research.listing_id.clone(),
            symbol: rec.research.symbol.clone(),
            isin: rec.research.isin.clone(),
            segment: rec.research.segment.clone(),
            decision_date: rec.research.decision_date,
            evaluation_sequence: 0,
            pre_signal_snapshot,
            tier2_audit: None,
            entry_zone_low: cand.entry_zone_low,
            entry_zone_high: cand.entry_zone_high,
            stop_loss: cand.stop_loss,
            take_profit_gross: cand.take_profit_gross,
            fill_date: None,
            fill_price: None,
            exit_date: None,
            exit_price: None,
            outcome,
            is_ambiguous: false,
            stale_mark_price: None,
            exposure_retained_while_suspended: false,
            lots: Decimal::ZERO,
            shares: Decimal::ZERO,
            gross_pnl_idr: Decimal::ZERO,
            total_cost_idr: Decimal::ZERO,
            net_pnl_idr: Decimal::ZERO,
            planned_risk_idr,
            actual_simulated_risk_idr: Decimal::ZERO,
            r_multiple_net: None,
            mfe_r: None,
            mae_r: None,
            bars_held: 0,
            audit_note,
        });
    };

    let fill_date = future_bars[start_idx].trade_date;
    let risk_denom_idr = {
        let actual_sl_dist = dir.risk_per_unit(fill_price, cand.stop_loss);
        actual_sl_dist * shares
            + cost_model.roundtrip_cost_for(dir, fill_price, cand.stop_loss, shares)?
    };
    // Positive by construction: the fill is the limit or an open strictly before the stop.
    let risk_per_share = dir.risk_per_unit(fill_price, cand.stop_loss);

    // --- PHASE 2: POSITION MONITORING (conservative TP/SL/Gap/Suspension/Timeout) ---
    let mut mfe_r = 0.0f64;
    let mut mae_r = 0.0f64;
    let mut active_bars_held = 0u32;
    let mut last_valid_price = fill_price;
    let mut exposure_retained_while_suspended = false;
    let mut stale_mark_price: Option<Decimal> = None;

    for (offset, bar) in future_bars[start_idx..].iter().enumerate() {
        // Suspension handling (PRD v0.14 `SAKSI-C06`) and non-FRESH data quality
        // (STALE/GAP/...): freeze without TP/SL/gap/timeout, retain exposure, and
        // record the last valid price as `stale_mark_price`.
        if bar_is_blocked(bar) {
            exposure_retained_while_suspended = true;
            stale_mark_price = Some(last_valid_price);
            continue;
        }

        // Clear stale mark once trading resumes (reopen gap rule applies immediately below)
        let bar_high = bar.high.filter(|&v| v > Decimal::ZERO).unwrap_or(bar.close);
        let bar_low = bar.low.filter(|&v| v > Decimal::ZERO).unwrap_or(bar.close);

        // Strictly beyond SL on the adverse side: open past the stop, or the whole bar past it.
        // This includes the fill bar: a resting limit gapped through together with its stop.
        let beyond_sl = |px: Decimal| dir.pnl_per_unit(cand.stop_loss, px) < Decimal::ZERO;
        let gap_open = bar.open.filter(|&o| o > Decimal::ZERO && beyond_sl(o));

        // Favourable extreme is the high for long and the low for short; adverse is the mirror.
        // A position closed at the open never sees the rest of the bar.
        let (favourable_px, adverse_px) = match (gap_open, dir) {
            (Some(open_px), _) => (open_px, open_px),
            (None, Direction::Long) => (bar_high, bar_low),
            (None, Direction::Short) => (bar_low, bar_high),
        };
        mfe_r = mfe_r.max(
            (dir.pnl_per_unit(fill_price, favourable_px) / risk_per_share)
                .to_f64()
                .unwrap_or(0.0),
        );
        mae_r = mae_r.min(
            (dir.pnl_per_unit(fill_price, adverse_px) / risk_per_share)
                .to_f64()
                .unwrap_or(0.0),
        );

        // On the fill bar itself (offset == 0), check conservatively if SL was breached
        // (and if both SL and TP touched on same bar -> AmbiguousConservativeSlFirst).
        let is_fill_bar = offset == 0;
        let gapped_through_sl = beyond_sl(favourable_px);

        if gapped_through_sl {
            let exit_px = gap_open.unwrap_or(bar.close);
            return build_closed_result(
                rec,
                cohort,
                pre_signal_snapshot,
                fill_date,
                fill_price,
                bar.trade_date,
                exit_px,
                SaksiOutcome::GapThroughSl,
                false,
                stale_mark_price,
                exposure_retained_while_suspended,
                lots,
                shares,
                cost_model,
                planned_risk_idr,
                risk_denom_idr,
                mfe_r,
                mae_r,
                active_bars_held + 1,
                format!(
                    "gap strictly beyond SL ({:.0}): exited at executable price {:.0} (actual loss > 1R)",
                    cand.stop_loss.round_dp(0),
                    exit_px.round_dp(0)
                ),
            );
        }

        let hit_sl = dir.reached_adverse(adverse_px, cand.stop_loss);
        let touched_tp = dir.reached_favourable(favourable_px, cand.take_profit_gross);
        let hit_tp = !is_fill_bar && touched_tp || (is_fill_bar && touched_tp && hit_sl);

        if hit_sl && hit_tp {
            return build_closed_result(
                rec,
                cohort,
                pre_signal_snapshot,
                fill_date,
                fill_price,
                bar.trade_date,
                cand.stop_loss,
                SaksiOutcome::AmbiguousConservativeSlFirst,
                true,
                stale_mark_price,
                exposure_retained_while_suspended,
                lots,
                shares,
                cost_model,
                planned_risk_idr,
                risk_denom_idr,
                mfe_r,
                mae_r,
                active_bars_held + 1,
                "both TP and SL inside same OHLC bar; deterministic conservative policy assumes SL first (flagged ambiguous)".to_string(),
            );
        }

        if hit_sl {
            return build_closed_result(
                rec,
                cohort,
                pre_signal_snapshot,
                fill_date,
                fill_price,
                bar.trade_date,
                cand.stop_loss,
                SaksiOutcome::StopLossHit,
                false,
                stale_mark_price,
                exposure_retained_while_suspended,
                lots,
                shares,
                cost_model,
                planned_risk_idr,
                risk_denom_idr,
                mfe_r,
                mae_r,
                active_bars_held + 1,
                format!("SL {:.0} reached cleanly", cand.stop_loss.round_dp(0)),
            );
        }

        if !is_fill_bar && touched_tp {
            // Conservative: gap beyond TP capped at TP on OHLCV resolution (PRD v0.14 `SAKSI-C04`)
            return build_closed_result(
                rec,
                cohort,
                pre_signal_snapshot,
                fill_date,
                fill_price,
                bar.trade_date,
                cand.take_profit_gross,
                SaksiOutcome::TakeProfitHit,
                false,
                stale_mark_price,
                exposure_retained_while_suspended,
                lots,
                shares,
                cost_model,
                planned_risk_idr,
                risk_denom_idr,
                mfe_r,
                mae_r,
                active_bars_held + 1,
                format!(
                    "TP {:.0} reached cleanly",
                    cand.take_profit_gross.round_dp(0)
                ),
            );
        }

        last_valid_price = bar.close;
        active_bars_held += 1;

        if active_bars_held >= horizon_bars {
            return build_closed_result(
                rec,
                cohort,
                pre_signal_snapshot,
                fill_date,
                fill_price,
                bar.trade_date,
                bar.close,
                SaksiOutcome::TimeoutClose,
                false,
                stale_mark_price,
                exposure_retained_while_suspended,
                lots,
                shares,
                cost_model,
                planned_risk_idr,
                risk_denom_idr,
                mfe_r,
                mae_r,
                active_bars_held,
                format!(
                    "horizon timeout after {active_bars_held} active bars at close {:.0}",
                    bar.close.round_dp(0)
                ),
            );
        }
    }

    // End of observed data with the position still open. Neither case is a closed trade: no
    // exit, no PnL, no R. A blocked last bar is a suspension freeze, otherwise the data simply
    // ends before the horizon.
    let last_bar = future_bars[future_bars.len() - 1];
    let frozen = bar_is_blocked(last_bar);
    let (outcome, audit_note) = if frozen {
        (
            SaksiOutcome::FrozenSuspendedStaleMark,
            format!(
                "frozen at window end ({}; availability={}, data_quality={}): exposure retained, stale_mark={:.0}, inability to sell distinguished from realized loss",
                last_bar.trade_date,
                last_bar.availability_label(),
                last_bar.data_quality.as_str(),
                last_valid_price.round_dp(0)
            ),
        )
    } else {
        (
            SaksiOutcome::OpenAtDataEnd,
            format!(
                "data ended on {} before horizon ({active_bars_held}/{horizon_bars} bars): position still open, last close {:.0}",
                last_bar.trade_date,
                last_bar.close.round_dp(0)
            ),
        )
    };
    Ok(SaksiTradeResult {
        signal_id: rec.research.signal_id.clone(),
        cohort,
        lifecycle_final: CandidateLifecycle::Active,
        listing_id: rec.research.listing_id.clone(),
        symbol: rec.research.symbol.clone(),
        isin: rec.research.isin.clone(),
        segment: rec.research.segment.clone(),
        decision_date: rec.research.decision_date,
        evaluation_sequence: 0,
        pre_signal_snapshot,
        tier2_audit: None,
        entry_zone_low: cand.entry_zone_low,
        entry_zone_high: cand.entry_zone_high,
        stop_loss: cand.stop_loss,
        take_profit_gross: cand.take_profit_gross,
        fill_date: Some(fill_date),
        fill_price: Some(fill_price),
        exit_date: None,
        exit_price: None,
        outcome,
        is_ambiguous: false,
        stale_mark_price: if frozen {
            Some(last_valid_price)
        } else {
            stale_mark_price
        },
        exposure_retained_while_suspended: frozen || exposure_retained_while_suspended,
        lots,
        shares,
        gross_pnl_idr: Decimal::ZERO,
        total_cost_idr: Decimal::ZERO,
        net_pnl_idr: Decimal::ZERO,
        planned_risk_idr,
        actual_simulated_risk_idr: Decimal::ZERO,
        r_multiple_net: None,
        mfe_r: Some(mfe_r),
        mae_r: Some(mae_r),
        bars_held: active_bars_held,
        audit_note,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_closed_result(
    rec: &EvaluatedResearchRecord,
    cohort: SaksiCohort,
    pre_signal_snapshot: PreSignalSnapshot,
    fill_date: NaiveDate,
    fill_price: Decimal,
    exit_date: NaiveDate,
    exit_price: Decimal,
    outcome: SaksiOutcome,
    is_ambiguous: bool,
    stale_mark_price: Option<Decimal>,
    exposure_retained_while_suspended: bool,
    lots: Decimal,
    shares: Decimal,
    cost_model: &CostModel,
    planned_risk_idr: Decimal,
    risk_denom_idr: Decimal,
    mfe_r: f64,
    mae_r: f64,
    bars_held: u32,
    audit_note: String,
) -> aiges_domain::DomainResult<SaksiTradeResult> {
    let cand = rec.research.candidate.as_ref().unwrap();
    let gross_pnl_idr = cand.direction.pnl_per_unit(fill_price, exit_price) * shares;
    let total_cost_idr =
        cost_model.roundtrip_cost_for(cand.direction, fill_price, exit_price, shares)?;
    let net_pnl_idr = gross_pnl_idr - total_cost_idr;
    let actual_simulated_risk_idr = if net_pnl_idr < Decimal::ZERO {
        -net_pnl_idr
    } else {
        Decimal::ZERO
    };
    let r_multiple_net = if risk_denom_idr > Decimal::ZERO {
        (net_pnl_idr / risk_denom_idr).to_f64()
    } else {
        None
    };

    Ok(SaksiTradeResult {
        signal_id: rec.research.signal_id.clone(),
        cohort,
        lifecycle_final: CandidateLifecycle::Closed,
        listing_id: rec.research.listing_id.clone(),
        symbol: rec.research.symbol.clone(),
        isin: rec.research.isin.clone(),
        segment: rec.research.segment.clone(),
        decision_date: rec.research.decision_date,
        evaluation_sequence: 0,
        pre_signal_snapshot,
        tier2_audit: None,
        entry_zone_low: cand.entry_zone_low,
        entry_zone_high: cand.entry_zone_high,
        stop_loss: cand.stop_loss,
        take_profit_gross: cand.take_profit_gross,
        fill_date: Some(fill_date),
        fill_price: Some(fill_price),
        exit_date: Some(exit_date),
        exit_price: Some(exit_price),
        outcome,
        is_ambiguous,
        stale_mark_price,
        exposure_retained_while_suspended,
        lots,
        shares,
        gross_pnl_idr,
        total_cost_idr,
        net_pnl_idr,
        planned_risk_idr,
        actual_simulated_risk_idr,
        r_multiple_net,
        mfe_r: Some(mfe_r),
        mae_r: Some(mae_r),
        bars_held,
        audit_note,
    })
}

fn summarize_cohort(cohort: SaksiCohort, results: &[SaksiTradeResult]) -> CohortSummary {
    let subset: Vec<&SaksiTradeResult> = results.iter().filter(|r| r.cohort == cohort).collect();

    let mut unfilled_expired = 0usize;
    let mut skipped_portfolio_tier2 = 0usize;
    let mut tier2_breakdown = Tier2Breakdown::default();
    let mut tp_hits = 0usize;
    let mut sl_hits = 0usize;
    let mut ambiguous_conservative_sl_first = 0usize;
    let mut gap_through_sl = 0usize;
    let mut timeout_closes = 0usize;
    let mut frozen_suspended_stale_mark = 0usize;
    let mut pending_at_data_end = 0usize;
    let mut open_at_data_end = 0usize;
    let mut filled_trades = 0usize;

    let mut r_values: Vec<f64> = Vec::new();
    let mut mfe_values: Vec<f64> = Vec::new();
    let mut mae_values: Vec<f64> = Vec::new();
    let mut wins = 0usize;
    let mut total_net_pnl_idr = Decimal::ZERO;
    let mut total_cost_idr = Decimal::ZERO;

    for r in &subset {
        match r.outcome {
            SaksiOutcome::UnfilledExpired => unfilled_expired += 1,
            SaksiOutcome::SkippedPortfolioTier2Limit => {
                skipped_portfolio_tier2 += 1;
                if let Some(reason) = r.tier2_audit.as_ref().and_then(|a| a.skip_reason) {
                    tier2_breakdown.record(reason);
                }
            }
            SaksiOutcome::TakeProfitHit => {
                filled_trades += 1;
                tp_hits += 1;
            }
            SaksiOutcome::StopLossHit => {
                filled_trades += 1;
                sl_hits += 1;
            }
            SaksiOutcome::AmbiguousConservativeSlFirst => {
                filled_trades += 1;
                ambiguous_conservative_sl_first += 1;
            }
            SaksiOutcome::GapThroughSl => {
                filled_trades += 1;
                gap_through_sl += 1;
            }
            SaksiOutcome::TimeoutClose => {
                filled_trades += 1;
                timeout_closes += 1;
            }
            SaksiOutcome::FrozenSuspendedStaleMark => {
                filled_trades += 1;
                frozen_suspended_stale_mark += 1;
            }
            SaksiOutcome::PendingAtDataEnd => pending_at_data_end += 1,
            SaksiOutcome::OpenAtDataEnd => {
                filled_trades += 1;
                open_at_data_end += 1;
                // Truncated excursions are not comparable with completed trades.
                continue;
            }
        }
        total_net_pnl_idr += r.net_pnl_idr;
        total_cost_idr += r.total_cost_idr;
        if let Some(rm) = r.r_multiple_net {
            r_values.push(rm);
            if rm > 0.0 {
                wins += 1;
            }
        }
        if let Some(mfe) = r.mfe_r {
            mfe_values.push(mfe);
        }
        if let Some(mae) = r.mae_r {
            mae_values.push(mae);
        }
    }

    let closed_count = r_values.len();
    let win_rate_closed_filled = if closed_count > 0 {
        Some(wins as f64 / closed_count as f64)
    } else {
        None
    };
    let net_expectancy_r = if closed_count > 0 {
        Some(r_values.iter().sum::<f64>() / closed_count as f64)
    } else {
        None
    };

    // Cumulative R max drawdown
    let mut cum_r = 0.0f64;
    let mut peak_r = 0.0f64;
    let mut max_dd_r = 0.0f64;
    for &rv in &r_values {
        cum_r += rv;
        if cum_r > peak_r {
            peak_r = cum_r;
        }
        let dd = peak_r - cum_r;
        if dd > max_dd_r {
            max_dd_r = dd;
        }
    }

    let avg_mfe_r = if !mfe_values.is_empty() {
        Some(mfe_values.iter().sum::<f64>() / mfe_values.len() as f64)
    } else {
        None
    };
    let avg_mae_r = if !mae_values.is_empty() {
        Some(mae_values.iter().sum::<f64>() / mae_values.len() as f64)
    } else {
        None
    };

    CohortSummary {
        cohort,
        candidates_total: subset.len(),
        filled_trades,
        unfilled_expired,
        skipped_portfolio_tier2,
        tier2_breakdown,
        tp_hits,
        sl_hits,
        ambiguous_conservative_sl_first,
        gap_through_sl,
        timeout_closes,
        frozen_suspended_stale_mark,
        pending_at_data_end,
        open_at_data_end,
        win_rate_closed_filled,
        net_expectancy_r,
        total_net_pnl_idr,
        total_cost_idr,
        max_drawdown_r: max_dd_r,
        avg_mfe_r,
        avg_mae_r,
    }
}

fn hash_replay_item<T: Serialize>(hasher: &mut Sha256, item: &T) -> aiges_domain::DomainResult<()> {
    hasher.update(replay_json_text(item)?.as_bytes());
    hasher.update(b"\n");
    Ok(())
}

fn hash_bars<'a>(bars: impl Iterator<Item = &'a DailyBar>) -> aiges_domain::DomainResult<String> {
    let mut hasher = Sha256::new();
    for bar in bars {
        hash_replay_item(&mut hasher, bar)?;
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Deterministic SHA-256 over the whole manifest (without `run_id`, which is derived from this
/// digest) and every field of every result. Only wall-clock `received_at`/`recorded_at` are
/// excluded.
pub fn compute_golden_replay_digest(
    manifest: &SimulationManifest,
    results: &[SaksiTradeResult],
) -> aiges_domain::DomainResult<String> {
    let mut hasher = Sha256::new();
    hash_replay_item(
        &mut hasher,
        &SimulationManifest {
            run_id: String::new(),
            ..manifest.clone()
        },
    )?;
    for result in results {
        hash_replay_item(&mut hasher, result)?;
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{
        DataQuality, Direction, EntryMode, EventAssessment, ListingId, MarketContextSnapshot,
        MarketRegimeState, PriceAdjustmentBasis, ResearchCandidate, ResearchOutput, RiskAssessment,
        Symbol, TimestampSet, VenueSegment, AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE,
    };
    use chrono::Duration;
    use rust_decimal::prelude::FromPrimitive;

    const RULES_TOML: &str = include_str!("../../../config/master_rules.idx_exploratory_p0.toml");
    const COST_TOML: &str = include_str!("../../../config/cost_model.idx_exploratory_v0_2.toml");

    fn test_rules() -> RiskMasterRules {
        aiges_domain::load_master_rules_from_str(RULES_TOML).expect("repo rules config must load")
    }

    fn test_cost_model() -> CostModel {
        aiges_domain::load_cost_model_from_str(COST_TOML).expect("repo cost config must load")
    }

    fn listing_key(ticker: &str) -> String {
        format!("bei:IDX:{ticker}:MB")
    }

    fn test_profiles(bars: &BTreeMap<String, Vec<DailyBar>>) -> BTreeMap<String, MarketProfile> {
        let spec = aiges_domain::load_market_profile_spec_from_str(include_str!(
            "../../../config/market_profile.idx_equity_v0_1.toml"
        ))
        .expect("repo profile config must load");
        bars.keys()
            .map(|key| {
                let ticker = key.split(':').nth(2).unwrap();
                let profile = MarketProfile::from_spec(
                    &spec,
                    ListingId::new(key).unwrap(),
                    Symbol::new(ticker).unwrap(),
                    None,
                    NaiveDate::from_ymd_opt(2021, 1, 1).unwrap(),
                    None,
                    aiges_domain::utc_from_text("2021-01-01T00:00:00Z").unwrap(),
                    false,
                );
                (key.clone(), profile)
            })
            .collect()
    }

    fn d(value: f64) -> Decimal {
        Decimal::from_f64(value).expect("test literal fits Decimal")
    }

    fn mk_bar(
        ticker: &str,
        date: NaiveDate,
        open: Option<f64>,
        high: f64,
        low: f64,
        close: f64,
        active: bool,
    ) -> DailyBar {
        let open = open.map(d);
        let high = d(high);
        let low = d(low);
        let close = d(close);
        DailyBar {
            listing_id: ListingId::new(&format!("bei:IDX:{}:MB", ticker)).unwrap(),
            symbol: Symbol::new(ticker).unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            trade_date: date,
            prev_close: Some(close),
            open,
            high: Some(high),
            low: Some(low),
            close,
            change: Some(Decimal::ZERO),
            volume: Some(if active { 100_000 } else { 0 }),
            value: Some(if active {
                close * dec!(100_000)
            } else {
                Decimal::ZERO
            }),
            frequency: Some(if active { 100 } else { 0 }),
            offer: Some(close + dec!(25)),
            offer_volume: Some(1_000),
            bid: Some(close),
            bid_volume: Some(1_000),
            remarks: None,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability: None,
            availability_note: if active {
                None
            } else {
                Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE.to_string())
            },
            data_quality: DataQuality::Fresh,
            source_product: "oracle_test".to_string(),
            source_file: "oracle.txt".to_string(),
            timestamps: TimestampSet::received(
                aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn mk_eval_record(
        sig_id: &str,
        ticker: &str,
        decision_date: NaiveDate,
        entry: f64,
        sl: f64,
        tp: f64,
        risk_decision: RiskDecision,
        event_decision: EventDecision,
        lots: i64,
    ) -> EvaluatedResearchRecord {
        let entry = d(entry);
        let sl = d(sl);
        let tp = d(tp);
        let research = ResearchOutput {
            signal_id: sig_id.to_string(),
            decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            listing_id: ListingId::new(&format!("bei:IDX:{}:MB", ticker)).unwrap(),
            symbol: Symbol::new(ticker).unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            decision_date,
            engine_version: "test-engine".to_string(),
            pattern_id: "ORACLE".to_string(),
            pattern_version: "1".to_string(),
            profile_version: "idx-profile-v0.1".to_string(),
            research_decision: ResearchDecision::SignalCandidate,
            abstain_reason: None,
            candidate: Some(ResearchCandidate {
                direction: Direction::Long,
                entry_mode: EntryMode::WaitLimitLevel,
                entry_price: entry,
                entry_zone_low: entry - dec!(25),
                entry_zone_high: entry,
                stop_loss: sl,
                take_profit_gross: tp,
                invalidation_condition: "close < SL".to_string(),
                expiry_bars: 3,
                valid_until: decision_date + Duration::days(5),
            }),
            supporting_evidence: vec![],
            opposing_evidence: vec![],
            market_context: MarketContextSnapshot {
                trade_date: decision_date,
                decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
                ihsg_close: Some(dec!(6100)),
                ihsg_sma: Some(dec!(6000)),
                ihsg_regime: MarketRegimeState::Uptrend,
                top_movers_derived: vec![],
                context_note: "oracle".to_string(),
            },
        };
        let risk = RiskAssessment {
            risk_decision,
            rules_version: "rules-v1".to_string(),
            rules_sha256: "rules-sha-v1".to_string(),
            cost_model_version: "cost-v1".to_string(),
            cost_model_sha256: "cost-sha-v1".to_string(),
            equity_idr: dec!(100_000_000),
            account_margin_cap_idr: dec!(30_000_000),
            allocated_capital_idr: Decimal::from(lots) * dec!(100) * entry,
            margin_utilization_pct: (Decimal::from(lots) * dec!(100) * entry) / dec!(100_000_000),
            max_trade_risk_budget_idr: dec!(1_000_000),
            planned_risk_idr: (entry - sl) * Decimal::from(lots) * dec!(100),
            stressed_risk_idr: (entry - sl) * dec!(1.5) * Decimal::from(lots) * dec!(100),
            estimated_roundtrip_cost_idr: Decimal::ZERO,
            net_tp_idr: (tp - entry) * Decimal::from(lots) * dec!(100),
            net_rr: dec!(2),
            lot_size_calculated: Decimal::from(lots),
            shares_calculated: Decimal::from(lots) * dec!(100),
            reasons: vec![],
        };
        let event = EventAssessment {
            event_decision,
            trading_calendar_status: "open".to_string(),
            macro_calendar_status: "deferred_no_provider".to_string(),
            news_metadata_status: "optional_not_loaded".to_string(),
            reasons: vec![],
        };
        let primary = matches!(risk_decision, RiskDecision::Allow | RiskDecision::Reduce)
            && matches!(
                event_decision,
                EventDecision::Clear | EventDecision::Warning
            );
        EvaluatedResearchRecord {
            research,
            risk,
            event,
            eligible_for_saksi_primary: primary,
            counterfactual_eligible: !primary,
        }
    }

    #[test]
    fn oracle_ambiguous_tp_sl_same_candle_resolves_conservatively_as_sl_first() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let rec = mk_eval_record(
            "sig-ambig",
            "BBCA",
            d0,
            10_000.0,
            9_500.0,
            11_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );
        let bars = vec![
            mk_bar(
                "BBCA",
                d0,
                Some(10_100.0),
                10_200.0,
                10_000.0,
                10_100.0,
                true,
            ),
            // Fill bar on d1 (low touches 10_000, stays above SL)
            mk_bar(
                "BBCA",
                d0 + Duration::days(1),
                Some(10_050.0),
                10_200.0,
                9_950.0,
                10_100.0,
                true,
            ),
            // Wild d2 bar hits BOTH SL (9_500) and TP (11_000)
            mk_bar(
                "BBCA",
                d0 + Duration::days(2),
                Some(10_100.0),
                11_200.0,
                9_400.0,
                10_800.0,
                true,
            ),
        ];
        let mut map = BTreeMap::new();
        map.insert(listing_key("BBCA"), bars);
        let out = run_saksi_simulation(
            &[rec],
            &map,
            &test_profiles(&map),
            &test_rules(),
            &test_cost_model(),
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();
        assert_eq!(out.results.len(), 2);
        assert_eq!(out.results[0].cohort, SaksiCohort::PrimarySignalQuality);
        assert_eq!(
            out.results[1].cohort,
            SaksiCohort::PrimaryPortfolioConstrained
        );
        assert_eq!(out.results[0].outcome, out.results[1].outcome);
        assert_eq!(
            out.results[1].outcome,
            SaksiOutcome::AmbiguousConservativeSlFirst
        );
        assert!(out.results[1].is_ambiguous);
        assert!(out.results[1].net_pnl_idr < Decimal::ZERO);
        assert_eq!(out.report.primary_cohort.ambiguous_conservative_sl_first, 1);
    }

    #[test]
    fn oracle_gap_through_sl_records_actual_risk_greater_than_planned_risk() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let rec = mk_eval_record(
            "sig-gap",
            "TLKM",
            d0,
            3_000.0,
            2_900.0,
            3_300.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            50,
        );
        let bars = vec![
            mk_bar("TLKM", d0, Some(3_020.0), 3_050.0, 3_000.0, 3_010.0, true),
            mk_bar(
                "TLKM",
                d0 + Duration::days(1),
                Some(3_010.0),
                3_030.0,
                2_990.0,
                3_000.0,
                true,
            ),
            // Overnight crash opens at 2_600 (well below SL 2_900)
            mk_bar(
                "TLKM",
                d0 + Duration::days(2),
                Some(2_600.0),
                2_650.0,
                2_550.0,
                2_620.0,
                true,
            ),
        ];
        let mut map = BTreeMap::new();
        map.insert(listing_key("TLKM"), bars);
        let out = run_saksi_simulation(
            &[rec],
            &map,
            &test_profiles(&map),
            &test_rules(),
            &test_cost_model(),
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();
        let r = out
            .results
            .iter()
            .find(|r| r.cohort == SaksiCohort::PrimaryPortfolioConstrained)
            .unwrap();
        assert_eq!(r.outcome, SaksiOutcome::GapThroughSl);
        assert_eq!(r.exit_price, Some(dec!(2_600)));
        assert!(r.actual_simulated_risk_idr > r.planned_risk_idr);
        assert!(r.r_multiple_net.unwrap() < -3.0);
    }

    #[test]
    fn oracle_suspension_freezes_position_retains_exposure_and_records_stale_mark() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let rec = mk_eval_record(
            "sig-susp",
            "COWL",
            d0,
            100.0,
            90.0,
            130.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            100,
        );
        let bars = vec![
            mk_bar("COWL", d0, Some(102.0), 104.0, 100.0, 101.0, true),
            // Filled on d1, closes at 98
            mk_bar(
                "COWL",
                d0 + Duration::days(1),
                Some(100.0),
                101.0,
                97.0,
                98.0,
                true,
            ),
            // Suspended from d2 onward (window ends still suspended)
            mk_bar("COWL", d0 + Duration::days(2), None, 0.0, 0.0, 98.0, false),
            mk_bar("COWL", d0 + Duration::days(3), None, 0.0, 0.0, 98.0, false),
        ];
        let mut map = BTreeMap::new();
        map.insert(listing_key("COWL"), bars);
        let out = run_saksi_simulation(
            &[rec],
            &map,
            &test_profiles(&map),
            &test_rules(),
            &test_cost_model(),
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();
        let r = out
            .results
            .iter()
            .find(|r| r.cohort == SaksiCohort::PrimaryPortfolioConstrained)
            .unwrap();
        assert_eq!(r.outcome, SaksiOutcome::FrozenSuspendedStaleMark);
        assert!(r.exposure_retained_while_suspended);
        assert_eq!(r.stale_mark_price, Some(dec!(98)));
        assert_eq!(r.lifecycle_final, CandidateLifecycle::Active);
        assert!(r.r_multiple_net.is_none());
    }

    #[test]
    fn oracle_separates_primary_risk_rejected_event_lockout_unfilled_and_sensitivity() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let r_primary = mk_eval_record(
            "sig-1",
            "AALI",
            d0,
            10_000.0,
            9_500.0,
            11_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );
        let r_risk_rej = mk_eval_record(
            "sig-2",
            "BBRI",
            d0,
            4_000.0,
            3_800.0,
            4_500.0,
            RiskDecision::Reject,
            EventDecision::Clear,
            0,
        );
        let r_evt_lock = mk_eval_record(
            "sig-3",
            "BMRI",
            d0,
            6_000.0,
            5_700.0,
            6_600.0,
            RiskDecision::Allow,
            EventDecision::Lockout,
            10,
        );
        let r_unfilled = mk_eval_record(
            "sig-4",
            "ASII",
            d0,
            5_000.0,
            4_800.0,
            5_500.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );

        let mut map = BTreeMap::new();
        // AALI fills d1, hits TP d2
        map.insert(
            listing_key("AALI"),
            vec![
                mk_bar(
                    "AALI",
                    d0,
                    Some(10_100.0),
                    10_200.0,
                    10_000.0,
                    10_100.0,
                    true,
                ),
                mk_bar(
                    "AALI",
                    d0 + Duration::days(1),
                    Some(10_050.0),
                    10_200.0,
                    9_950.0,
                    10_150.0,
                    true,
                ),
                mk_bar(
                    "AALI",
                    d0 + Duration::days(2),
                    Some(10_200.0),
                    11_100.0,
                    10_150.0,
                    11_050.0,
                    true,
                ),
            ],
        );
        // BBRI (risk rejected counterfactual) fills d1, hits SL d2
        map.insert(
            listing_key("BBRI"),
            vec![
                mk_bar("BBRI", d0, Some(4_050.0), 4_100.0, 4_000.0, 4_020.0, true),
                mk_bar(
                    "BBRI",
                    d0 + Duration::days(1),
                    Some(4_020.0),
                    4_050.0,
                    3_980.0,
                    4_000.0,
                    true,
                ),
                mk_bar(
                    "BBRI",
                    d0 + Duration::days(2),
                    Some(3_950.0),
                    3_960.0,
                    3_750.0,
                    3_780.0,
                    true,
                ),
            ],
        );
        // BMRI (event lockout counterfactual) fills d1, hits TP d2
        map.insert(
            listing_key("BMRI"),
            vec![
                mk_bar("BMRI", d0, Some(6_050.0), 6_100.0, 6_000.0, 6_025.0, true),
                mk_bar(
                    "BMRI",
                    d0 + Duration::days(1),
                    Some(6_025.0),
                    6_100.0,
                    5_975.0,
                    6_050.0,
                    true,
                ),
                mk_bar(
                    "BMRI",
                    d0 + Duration::days(2),
                    Some(6_100.0),
                    6_700.0,
                    6_050.0,
                    6_650.0,
                    true,
                ),
            ],
        );
        // ASII runs away above limit 5_000 -> UnfilledExpired
        map.insert(
            listing_key("ASII"),
            vec![
                mk_bar("ASII", d0, Some(5_100.0), 5_200.0, 5_050.0, 5_150.0, true),
                mk_bar(
                    "ASII",
                    d0 + Duration::days(1),
                    Some(5_200.0),
                    5_400.0,
                    5_150.0,
                    5_350.0,
                    true,
                ),
                mk_bar(
                    "ASII",
                    d0 + Duration::days(2),
                    Some(5_400.0),
                    5_600.0,
                    5_350.0,
                    5_550.0,
                    true,
                ),
                mk_bar(
                    "ASII",
                    d0 + Duration::days(3),
                    Some(5_600.0),
                    5_700.0,
                    5_500.0,
                    5_650.0,
                    true,
                ),
            ],
        );

        let recs = vec![r_primary, r_risk_rej, r_evt_lock, r_unfilled];
        let base_cost = test_cost_model();
        let out1 = run_saksi_simulation(
            &recs,
            &map,
            &test_profiles(&map),
            &test_rules(),
            &base_cost,
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();
        let out2 = run_saksi_simulation(
            &recs,
            &map,
            &test_profiles(&map),
            &test_rules(),
            &base_cost,
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T05:00:00Z").unwrap(),
        )
        .unwrap();

        // Golden replay invariance across different wall-clock timestamps
        assert_eq!(
            out1.report.golden_replay_digest_sha256,
            out2.report.golden_replay_digest_sha256
        );

        // Strict cohort separation
        assert_eq!(out1.report.primary_cohort.candidates_total, 2);
        assert_eq!(
            out1.report
                .primary_signal_quality_cohort
                .as_ref()
                .unwrap()
                .candidates_total,
            2
        );
        assert_eq!(
            out1.report
                .primary_portfolio_constrained_cohort
                .as_ref()
                .unwrap()
                .candidates_total,
            2
        );
        assert_eq!(out1.report.primary_cohort.tp_hits, 1);
        assert_eq!(out1.report.primary_cohort.unfilled_expired, 1);
        assert_eq!(out1.report.counterfactual_risk_rejected.sl_hits, 1);
        assert_eq!(out1.report.counterfactual_event_lockout.tp_hits, 1);

        // Fill/cost sensitivity: higher slippage strictly lowers net expectancy R
        let mut stress_cost = base_cost.clone();
        stress_cost.slippage_bps_per_side = dec!(50);
        let out_stress = run_saksi_simulation(
            &recs,
            &map,
            &test_profiles(&map),
            &test_rules(),
            &stress_cost,
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();
        assert!(
            out_stress.report.primary_cohort.net_expectancy_r.unwrap()
                < out1.report.primary_cohort.net_expectancy_r.unwrap()
        );
    }

    #[test]
    fn oracle_tier2_portfolio_cap_skips_excess_concurrent_positions() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let mut rules = test_rules();
        rules.max_concurrent_positions = 1; // Only 1 open position allowed at a time

        let r1 = mk_eval_record(
            "sig-a",
            "AALI",
            d0,
            10_000.0,
            9_500.0,
            11_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );
        let r2 = mk_eval_record(
            "sig-b",
            "BBRI",
            d0,
            4_000.0,
            3_800.0,
            4_500.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );

        let mut map = BTreeMap::new();
        for (t, px) in [("AALI", 10_000.0), ("BBRI", 4_000.0)] {
            map.insert(
                listing_key(t),
                vec![
                    mk_bar(t, d0, Some(px), px + 100.0, px, px, true),
                    mk_bar(
                        t,
                        d0 + Duration::days(1),
                        Some(px),
                        px + 100.0,
                        px - 50.0,
                        px + 50.0,
                        true,
                    ),
                    mk_bar(
                        t,
                        d0 + Duration::days(2),
                        Some(px + 50.0),
                        px + 100.0,
                        px,
                        px + 25.0,
                        true,
                    ),
                ],
            );
        }

        let out = run_saksi_simulation(
            &[r1, r2],
            &map,
            &test_profiles(&map),
            &rules,
            &test_cost_model(),
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();
        assert_eq!(out.report.primary_cohort.filled_trades, 1);
        assert_eq!(out.report.primary_cohort.skipped_portfolio_tier2, 1);
        assert_eq!(
            out.report
                .primary_cohort
                .tier2_breakdown
                .max_concurrent_positions,
            1
        );
        assert_eq!(out.report.primary_cohort.tier2_breakdown.total(), 1);
        let quality = out.report.primary_signal_quality_cohort.as_ref().unwrap();
        assert_eq!(quality.candidates_total, 2);
        assert_eq!(quality.filled_trades, 2);
        assert_eq!(quality.skipped_portfolio_tier2, 0);
        let skipped = out
            .results
            .iter()
            .find(|r| r.outcome == SaksiOutcome::SkippedPortfolioTier2Limit)
            .unwrap();
        assert_eq!(skipped.evaluation_sequence, 2);
        let audit = skipped.tier2_audit.as_ref().unwrap();
        assert_eq!(
            audit.skip_reason,
            Some(Tier2SkipReason::MaxConcurrentPositions)
        );
        assert_eq!(audit.portfolio_snapshot.evaluation_sequence, 2);
        assert_eq!(audit.portfolio_snapshot.decision_date, d0);
        assert_eq!(audit.portfolio_snapshot.open_positions_count, 1);
        assert_eq!(audit.portfolio_snapshot.max_concurrent_positions, 1);
        assert_eq!(
            audit.portfolio_snapshot.open_tickers,
            vec!["AALI".to_string()]
        );
        assert!(audit.portfolio_snapshot.allocated_capital_used_idr > Decimal::ZERO);
        assert!(audit.portfolio_snapshot.allocated_capital_requested_idr > Decimal::ZERO);
        assert!(audit.portfolio_snapshot.margin_cap_idr > Decimal::ZERO);
    }

    #[test]
    fn g10_account_margin_limit_caps_total_open_exposure_across_positions() {
        // Owner decision G-10: 30% of equity (100M -> 30M) is the ACCOUNT margin limit shared
        // by all open positions, not a per-position allocation cap. Before G-10 the Tier-2
        // cap was 100% of equity (100M), so two 30M requests were both filled; after G-10
        // the first 30M position consumes the whole account margin limit and the second
        // 30M request is skipped with MarginCap.
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let r1 = mk_eval_record(
            "sig-a",
            "AALI",
            d0,
            10_000.0,
            9_500.0,
            11_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            30,
        );
        let r2 = mk_eval_record(
            "sig-b",
            "BBRI",
            d0,
            10_000.0,
            9_500.0,
            11_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            30,
        );

        let mut map = BTreeMap::new();
        for t in ["AALI", "BBRI"] {
            map.insert(
                listing_key(t),
                vec![
                    mk_bar(t, d0, Some(10_100.0), 10_200.0, 10_050.0, 10_100.0, true),
                    mk_bar(
                        t,
                        d0 + Duration::days(1),
                        Some(10_050.0),
                        10_100.0,
                        9_950.0,
                        10_050.0,
                        true,
                    ),
                    mk_bar(
                        t,
                        d0 + Duration::days(2),
                        Some(10_200.0),
                        11_100.0,
                        10_150.0,
                        10_900.0,
                        true,
                    ),
                ],
            );
        }

        let out = run_saksi_simulation(
            &[r1, r2],
            &map,
            &test_profiles(&map),
            &test_rules(),
            &test_cost_model(),
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();

        let quality = out.report.primary_signal_quality_cohort.as_ref().unwrap();
        assert_eq!(quality.filled_trades, 2);
        assert_eq!(out.report.primary_cohort.filled_trades, 1);
        assert_eq!(out.report.primary_cohort.skipped_portfolio_tier2, 1);
        assert_eq!(out.report.primary_cohort.tier2_breakdown.margin_cap, 1);
        assert_eq!(out.report.primary_cohort.tier2_breakdown.total(), 1);

        let skipped = out
            .results
            .iter()
            .find(|r| r.outcome == SaksiOutcome::SkippedPortfolioTier2Limit)
            .expect("second 30M request must be skipped by the account margin limit");
        assert_eq!(skipped.symbol.as_str(), "BBRI");
        assert_eq!(skipped.evaluation_sequence, 2);
        let audit = skipped.tier2_audit.as_ref().unwrap();
        assert_eq!(audit.skip_reason, Some(Tier2SkipReason::MarginCap));
        let snap = &audit.portfolio_snapshot;
        assert_eq!(snap.equity_idr, dec!(100_000_000));
        assert_eq!(snap.margin_cap_idr, dec!(30_000_000));
        assert_eq!(snap.allocated_capital_used_idr, dec!(30_000_000));
        assert_eq!(snap.allocated_capital_requested_idr, dec!(30_000_000));

        // Config version + content hashes are recorded in the SAKSI run manifest (ADR-032).
        assert_eq!(
            out.report.manifest.rules_version,
            test_rules().rules_version
        );
        assert_eq!(out.report.manifest.rules_sha256, test_rules().rules_sha256);
        assert_eq!(
            out.report.manifest.rules_sha256,
            aiges_domain::config_sha256(RULES_TOML)
        );
        assert_eq!(
            out.report.manifest.cost_model_version,
            test_cost_model().version
        );
        assert_eq!(
            out.report.manifest.cost_model_sha256,
            test_cost_model().sha256
        );
        assert_eq!(
            out.report.manifest.cost_model_sha256,
            aiges_domain::config_sha256(COST_TOML)
        );
    }

    // ---------------------------------------------------------------- T0-06 short oracle
    // Mirror oracle: reflecting every price of a long scenario around a pivot P
    // (x -> 2P - x, high <-> low) must give the same outcome, the same gross PnL, the same
    // R-excursions and mirrored fill/exit prices for the equivalent short. Costs follow the
    // side of each leg (short sells at entry, buys back at exit) and are checked separately.

    const PIVOT: Decimal = dec!(10_000);

    fn mirror(x: Decimal) -> Decimal {
        dec!(2) * PIVOT - x
    }

    fn mirror_bar(b: &DailyBar) -> DailyBar {
        let mut m = b.clone();
        m.open = b.open.map(mirror);
        m.high = b.low.map(mirror);
        m.low = b.high.map(mirror);
        m.close = mirror(b.close);
        m.prev_close = b.prev_close.map(mirror);
        m
    }

    fn mirror_record(long: &EvaluatedResearchRecord) -> EvaluatedResearchRecord {
        let mut r = long.clone();
        let c = r.research.candidate.as_mut().unwrap();
        let (lo, hi) = (c.entry_zone_low, c.entry_zone_high);
        c.direction = Direction::Short;
        c.entry_price = mirror(c.entry_price);
        c.entry_zone_low = mirror(hi);
        c.entry_zone_high = mirror(lo);
        c.stop_loss = mirror(c.stop_loss);
        c.take_profit_gross = mirror(c.take_profit_gross);
        r
    }

    fn run_single(rec: &EvaluatedResearchRecord, bars: &[DailyBar]) -> SaksiTradeResult {
        let snap = capture_pre_signal_snapshot(
            rec,
            bars,
            None,
            DataOriginClass::OfficialSchemaSample,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        );
        simulate_single_candidate(
            rec,
            SaksiCohort::PrimarySignalQuality,
            snap,
            bars,
            &test_cost_model(),
            dec!(10),
            dec!(1_000),
            10,
        )
        .unwrap()
    }

    fn close_to(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// Long scenarios: (name, bars). Entry 10_000 (zone 9_975..10_000), SL 9_500, TP 11_000.
    fn long_scenarios(d0: NaiveDate) -> Vec<(&'static str, Vec<DailyBar>)> {
        let d = |n: i64| d0 + Duration::days(n);
        let b = |n, o, h, l, c| mk_bar("BBCA", d(n), o, h, l, c, true);
        vec![
            (
                "tp_clean",
                vec![
                    b(0, Some(10_100.0), 10_200.0, 10_050.0, 10_100.0),
                    b(1, Some(10_050.0), 10_100.0, 9_950.0, 10_050.0),
                    b(2, Some(10_200.0), 11_100.0, 10_150.0, 10_900.0),
                ],
            ),
            (
                "sl_clean",
                vec![
                    b(0, Some(10_100.0), 10_200.0, 10_050.0, 10_100.0),
                    b(1, Some(10_050.0), 10_100.0, 9_950.0, 10_050.0),
                    b(2, Some(9_900.0), 9_950.0, 9_450.0, 9_600.0),
                ],
            ),
            (
                "gap_through_sl",
                vec![
                    b(0, Some(10_100.0), 10_200.0, 10_050.0, 10_100.0),
                    b(1, Some(10_050.0), 10_100.0, 9_950.0, 10_050.0),
                    b(2, Some(9_200.0), 9_300.0, 9_100.0, 9_250.0),
                ],
            ),
            (
                "ambiguous_sl_first",
                vec![
                    b(0, Some(10_100.0), 10_200.0, 10_050.0, 10_100.0),
                    b(1, Some(10_050.0), 10_100.0, 9_950.0, 10_050.0),
                    b(2, Some(10_100.0), 11_200.0, 9_400.0, 10_800.0),
                ],
            ),
            (
                "open_beyond_limit_fills_at_open",
                vec![
                    b(0, Some(10_100.0), 10_200.0, 10_050.0, 10_100.0),
                    b(1, Some(9_900.0), 10_000.0, 9_850.0, 9_950.0),
                    b(2, Some(10_000.0), 10_100.0, 9_900.0, 10_050.0),
                ],
            ),
            (
                "unfilled",
                vec![
                    b(0, Some(10_100.0), 10_200.0, 10_050.0, 10_100.0),
                    b(1, Some(10_150.0), 10_300.0, 10_100.0, 10_200.0),
                    b(2, Some(10_200.0), 10_400.0, 10_150.0, 10_300.0),
                    b(3, Some(10_300.0), 10_500.0, 10_250.0, 10_400.0),
                ],
            ),
        ]
    }

    #[test]
    fn oracle_short_mirrors_long_outcomes_prices_and_excursions() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let long_rec = mk_eval_record(
            "sig-mirror",
            "BBCA",
            d0,
            10_000.0,
            9_500.0,
            11_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );
        let short_rec = mirror_record(&long_rec);
        let cm = test_cost_model();
        for (name, bars) in long_scenarios(d0) {
            let long = run_single(&long_rec, &bars);
            let mirrored: Vec<DailyBar> = bars.iter().map(mirror_bar).collect();
            let short = run_single(&short_rec, &mirrored);

            // Guard: each long scenario really exercises the rule it is named after.
            let expected = match name {
                "tp_clean" => SaksiOutcome::TakeProfitHit,
                "sl_clean" => SaksiOutcome::StopLossHit,
                "gap_through_sl" => SaksiOutcome::GapThroughSl,
                "ambiguous_sl_first" => SaksiOutcome::AmbiguousConservativeSlFirst,
                "open_beyond_limit_fills_at_open" => SaksiOutcome::OpenAtDataEnd,
                "unfilled" => SaksiOutcome::UnfilledExpired,
                other => panic!("unknown scenario {other}"),
            };
            assert_eq!(long.outcome, expected, "{name}: long scenario precondition");
            if name == "open_beyond_limit_fills_at_open" {
                assert_eq!(
                    long.fill_price,
                    Some(dec!(9_900)),
                    "{name}: fills at the open"
                );
            }
            assert_eq!(long.outcome, short.outcome, "{name}: outcome");
            assert_eq!(long.is_ambiguous, short.is_ambiguous, "{name}: ambiguous");
            assert_eq!(long.fill_date, short.fill_date, "{name}: fill date");
            assert_eq!(long.exit_date, short.exit_date, "{name}: exit date");
            assert_eq!(long.bars_held, short.bars_held, "{name}: bars held");
            assert_eq!(
                long.fill_price.map(mirror),
                short.fill_price,
                "{name}: fill price"
            );
            assert_eq!(
                long.exit_price.map(mirror),
                short.exit_price,
                "{name}: exit price"
            );
            assert_eq!(long.gross_pnl_idr, short.gross_pnl_idr, "{name}: gross pnl");
            assert_eq!(
                long.mfe_r.is_some(),
                short.mfe_r.is_some(),
                "{name}: mfe presence"
            );
            if let (Some(a), Some(b)) = (long.mfe_r, short.mfe_r) {
                assert!(close_to(a, b), "{name}: mfe");
            }
            if let (Some(a), Some(b)) = (long.mae_r, short.mae_r) {
                assert!(close_to(a, b), "{name}: mae");
            }
            if let (Some(fill), Some(exit)) = (short.fill_price, short.exit_price) {
                let expected = cm
                    .roundtrip_cost_for(Direction::Short, fill, exit, short.shares)
                    .unwrap();
                assert_eq!(short.total_cost_idr, expected, "{name}: short cost");
                assert_eq!(
                    short.net_pnl_idr,
                    short.gross_pnl_idr - short.total_cost_idr,
                    "{name}: net = gross - cost"
                );
            }
        }
    }

    #[test]
    fn oracle_short_direct_cases_without_mirror() {
        // Short entry 10_000 (zone 10_000..10_025), SL 10_500, TP 9_000.
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let mut rec = mk_eval_record(
            "sig-short",
            "BBCA",
            d0,
            10_000.0,
            10_500.0,
            9_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );
        {
            let c = rec.research.candidate.as_mut().unwrap();
            c.direction = Direction::Short;
            c.entry_zone_low = dec!(10_000);
            c.entry_zone_high = dec!(10_025);
        }
        let d = |n: i64| d0 + Duration::days(n);
        let b = |n, o, h, l, c| mk_bar("BBCA", d(n), o, h, l, c, true);

        // Fill when the HIGH reaches the lower zone bound (sell limit), at the limit.
        // Then price falls through TP: profit; TP capped at 9_000.
        let tp = run_single(
            &rec,
            &[
                b(0, Some(9_900.0), 9_950.0, 9_850.0, 9_900.0),
                b(1, Some(9_950.0), 10_050.0, 9_900.0, 9_980.0),
                b(2, Some(9_400.0), 9_450.0, 8_800.0, 8_900.0),
            ],
        );
        assert_eq!(tp.outcome, SaksiOutcome::TakeProfitHit);
        assert_eq!(tp.fill_price, Some(dec!(10_000)));
        assert_eq!(tp.exit_price, Some(dec!(9_000)));
        assert_eq!(tp.gross_pnl_idr, dec!(1_000_000));
        assert!(tp.net_pnl_idr > Decimal::ZERO);

        // A low touching the limit is not a fill for a sell limit.
        let unfilled = run_single(
            &rec,
            &[
                b(0, Some(9_900.0), 9_950.0, 9_850.0, 9_900.0),
                b(1, Some(9_900.0), 9_990.0, 9_700.0, 9_800.0),
                b(2, Some(9_800.0), 9_950.0, 9_600.0, 9_700.0),
                b(3, Some(9_700.0), 9_900.0, 9_500.0, 9_600.0),
            ],
        );
        assert_eq!(unfilled.outcome, SaksiOutcome::UnfilledExpired);

        // Gap up through SL: exit at the open above SL, loss larger than planned.
        let gap = run_single(
            &rec,
            &[
                b(0, Some(9_900.0), 9_950.0, 9_850.0, 9_900.0),
                b(1, Some(9_950.0), 10_050.0, 9_900.0, 9_980.0),
                b(2, Some(10_800.0), 10_900.0, 10_700.0, 10_750.0),
            ],
        );
        assert_eq!(gap.outcome, SaksiOutcome::GapThroughSl);
        assert_eq!(gap.exit_price, Some(dec!(10_800)));
        assert!(gap.net_pnl_idr < Decimal::ZERO);
        assert!(gap.actual_simulated_risk_idr > gap.planned_risk_idr);

        // Costs: the short sells at entry and buys back at exit, so the sell-side rate
        // applies to the entry notional.
        let cm = test_cost_model();
        let short_cost = cm
            .roundtrip_cost_for(Direction::Short, dec!(10_000), dec!(9_000), dec!(1_000))
            .unwrap();
        let long_cost = cm
            .roundtrip_cost_for(Direction::Long, dec!(10_000), dec!(9_000), dec!(1_000))
            .unwrap();
        assert_eq!(tp.total_cost_idr, short_cost);
        assert!(
            short_cost > long_cost,
            "sell-side rate must sit on the higher entry notional"
        );
    }

    #[test]
    fn floating_pnl_of_open_short_is_positive_when_price_falls() {
        let pos = |direction| OpenPortfolioPos {
            ticker: "BBCA".to_string(),
            listing_key: listing_key("BBCA"),
            allocated_capital_idr: Decimal::ZERO,
            reserved_capital_idr: Decimal::ZERO,
            shares: dec!(100),
            fill_price: dec!(10_000),
            fill_date: None,
            order_release_date: NaiveDate::MIN,
            direction,
            exit_date: None,
            net_pnl_idr: Decimal::ZERO,
            realized: false,
        };
        assert_eq!(
            position_floating_pnl(&pos(Direction::Long), dec!(9_800)),
            dec!(-20_000)
        );
        assert_eq!(
            position_floating_pnl(&pos(Direction::Short), dec!(9_800)),
            dec!(20_000)
        );
        assert_eq!(
            position_floating_pnl(&pos(Direction::Short), dec!(10_300)),
            dec!(-30_000)
        );
    }
    #[test]
    fn oracle_stale_or_gap_bars_never_fill_or_trigger_exit() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        for quality in [DataQuality::Stale, DataQuality::Gap] {
            let rec = mk_eval_record(
                "sig-quality",
                "QUAL",
                d0,
                100.0,
                90.0,
                130.0,
                RiskDecision::Allow,
                EventDecision::Clear,
                100,
            );
            let mut bars = vec![
                // Decision day bar.
                mk_bar("QUAL", d0, Some(102.0), 104.0, 100.0, 101.0, true),
                // Stale/gap bar touches the entry zone AND TP; must neither fill nor exit.
                mk_bar(
                    "QUAL",
                    d0 + Duration::days(1),
                    Some(100.0),
                    140.0,
                    95.0,
                    100.0,
                    true,
                ),
                // Fresh bar fills the limit at 100.
                mk_bar(
                    "QUAL",
                    d0 + Duration::days(2),
                    Some(101.0),
                    102.0,
                    99.0,
                    100.5,
                    true,
                ),
                // Stale/gap bar after fill touches TP; must freeze instead of taking profit.
                mk_bar(
                    "QUAL",
                    d0 + Duration::days(3),
                    Some(100.0),
                    150.0,
                    99.0,
                    100.0,
                    true,
                ),
                // Fresh bar closes the horizon normally.
                mk_bar(
                    "QUAL",
                    d0 + Duration::days(4),
                    Some(100.5),
                    102.0,
                    99.0,
                    101.0,
                    true,
                ),
            ];
            bars[1].data_quality = quality;
            bars[3].data_quality = quality;
            let mut map = BTreeMap::new();
            map.insert(listing_key("QUAL"), bars);

            let out = run_saksi_simulation(
                &[rec],
                &map,
                &test_profiles(&map),
                &test_rules(),
                &test_cost_model(),
                dec!(100_000_000),
                DataOriginClass::OfficialSchemaSample,
                2,
                aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
            )
            .unwrap();
            let r = out
                .results
                .iter()
                .find(|r| r.cohort == SaksiCohort::PrimaryPortfolioConstrained)
                .unwrap();
            assert_eq!(
                r.outcome,
                SaksiOutcome::TimeoutClose,
                "{} bars must not fill or trigger TP: {}",
                quality.as_str(),
                r.audit_note
            );
            assert_eq!(r.fill_date, Some(d0 + Duration::days(2)));
            assert_eq!(r.exit_date, Some(d0 + Duration::days(4)));
            assert_eq!(r.bars_held, 2);
            assert!(r.exposure_retained_while_suspended);
            assert_eq!(r.stale_mark_price, Some(dec!(100.5)));
        }
    }

    #[test]
    fn oracle_window_ending_on_stale_bar_freezes_with_stale_mark() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let rec = mk_eval_record(
            "sig-quality-end",
            "QUAL",
            d0,
            100.0,
            90.0,
            130.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            100,
        );
        let mut bars = vec![
            mk_bar("QUAL", d0, Some(102.0), 104.0, 100.0, 101.0, true),
            mk_bar(
                "QUAL",
                d0 + Duration::days(1),
                Some(100.0),
                101.0,
                97.0,
                98.0,
                true,
            ),
            mk_bar(
                "QUAL",
                d0 + Duration::days(2),
                Some(98.0),
                140.0,
                97.0,
                98.0,
                true,
            ),
        ];
        bars[2].data_quality = DataQuality::Stale;
        let mut map = BTreeMap::new();
        map.insert(listing_key("QUAL"), bars);

        let out = run_saksi_simulation(
            &[rec],
            &map,
            &test_profiles(&map),
            &test_rules(),
            &test_cost_model(),
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .unwrap();
        let r = out
            .results
            .iter()
            .find(|r| r.cohort == SaksiCohort::PrimaryPortfolioConstrained)
            .unwrap();
        assert_eq!(r.outcome, SaksiOutcome::FrozenSuspendedStaleMark);
        assert!(r.exposure_retained_while_suspended);
        assert_eq!(r.stale_mark_price, Some(dec!(98)));
        assert!(r.audit_note.contains("data_quality=STALE"));
    }

    #[test]
    fn oracle_floating_mark_uses_last_fresh_bar_not_stale_or_gap_bar() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        for quality in [DataQuality::Stale, DataQuality::Gap] {
            // A fills at 100 on d0+1 (600 lots = 60_000 shares) and stays open
            // until its d0+4 timeout, so it is an open Tier-2 position when B is
            // evaluated on d0+2.
            let rec_a = mk_eval_record(
                "sig-fresh-mark-a",
                "AAA",
                d0,
                100.0,
                90.0,
                130.0,
                RiskDecision::Allow,
                EventDecision::Clear,
                600,
            );
            let rec_b = mk_eval_record(
                "sig-fresh-mark-b",
                "BBB",
                d0 + Duration::days(2),
                4_000.0,
                3_800.0,
                4_500.0,
                RiskDecision::Allow,
                EventDecision::Clear,
                10,
            );
            let mut a_bars = vec![
                mk_bar("AAA", d0, Some(101.0), 102.0, 100.0, 101.0, true),
                // Fill bar: low 99 touches the 100 limit, closes at 105.
                mk_bar(
                    "AAA",
                    d0 + Duration::days(1),
                    Some(102.0),
                    106.0,
                    99.0,
                    105.0,
                    true,
                ),
                // Last bar before B's decision date is non-FRESH with a crash close.
                mk_bar(
                    "AAA",
                    d0 + Duration::days(2),
                    Some(105.0),
                    106.0,
                    5.0,
                    10.0,
                    true,
                ),
                mk_bar(
                    "AAA",
                    d0 + Duration::days(3),
                    Some(104.0),
                    106.0,
                    99.0,
                    104.0,
                    true,
                ),
                mk_bar(
                    "AAA",
                    d0 + Duration::days(4),
                    Some(105.0),
                    106.0,
                    99.0,
                    105.0,
                    true,
                ),
            ];
            a_bars[2].data_quality = quality;
            let b_bars = vec![
                mk_bar(
                    "BBB",
                    d0 + Duration::days(2),
                    Some(4_000.0),
                    4_050.0,
                    3_950.0,
                    4_000.0,
                    true,
                ),
                mk_bar(
                    "BBB",
                    d0 + Duration::days(3),
                    Some(4_000.0),
                    4_050.0,
                    3_950.0,
                    4_000.0,
                    true,
                ),
                mk_bar(
                    "BBB",
                    d0 + Duration::days(4),
                    Some(4_000.0),
                    4_050.0,
                    3_950.0,
                    4_000.0,
                    true,
                ),
            ];
            let mut map = BTreeMap::new();
            map.insert(listing_key("AAA"), a_bars);
            map.insert(listing_key("BBB"), b_bars);

            let out = run_saksi_simulation(
                &[rec_a, rec_b],
                &map,
                &test_profiles(&map),
                &test_rules(),
                &test_cost_model(),
                dec!(100_000_000),
                DataOriginClass::OfficialSchemaSample,
                3,
                aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
            )
            .unwrap();

            let a = out
                .results
                .iter()
                .find(|r| {
                    r.symbol.as_str() == "AAA"
                        && r.cohort == SaksiCohort::PrimaryPortfolioConstrained
                })
                .unwrap();
            assert_eq!(a.outcome, SaksiOutcome::TimeoutClose, "{}", a.audit_note);
            assert_eq!(a.fill_date, Some(d0 + Duration::days(1)));
            assert_eq!(a.exit_date, Some(d0 + Duration::days(4)));

            let b = out
                .results
                .iter()
                .find(|r| {
                    r.symbol.as_str() == "BBB"
                        && r.cohort == SaksiCohort::PrimaryPortfolioConstrained
                })
                .unwrap();
            let audit = b
                .tier2_audit
                .as_ref()
                .expect("B must reach Tier-2 evaluation");
            let snapshot = &audit.portfolio_snapshot;
            assert_eq!(snapshot.open_positions_count, 1);
            assert_eq!(snapshot.open_tickers, vec!["AAA".to_string()]);
            // Mark must be the last FRESH close (105), not the non-FRESH close (10):
            // (105 - 100) * 60_000 shares = +300_000 IDR floating.
            assert_eq!(
                snapshot.floating_pnl_idr,
                dec!(300_000),
                "{} bar must not be used as the floating mark",
                quality.as_str()
            );
            assert_eq!(snapshot.daily_loss_pct, Decimal::ZERO);
            assert_eq!(audit.skip_reason, None);
            assert_eq!(b.outcome, SaksiOutcome::OpenAtDataEnd, "{}", b.audit_note);
        }
    }

    #[test]
    fn saksi_fails_closed_on_bid_ask_cost_model_without_quotes() {
        let d0 = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let rec = mk_eval_record(
            "sig-bid-ask",
            "BBCA",
            d0,
            10_000.0,
            9_500.0,
            11_000.0,
            RiskDecision::Allow,
            EventDecision::Clear,
            10,
        );
        let bars = vec![
            mk_bar(
                "BBCA",
                d0,
                Some(10_100.0),
                10_200.0,
                10_000.0,
                10_100.0,
                true,
            ),
            mk_bar(
                "BBCA",
                d0 + Duration::days(1),
                Some(10_050.0),
                10_200.0,
                9_950.0,
                10_100.0,
                true,
            ),
            mk_bar(
                "BBCA",
                d0 + Duration::days(2),
                Some(10_200.0),
                11_100.0,
                10_150.0,
                11_050.0,
                true,
            ),
        ];
        let mut map = BTreeMap::new();
        map.insert(listing_key("BBCA"), bars);
        let mut bid_ask_cost = test_cost_model();
        bid_ask_cost.spread = aiges_domain::SpreadCostModel::BidAsk;

        let err = run_saksi_simulation(
            &[rec],
            &map,
            &test_profiles(&map),
            &test_rules(),
            &bid_ask_cost,
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            10,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
        .expect_err("bid_ask cost model without quote stream must fail closed");
        assert!(err.to_string().contains("bid_ask"));
    }

    // ------------------------------------------------- AUD-P0-SAKSI regression tests

    fn day(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2021, 1, 4).unwrap() + Duration::days(n)
    }

    fn bar(ticker: &str, n: i64, open: f64, high: f64, low: f64, close: f64) -> DailyBar {
        mk_bar(ticker, day(n), Some(open), high, low, close, true)
    }

    /// Allowed long candidate decided on `day(n)`: 3 active bars, valid until `day(n + 5)`.
    fn allowed(id: &str, t: &str, n: i64, levels: [f64; 3], lots: i64) -> EvaluatedResearchRecord {
        let [entry, sl, tp] = levels;
        mk_eval_record(
            id,
            t,
            day(n),
            entry,
            sl,
            tp,
            RiskDecision::Allow,
            EventDecision::Clear,
            lots,
        )
    }

    fn bar_map(bars: Vec<DailyBar>) -> BTreeMap<String, Vec<DailyBar>> {
        let mut map: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
        for b in bars {
            map.entry(b.listing_id.as_str().to_string())
                .or_default()
                .push(b);
        }
        map
    }

    fn try_sim(
        recs: &[EvaluatedResearchRecord],
        map: &BTreeMap<String, Vec<DailyBar>>,
        profiles: &BTreeMap<String, MarketProfile>,
        rules: &RiskMasterRules,
        horizon: u32,
    ) -> aiges_domain::DomainResult<SaksiRunOutput> {
        run_saksi_simulation(
            recs,
            map,
            profiles,
            rules,
            &test_cost_model(),
            dec!(100_000_000),
            DataOriginClass::OfficialSchemaSample,
            horizon,
            aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
        )
    }

    fn sim(
        recs: &[EvaluatedResearchRecord],
        bars: Vec<DailyBar>,
        rules: &RiskMasterRules,
        horizon: u32,
    ) -> SaksiRunOutput {
        let map = bar_map(bars);
        try_sim(recs, &map, &test_profiles(&map), rules, horizon).unwrap()
    }

    fn primary<'a>(out: &'a SaksiRunOutput, id: &str) -> &'a SaksiTradeResult {
        out.results
            .iter()
            .find(|r| r.signal_id == id && r.cohort == SaksiCohort::PrimaryPortfolioConstrained)
            .unwrap()
    }

    fn tier2<'a>(out: &'a SaksiRunOutput, id: &str) -> &'a Tier2Audit {
        primary(out, id).tier2_audit.as_ref().unwrap()
    }

    const BIG: [f64; 3] = [10_000.0, 9_500.0, 11_000.0];
    const SMALL: [f64; 3] = [1_000.0, 900.0, 1_300.0];

    #[test]
    fn aud_saksi_01_candidate_without_bars_or_profile_is_an_error() {
        let rec = [allowed("s", "AAA", 0, BIG, 10)];
        let map = bar_map(vec![bar("AAA", 1, 10_050.0, 10_100.0, 9_990.0, 10_050.0)]);
        let profiles = test_profiles(&map);
        let run = |m: &BTreeMap<_, _>, p: &BTreeMap<_, _>| try_sim(&rec, m, p, &test_rules(), 10);

        assert!(run(&map, &profiles).is_ok());
        let err = run(&BTreeMap::new(), &profiles).unwrap_err().to_string();
        assert!(err.contains("price bars") && err.contains("bei:IDX:AAA:MB"));
        let err = run(&map, &BTreeMap::new()).unwrap_err().to_string();
        assert!(err.contains("market profile"));
        // The old symbol key is not an alias of the listing.
        let by_symbol = BTreeMap::from([("AAA".to_string(), map[&listing_key("AAA")].clone())]);
        assert!(run(&by_symbol, &profiles).is_err());
    }

    #[test]
    fn aud_saksi_02_gap_through_entry_and_sl_on_the_fill_bar_is_a_loss() {
        let long = allowed("s", "AAA", 0, BIG, 10);
        let short = mirror_record(&long);
        let gap = bar("AAA", 1, 9_200.0, 9_300.0, 9_000.0, 9_100.0);
        for (rec, b) in [(long, gap.clone()), (short, mirror_bar(&gap))] {
            let out = sim(&[rec], vec![b], &test_rules(), 10);
            let r = primary(&out, "s");
            assert_eq!(r.outcome, SaksiOutcome::GapThroughSl);
            assert_eq!(r.fill_price, Some(dec!(10_000)));
            // 800 per share beyond the entry, 1_000 shares, exit at the open.
            assert_eq!(r.gross_pnl_idr, dec!(-800_000));
            assert!(r.r_multiple_net.unwrap() < -1.0);
            assert_eq!(r.mfe_r, Some(0.0));
            assert!(close_to(r.mae_r.unwrap(), -1.6));
        }
        // Open exactly at the stop: stopped at the stop, never a zero-risk trade.
        let at_sl = sim(
            &[allowed("s", "AAA", 0, BIG, 10)],
            vec![bar("AAA", 1, 9_500.0, 9_600.0, 9_400.0, 9_550.0)],
            &test_rules(),
            10,
        );
        let r = primary(&at_sl, "s");
        assert_eq!(r.outcome, SaksiOutcome::StopLossHit);
        assert_eq!(r.gross_pnl_idr, dec!(-500_000));
    }

    #[test]
    fn aud_saksi_02_stop_on_the_wrong_side_of_entry_is_an_error() {
        let map = bar_map(vec![bar("AAA", 1, 10_050.0, 10_100.0, 9_990.0, 10_050.0)]);
        let rec = [allowed("s", "AAA", 0, [10_000.0, 10_000.0, 11_000.0], 10)];
        assert!(try_sim(&rec, &map, &test_profiles(&map), &test_rules(), 10).is_err());
    }

    #[test]
    fn aud_saksi_03_tier2_decision_does_not_depend_on_a_future_fill() {
        let mut rules = test_rules();
        rules.max_concurrent_positions = 1;
        let recs = [
            allowed("a", "AAA", 0, SMALL, 10),
            allowed("b", "BBB", 0, SMALL, 10),
        ];
        let above = |t, n| bar(t, n, 1_050.0, 1_060.0, 1_040.0, 1_050.0);
        let touch = |t, n| bar(t, n, 1_050.0, 1_060.0, 990.0, 1_000.0);
        let world = |a3: DailyBar| {
            let bars = vec![
                above("AAA", 0),
                above("AAA", 1),
                above("AAA", 2),
                a3,
                above("BBB", 0),
                touch("BBB", 1),
            ];
            sim(&recs, bars, &rules, 10)
        };
        let fills = world(touch("AAA", 3));
        let never = world(above("AAA", 3));
        assert_eq!(primary(&fills, "a").fill_date, Some(day(3)));
        assert_eq!(primary(&never, "a").outcome, SaksiOutcome::UnfilledExpired);
        assert_eq!(tier2(&fills, "b"), tier2(&never, "b"));
        assert_eq!(
            tier2(&fills, "b").skip_reason,
            Some(Tier2SkipReason::MaxConcurrentPositions)
        );
    }

    #[test]
    fn aud_saksi_03_pending_order_reserves_margin_without_floating_pnl_until_it_expires() {
        let above = |t, n| bar(t, n, 1_200.0, 1_210.0, 1_190.0, 1_200.0);
        let snapshot_on = |n: i64, valid_until: i64| {
            let mut a = allowed("a", "AAA", 0, SMALL, 100);
            a.research.candidate.as_mut().unwrap().valid_until = day(valid_until);
            let mut bars: Vec<DailyBar> = (0..=4).map(|i| above("AAA", i)).collect();
            bars.push(above("BBB", n));
            let out = sim(
                &[a, allowed("b", "BBB", n, SMALL, 10)],
                bars,
                &test_rules(),
                10,
            );
            tier2(&out, "b").portfolio_snapshot.clone()
        };
        let pending = snapshot_on(2, 5);
        assert_eq!(pending.open_positions_count, 1);
        assert_eq!(pending.allocated_capital_used_idr, dec!(10_000_000));
        assert_eq!(pending.floating_pnl_idr, Decimal::ZERO);
        // The third active bar has closed without a fill: the slot is free again.
        let expired = snapshot_on(3, 5);
        assert_eq!(expired.open_positions_count, 0);
        assert_eq!(expired.allocated_capital_used_idr, Decimal::ZERO);
        // `valid_until` releases it earlier.
        assert_eq!(snapshot_on(1, 2).open_positions_count, 1);
        assert_eq!(snapshot_on(2, 2).open_positions_count, 0);
    }

    /// `l` is filled on day 1 and marks `loss` per share (25_000 shares) on day 2.
    fn daily_loss_world(close: f64, with_pending: bool) -> SaksiRunOutput {
        let above = |t, n| bar(t, n, 1_200.0, 1_210.0, 1_190.0, 1_200.0);
        let mut recs = vec![
            allowed("l", "LLL", 0, [1_000.0, 500.0, 1_500.0], 250),
            allowed("z", "CCC", 2, SMALL, 1),
        ];
        let mut bars = vec![
            bar("LLL", 1, 1_000.0, 1_000.0, 990.0, 1_000.0),
            bar("LLL", 2, 900.0, 900.0, close, close),
            bar("LLL", 3, 870.0, 880.0, 860.0, 870.0),
            above("CCC", 2),
        ];
        if with_pending {
            recs.push(allowed("p", "PPP", 1, SMALL, 40));
            bars.extend([
                above("PPP", 1),
                above("PPP", 2),
                bar("PPP", 3, 1_050.0, 1_060.0, 990.0, 1_000.0),
            ]);
        }
        sim(&recs, bars, &test_rules(), 10)
    }

    #[test]
    fn aud_saksi_03_pending_order_does_not_hide_the_daily_loss_stops() {
        for with_pending in [false, true] {
            // 25_000 * 140 = 3.5% of equity.
            let soft = daily_loss_world(860.0, with_pending);
            let audit = tier2(&soft, "z");
            assert_eq!(audit.portfolio_snapshot.daily_loss_pct, dec!(0.035));
            assert_eq!(audit.skip_reason, Some(Tier2SkipReason::SoftDailyLoss));
        }
        let hard_pct = test_rules().hard_daily_loss_pct;
        let close = dec!(1_000) - hard_pct * dec!(100_000_000) / dec!(25_000);
        let hard = daily_loss_world(close.to_f64().unwrap(), false);
        assert_eq!(
            tier2(&hard, "z").skip_reason,
            Some(Tier2SkipReason::HardDailyLoss)
        );
        let none = daily_loss_world(890.0, false);
        assert_eq!(tier2(&none, "z").skip_reason, None);
    }

    #[test]
    fn tier2_blocks_duplicate_ticker_and_settles_an_exit_on_the_decision_date() {
        let bars = || {
            vec![
                bar("AAA", 1, 1_000.0, 1_010.0, 990.0, 1_000.0),
                bar("AAA", 2, 1_000.0, 1_010.0, 890.0, 950.0),
                bar("AAA", 3, 1_000.0, 1_010.0, 990.0, 1_000.0),
            ]
        };
        let run = |n| {
            let recs = [
                allowed("a", "AAA", 0, SMALL, 10),
                allowed("b", "AAA", n, SMALL, 10),
            ];
            sim(&recs, bars(), &test_rules(), 10)
        };
        let open = run(1);
        assert_eq!(
            tier2(&open, "b").skip_reason,
            Some(Tier2SkipReason::DuplicateTicker)
        );
        // `a` is stopped out on day 2: settled for a decision made on day 2.
        let settled = run(2);
        let loss = primary(&settled, "a").net_pnl_idr;
        assert!(loss < Decimal::ZERO);
        let audit = tier2(&settled, "b");
        assert_eq!(audit.skip_reason, None);
        assert_eq!(audit.portfolio_snapshot.open_positions_count, 0);
        assert_eq!(audit.portfolio_snapshot.realized_pnl_today_idr, loss);
        assert_eq!(
            audit.portfolio_snapshot.equity_idr,
            dec!(100_000_000) + loss
        );
    }

    #[test]
    fn aud_saksi_05_run_identity_covers_every_input() {
        let bars = || vec![bar("AAA", 1, 10_050.0, 10_100.0, 9_990.0, 10_050.0)];
        let rec = || allowed("s", "AAA", 0, BIG, 10);
        let id = |out: SaksiRunOutput| out.report.manifest.run_id;
        let base_out = sim(&[rec()], bars(), &test_rules(), 10);
        assert_eq!(base_out.report.manifest.digest_version, DIGEST_VERSION);
        assert_ne!(DIGEST_VERSION, aiges_domain::LEGACY_DIGEST_VERSION);
        let base = id(base_out);
        assert_eq!(base, id(sim(&[rec()], bars(), &test_rules(), 10)));

        let mut seen = std::collections::BTreeSet::from([base]);
        let mut changed = |what: &str, run_id: String| {
            assert!(seen.insert(run_id), "{what} does not change the run id");
        };
        let mut rules = test_rules();
        rules.rules_sha256 = "f".repeat(64);
        changed("rules hash", id(sim(&[rec()], bars(), &rules, 10)));
        changed("horizon", id(sim(&[rec()], bars(), &test_rules(), 11)));
        let tp = allowed("s", "AAA", 0, [10_000.0, 9_500.0, 15_000.0], 10);
        changed("take profit", id(sim(&[tp], bars(), &test_rules(), 10)));
        let sl = allowed("s", "AAA", 0, [10_000.0, 9_400.0, 11_000.0], 10);
        changed("stop loss", id(sim(&[sl], bars(), &test_rules(), 10)));
        let lots = allowed("s", "AAA", 0, BIG, 11);
        changed("lots", id(sim(&[lots], bars(), &test_rules(), 10)));
        let mut high = bars();
        high[0].high = Some(dec!(10_900));
        changed("bar high", id(sim(&[rec()], high, &test_rules(), 10)));
        // Volume reaches no result field: only the dataset hash sees it.
        let mut volume = bars();
        volume[0].volume = Some(1);
        changed("dataset", id(sim(&[rec()], volume, &test_rules(), 10)));
        let mut abstain = allowed("t", "AAA", 0, BIG, 10);
        abstain.research.research_decision = ResearchDecision::AbstainNoSetup;
        abstain.research.candidate = None;
        changed(
            "abstain record",
            id(sim(&[rec(), abstain], bars(), &test_rules(), 10)),
        );

        let map = bar_map(bars());
        // A rejected candidate has no Tier-2 snapshot, so equity reaches no result field.
        let mut rejected = rec();
        rejected.risk.risk_decision = RiskDecision::Reject;
        let run = |cost: &CostModel, equity, profiles: &BTreeMap<_, _>| {
            run_saksi_simulation(
                std::slice::from_ref(&rejected),
                &map,
                profiles,
                &test_rules(),
                cost,
                equity,
                DataOriginClass::OfficialSchemaSample,
                10,
                aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
            )
            .unwrap()
            .report
            .manifest
            .run_id
        };
        let profiles = test_profiles(&map);
        changed(
            "risk decision",
            run(&test_cost_model(), dec!(100_000_000), &profiles),
        );
        let mut cost = test_cost_model();
        cost.sha256 = "e".repeat(64);
        changed("cost hash", run(&cost, dec!(100_000_000), &profiles));
        changed(
            "equity",
            run(&test_cost_model(), dec!(99_000_000), &profiles),
        );
        let mut other = profiles;
        other
            .values_mut()
            .for_each(|p| p.profile_sha256 = "d".repeat(64));
        changed(
            "profile",
            run(&test_cost_model(), dec!(100_000_000), &other),
        );
    }

    #[test]
    fn aud_saksi_08_truncated_data_is_not_a_result() {
        let rec = || [allowed("s", "AAA", 0, BIG, 10)];
        let above = |n| bar("AAA", n, 10_150.0, 10_300.0, 10_100.0, 10_200.0);
        let run = |bars, horizon| sim(&rec(), bars, &test_rules(), horizon);

        // Order: 0 or 2 of 3 active bars is pending, the third one expires it.
        for bars in [vec![above(0)], vec![above(1), above(2)]] {
            let out = run(bars, 10);
            let r = primary(&out, "s");
            assert_eq!(r.outcome, SaksiOutcome::PendingAtDataEnd);
            assert_eq!(r.lifecycle_final, CandidateLifecycle::Armed);
            let c = &out.report.primary_cohort;
            assert_eq!((c.pending_at_data_end, c.unfilled_expired), (1, 0));
            assert_eq!(c.filled_trades, 0);
        }
        let expired = run(vec![above(1), above(2), above(3)], 10);
        assert_eq!(
            primary(&expired, "s").outcome,
            SaksiOutcome::UnfilledExpired
        );

        // Position: open until exactly `horizon` active bars were held.
        let held = |n: i64| bar("AAA", n, 10_050.0, 10_100.0, 9_990.0, 10_050.0);
        let open = run(vec![held(1), held(2)], 3);
        let r = primary(&open, "s");
        assert_eq!(r.outcome, SaksiOutcome::OpenAtDataEnd);
        assert_eq!((r.exit_date, r.r_multiple_net), (None, None));
        assert_eq!(r.net_pnl_idr, Decimal::ZERO);
        let c = &open.report.primary_cohort;
        assert_eq!((c.filled_trades, c.open_at_data_end), (1, 1));
        assert_eq!((c.timeout_closes, c.net_expectancy_r), (0, None));
        assert_eq!((c.win_rate_closed_filled, c.avg_mfe_r), (None, None));
        let closed = run(vec![held(1), held(2), held(3), held(4)], 3);
        let r = primary(&closed, "s");
        assert_eq!(r.outcome, SaksiOutcome::TimeoutClose);
        assert_eq!((r.exit_date, r.bars_held), (Some(day(3)), 3));
    }

    #[test]
    fn limit_order_fills_on_the_last_valid_bar_and_never_after_it() {
        let above = |n| bar("AAA", n, 10_150.0, 10_300.0, 10_100.0, 10_200.0);
        let touch = |n| bar("AAA", n, 10_100.0, 10_150.0, 9_990.0, 10_050.0);
        let run = |bars, valid_until: i64| {
            let mut rec = allowed("s", "AAA", 0, BIG, 10);
            rec.research.candidate.as_mut().unwrap().valid_until = day(valid_until);
            primary(&sim(&[rec], bars, &test_rules(), 10), "s").fill_date
        };
        // expiry_bars = 3
        assert_eq!(run(vec![above(1), above(2), touch(3)], 9), Some(day(3)));
        assert_eq!(run(vec![above(1), above(2), above(3), touch(4)], 9), None);
        // valid_until is inclusive
        assert_eq!(run(vec![above(1), touch(2)], 2), Some(day(2)));
        assert_eq!(run(vec![above(1), touch(3)], 2), None);
    }

    #[test]
    fn fill_bar_takes_the_stop_but_never_the_target() {
        let run = |bars| sim(&[allowed("s", "AAA", 0, BIG, 10)], bars, &test_rules(), 10);
        let sl = run(vec![bar("AAA", 1, 10_050.0, 10_100.0, 9_450.0, 9_600.0)]);
        assert_eq!(primary(&sl, "s").outcome, SaksiOutcome::StopLossHit);
        assert_eq!(primary(&sl, "s").exit_date, Some(day(1)));
        let tp = run(vec![bar("AAA", 1, 10_050.0, 11_200.0, 9_990.0, 10_900.0)]);
        assert_eq!(primary(&tp, "s").outcome, SaksiOutcome::OpenAtDataEnd);
    }

    #[test]
    fn aud_saksi_09_primary_uses_the_risk_lot_size() {
        let map = bar_map(vec![bar("AAA", 1, 10_050.0, 10_100.0, 9_990.0, 10_050.0)]);
        let run = |lots: Decimal, decision| {
            let mut rec = allowed("s", "AAA", 0, BIG, 10);
            rec.risk.risk_decision = decision;
            rec.risk.lot_size_calculated = lots;
            try_sim(&[rec], &map, &test_profiles(&map), &test_rules(), 10)
        };
        let out = run(dec!(0.10), RiskDecision::Allow).unwrap();
        let r = primary(&out, "s");
        assert_eq!((r.lots, r.shares), (dec!(0.10), dec!(10)));
        assert!(run(Decimal::ZERO, RiskDecision::Allow).is_err());
        // The 1-lot reference unit only exists for rejected counterfactuals.
        let rejected = run(Decimal::ZERO, RiskDecision::Reject).unwrap();
        assert_eq!(rejected.results[0].lots, Decimal::ONE);
    }

    #[test]
    fn aud_saksi_11_excursion_stops_at_the_gap_exit() {
        let out = sim(
            &[allowed("s", "AAA", 0, [10_000.0, 9_500.0, 12_000.0], 10)],
            vec![
                bar("AAA", 1, 10_000.0, 10_000.0, 9_990.0, 10_000.0),
                bar("AAA", 2, 9_200.0, 10_900.0, 8_000.0, 10_800.0),
            ],
            &test_rules(),
            10,
        );
        let r = primary(&out, "s");
        assert_eq!(r.outcome, SaksiOutcome::GapThroughSl);
        assert_eq!(r.exit_price, Some(dec!(9_200)));
        assert_eq!(r.mfe_r, Some(0.0));
        assert!(close_to(r.mae_r.unwrap(), -1.6));
    }

    #[test]
    fn cohort_expectancy_and_drawdown_use_closed_trades_only() {
        // win, loss, loss (each closed before the next decision), then a frozen position.
        let recs = [
            allowed("a", "AAA", 0, BIG, 10),
            allowed("b", "BBB", 3, BIG, 10),
            allowed("c", "CCC", 6, BIG, 10),
            allowed("d", "DDD", 9, BIG, 10),
        ];
        let fill = |t, n| bar(t, n, 10_050.0, 10_100.0, 9_990.0, 10_050.0);
        let mut frozen = fill("DDD", 11);
        frozen.data_quality = DataQuality::Stale;
        let bars = vec![
            fill("AAA", 1),
            bar("AAA", 2, 10_100.0, 11_100.0, 10_050.0, 11_000.0),
            fill("BBB", 4),
            bar("BBB", 5, 9_900.0, 9_950.0, 9_450.0, 9_600.0),
            fill("CCC", 7),
            bar("CCC", 8, 9_900.0, 9_950.0, 9_450.0, 9_600.0),
            fill("DDD", 10),
            frozen,
        ];
        let out = sim(&recs, bars, &test_rules(), 10);
        let c = &out.report.primary_cohort;
        assert_eq!((c.filled_trades, c.tp_hits, c.sl_hits), (4, 1, 2));
        assert_eq!(c.frozen_suspended_stale_mark, 1);
        let r = |id| primary(&out, id).r_multiple_net.unwrap();
        assert!(r("a") > 0.0 && r("b") < 0.0 && r("c") < 0.0);
        let mean = (r("a") + r("b") + r("c")) / 3.0;
        assert!(close_to(c.net_expectancy_r.unwrap(), mean));
        assert!(close_to(c.win_rate_closed_filled.unwrap(), 1.0 / 3.0));
        assert!(close_to(c.max_drawdown_r, -(r("b") + r("c"))));
    }
}
