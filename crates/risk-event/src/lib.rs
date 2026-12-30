use aiges_domain::{
    Availability, CorporateActionEvent, CostModel, DailyBar, Decimal, EvaluatedResearchRecord,
    EventAssessment, EventDecision, EventGateConfig, MarketProfile, PointInTime, ResearchDecision,
    ResearchOutput, RiskAssessment, RiskDecision, RiskMasterRules,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal_macros::dec;

pub mod event_gate_v1;
pub mod gapcal;
pub mod manual_order;
pub mod portfolio;
pub mod signal_card;
pub mod tier1;

pub use aiges_domain::{evaluate_market_clock, MarketClockAssessment, DEFERRED_NO_PROVIDER};
pub use event_gate_v1::{
    apply_event_gate_to_origin, daily_atr_series, evaluate_event_gate_v1, event_class_for,
    load_event_gate_v1_config, load_event_gate_v1_config_from_str, DailyBarInput, EventClass,
    EventDistance, EventGateOrigin, EventGateV1Assessment, EventGateV1Config,
    EventGateV1Dimensions, EventGateV1Error, EventGateV1Input, EventGateV1Reason,
    EventGateV1ReasonCode, MarketConditionLabel, OriginEventDecision, SessionWindowUtc, ShockCheck,
    EVENT_GATE_FX_CRYPTO_V0_1_PATH, EVENT_GATE_FX_CRYPTO_V0_1_VERSION, EVENT_GATE_V1_LOGIC_VERSION,
    NOT_CONFIGURED,
};
pub use gapcal::{
    calibrate_instrument, nearest_rank_quantile, render_gap_profile_v2_toml, CalibrationBar,
    CalibrationInput, CalibrationOutcome, CROSS_CLOSE_MIN_GAP_SECONDS,
    GAP_CALIBRATION_MIN_OBSERVATIONS,
};
pub use manual_order::{
    assess_manual_order, ConditionState, EventContext, LimitCode, ManualAccountState,
    ManualMarketContext, ManualOrderAssessment, ManualOrderDecision, ManualOrderKind,
    ManualOrderRejection, ManualOrderTicket, ManualOrderWarning, ManualPosition, ManualQuote,
    NearestEvent, OrderConditions, RejectionCode, WarningKind,
};
pub use portfolio::{
    cluster_keys_for, evaluate_daily_loss, evaluate_open_position, evaluate_portfolio_risk,
    horizon_crosses_market_closure, nights_over_horizon, roll_daily_anchor, select_effective_gap,
    swap_debit_per_lot_per_night, swap_stress_per_lot, trading_day_for, AccountPortfolioSnapshot,
    CostModels, DailyLossAssessment, DailyLossStatus, DailyStopState, EffectiveGap, GapCondition,
    GapProfileRef, OpenPositionRisk, PortfolioProposal, PortfolioRiskAssessment,
    PortfolioRiskRequest, PositionRiskBreakdown, REASON_ACCOUNT_SNAPSHOT_STALE,
    REASON_AGGREGATE_RISK_CAPACITY_EXHAUSTED, REASON_ALLOW_PASSED_ALL_PORTFOLIO_LIMITS,
    REASON_CLUSTER_LIMIT_EXCEEDED, REASON_COST_MODEL_UNAVAILABLE, REASON_DAILY_ANCHOR_STALE,
    REASON_DAILY_LOSS_HARD_STOP, REASON_DAILY_LOSS_SOFT_STOP,
    REASON_GAP_PROFILE_UNAVAILABLE_OPEN_POSITION, REASON_OPEN_POSITION_SL_MISSING,
    REASON_REDUCED_BY_AGGREGATE_RISK, REASON_REDUCED_BY_CLUSTER_LIMIT,
    REASON_REDUCED_BY_STRESSED_AGGREGATE, REASON_SOFT_STOP_REOPENED_BY_OWNER,
    REASON_STRESSED_AGGREGATE_BUDGET_EXHAUSTED,
};
pub use signal_card::{
    build_signal_cards, build_trade_proposals, AccountCostBreakdown, AccountRiskInput,
    AutomationLevel, CardField, HypotheticalTradeProposal, InstrumentOrigin, PriceZone,
    ProposalMode, SignalCard, SignalCardAccount, SignalCardBudget, SignalCardDecision,
    SignalCardEntry, SignalCardError, SignalCardExit, SignalCardIdentity, SignalCardInstrument,
    SignalCardRationale, SignalCardRiskAndCost, SignalCardSignal, SignalCardSizing,
    SignalCardTrackRecord, StrategyPromotionStatus, REASON_DAILY_LOSS_STATUS_UNKNOWN,
    REASON_NO_TRAILING_OR_PARTIAL_ACTIVE, REASON_OD21_SUBSTITUTE_UNAVAILABLE,
    REASON_PORTFOLIO_ASSESSMENT_NOT_PROVIDED, REASON_SAKSI_TRACK_RECORD_UNAVAILABLE,
    SIGNAL_CARD_SCHEMA_VERSION, TRADE_PROPOSAL_SCHEMA_VERSION,
};
pub use tier1::{
    compute_net_rr_and_breakeven, evaluate_ewmac_cost_gate, evaluate_tier1_risk,
    evaluate_tier1_risk_with_mode, evaluate_tier1_signal_reversal_ewmac, floor_lot_to_step,
    resolve_fx_rate, AccountRiskSnapshot, CommissionFxOrientation, EwmacCostGateOutcome,
    EwmacTier1Outcome, ExposureBreakdown, InstrumentRiskSpec, OpenPositionExposure, Tier1Proposal,
    Tier1RiskAssessment, EWMAC_EXPECTED_SWAP_NIGHTS, EWMAC_MAX_COST_ATR_RATIO,
    REASON_ACCOUNT_QUOTE_UNAVAILABLE, REASON_ALLOW_PASSED_ALL_TIER1,
    REASON_BELOW_LOT_MIN_EFFECTIVE_LEVERAGE, REASON_BELOW_LOT_MIN_EXPOSURE_CAP,
    REASON_BELOW_LOT_MIN_MARGIN_CAP, REASON_BELOW_LOT_MIN_PLANNED_RISK,
    REASON_BELOW_LOT_MIN_STRESSED_RISK, REASON_COST_EXCEEDS_ATR_LIMIT, REASON_COST_MODEL_ERROR,
    REASON_EVENT_LOCKOUT, REASON_FX_CONVERSION_UNAVAILABLE, REASON_GAP_PROFILE_UNAVAILABLE,
    REASON_INVALID_GEOMETRY, REASON_INVALID_INPUTS, REASON_LIMIT_BREACHED_AT_FINAL_LOT,
    REASON_MISSING_TAKE_PROFIT, REASON_NET_RR_BELOW_MINIMUM, REASON_OD21_SUBSTITUTE_UNDECIDED,
    REASON_REDUCED_BY_EFFECTIVE_LEVERAGE, REASON_REDUCED_BY_EXPOSURE_CAP,
    REASON_REDUCED_BY_MARGIN_CAP, REASON_REDUCED_BY_STRESSED_RISK, REASON_SWAP_UNIT_UNVERIFIED,
    REASON_SYNTHETIC_GAP_PROFILE_REJECTED,
};

/// Portfolio snapshot for Tier 2 Portfolio Risk Control (used in P0-C SAKSI and P2).
#[derive(Debug, Clone)]
pub struct PortfolioState {
    pub equity_idr: Decimal,
    pub open_allocated_capital_idr: Decimal,
    pub open_planned_risk_idr: Decimal,
    pub open_tickers: Vec<String>,
    pub realized_daily_pnl_idr: Decimal,
    pub floating_daily_pnl_idr: Decimal,
}

impl PortfolioState {
    pub fn empty(equity_idr: Decimal) -> Self {
        Self {
            equity_idr,
            open_allocated_capital_idr: Decimal::ZERO,
            open_planned_risk_idr: Decimal::ZERO,
            open_tickers: Vec::new(),
            realized_daily_pnl_idr: Decimal::ZERO,
            floating_daily_pnl_idr: Decimal::ZERO,
        }
    }

    pub fn total_daily_pnl_idr(&self) -> Decimal {
        self.realized_daily_pnl_idr + self.floating_daily_pnl_idr
    }
}

/// Tier 1 (Research Risk Screening) + Tier 2 (Portfolio Risk Control) evaluation.
/// Strictly separates `capital_allocation`, `margin_utilization`, and `maximum_loss` (risk budget).
/// Never tightens a wide SL to fit sizing — rejects instead (`PRD FR-RISK-06`).
pub fn evaluate_risk(
    research: &ResearchOutput,
    profile: &MarketProfile,
    rules: &RiskMasterRules,
    cost_model: &CostModel,
    portfolio: &PortfolioState,
) -> RiskAssessment {
    let equity = portfolio.equity_idr;
    // Owner decision G-10: `max_margin_utilization_pct` is the ACCOUNT margin limit
    // (maximum total margin across all open positions), never a per-position allocation cap.
    let account_margin_cap_idr = equity * rules.max_margin_utilization_pct;
    let max_trade_risk_budget_idr = equity * rules.max_trade_risk_pct;

    let mut reasons = Vec::new();

    // Tier 2 portfolio daily loss circuit breakers take precedence (Master Risk Controller).
    let daily_loss_pct = if equity > Decimal::ZERO {
        (-portfolio.total_daily_pnl_idr()).max(Decimal::ZERO) / equity
    } else {
        Decimal::ONE
    };
    if daily_loss_pct >= rules.hard_daily_loss_pct {
        reasons.push(format!(
            "Tier-2 HARD daily loss limit breached ({:.2}% >= {:.2}%)",
            (daily_loss_pct * dec!(100)).round_dp(2),
            (rules.hard_daily_loss_pct * dec!(100)).round_dp(2)
        ));
        return empty_risk_assessment(
            RiskDecision::Halt,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }
    if daily_loss_pct >= rules.soft_daily_loss_pct {
        reasons.push(format!(
            "Tier-2 SOFT daily loss limit reached ({:.2}% >= {:.2}%): blocking new entries",
            (daily_loss_pct * dec!(100)).round_dp(2),
            (rules.soft_daily_loss_pct * dec!(100)).round_dp(2)
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }

    // No research candidate -> nothing to size (ResearchDecision remains untouched).
    let Some(cand) = &research.candidate else {
        reasons.push(format!(
            "no candidate to screen (research_decision={})",
            research.research_decision.as_str()
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    };

    // Tier 2 concurrent positions & duplicate exposure guard
    if portfolio.open_tickers.len() >= rules.max_concurrent_positions {
        reasons.push(format!(
            "Tier-2 max concurrent positions reached ({}/{})",
            portfolio.open_tickers.len(),
            rules.max_concurrent_positions
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }
    if portfolio
        .open_tickers
        .iter()
        .any(|t| t == research.symbol.as_str())
    {
        reasons.push(format!(
            "Tier-2 duplicate open position on {}",
            research.symbol
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }

    // Tier 1 Research Risk Screening
    let dir = cand.direction;
    let sl_dist = dir.risk_per_unit(cand.entry_price, cand.stop_loss);
    if !dir.geometry_is_valid(cand.entry_price, cand.stop_loss, cand.take_profit_gross) {
        reasons.push(format!(
            "invalid candidate price geometry for {} (SL must be on the losing side and TP on the winning side of entry)",
            dir.as_str()
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }

    let lot_size = profile.lot_size.max(Decimal::ONE);
    let est_cost_per_share_at_sl =
        match cost_model.roundtrip_cost_for(dir, cand.entry_price, cand.stop_loss, Decimal::ONE) {
            Ok(c) => c,
            Err(e) => {
                reasons.push(format!("cost model error (fail-closed): {e}"));
                return empty_risk_assessment(
                    RiskDecision::Reject,
                    rules,
                    cost_model,
                    equity,
                    account_margin_cap_idr,
                    max_trade_risk_budget_idr,
                    reasons,
                );
            }
        };
    let risk_per_lot = (sl_dist + est_cost_per_share_at_sl) * lot_size;
    // Margin per lot = notional / leverage (IDX leverage 1 => full notional).
    let capital_per_lot = cost_model.margin_required(cand.entry_price * lot_size);

    // rust_decimal panics on division by zero; fail closed on degenerate
    // sizing inputs instead of crashing the worker.
    if cand.entry_price <= Decimal::ZERO
        || capital_per_lot <= Decimal::ZERO
        || risk_per_lot <= Decimal::ZERO
    {
        reasons.push(format!(
            "invalid sizing inputs: entry price {} and risk per lot {} must be positive",
            cand.entry_price, risk_per_lot
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }

    let remaining_account_margin_idr =
        (account_margin_cap_idr - portfolio.open_allocated_capital_idr).max(Decimal::ZERO);
    let effective_alloc_cap = remaining_account_margin_idr;

    let lots_by_risk = floor_lot_to_step(max_trade_risk_budget_idr / risk_per_lot, Decimal::ONE)
        .unwrap_or(Decimal::ZERO);
    let lots_by_alloc = floor_lot_to_step(effective_alloc_cap / capital_per_lot, Decimal::ONE)
        .unwrap_or(Decimal::ZERO);

    if lots_by_risk < Decimal::ONE {
        reasons.push(format!(
            "1 lot risk ({:.0} IDR) exceeds max trade risk budget ({:.0} IDR); SL is NOT tightened",
            risk_per_lot.round_dp(0),
            max_trade_risk_budget_idr.round_dp(0)
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }
    if lots_by_alloc < Decimal::ONE {
        reasons.push(format!(
            "1 lot margin ({:.0} IDR) exceeds available account margin capacity ({:.0} IDR)",
            capital_per_lot.round_dp(0),
            effective_alloc_cap.round_dp(0)
        ));
        return empty_risk_assessment(
            RiskDecision::Reject,
            rules,
            cost_model,
            equity,
            account_margin_cap_idr,
            max_trade_risk_budget_idr,
            reasons,
        );
    }

    let (final_lots, was_reduced) = if lots_by_alloc < lots_by_risk {
        reasons.push(format!(
            "position reduced from {lots_by_risk} lots (risk budget) to {lots_by_alloc} lots (account margin limit)"
        ));
        (lots_by_alloc, true)
    } else {
        (lots_by_risk, false)
    };

    let shares = final_lots * lot_size;
    // Allocated capital is the margin consumed by the position (notional / leverage).
    let allocated_capital_idr = cost_model.margin_required(shares * cand.entry_price);
    let margin_utilization_pct = if equity > Decimal::ZERO {
        (portfolio.open_allocated_capital_idr + allocated_capital_idr) / equity
    } else {
        Decimal::ZERO
    };

    let cost_at_tp = match cost_model.roundtrip_cost_for(
        dir,
        cand.entry_price,
        cand.take_profit_gross,
        shares,
    ) {
        Ok(c) => c,
        Err(e) => {
            reasons.push(format!("cost model error at TP (fail-closed): {e}"));
            return empty_risk_assessment(
                RiskDecision::Reject,
                rules,
                cost_model,
                equity,
                account_margin_cap_idr,
                max_trade_risk_budget_idr,
                reasons,
            );
        }
    };
    let cost_at_sl =
        match cost_model.roundtrip_cost_for(dir, cand.entry_price, cand.stop_loss, shares) {
            Ok(c) => c,
            Err(e) => {
                reasons.push(format!("cost model error at SL (fail-closed): {e}"));
                return empty_risk_assessment(
                    RiskDecision::Reject,
                    rules,
                    cost_model,
                    equity,
                    account_margin_cap_idr,
                    max_trade_risk_budget_idr,
                    reasons,
                );
            }
        };
    let net_tp_idr =
        dir.pnl_per_unit(cand.entry_price, cand.take_profit_gross) * shares - cost_at_tp;
    let planned_risk_idr = sl_dist * shares + cost_at_sl;
    let stressed_risk_idr = sl_dist * rules.gap_stress_multiplier * shares + cost_at_sl;
    let (net_rr, _) = compute_net_rr_and_breakeven(net_tp_idr, planned_risk_idr);

    if net_tp_idr <= Decimal::ZERO || net_rr < rules.min_net_rr {
        reasons.push(format!(
            "net RR after costs ({:.2}) below min_net_rr ({:.2}); net_tp_idr={:.0}",
            net_rr.round_dp(2),
            rules.min_net_rr.round_dp(2),
            net_tp_idr.round_dp(0)
        ));
        return RiskAssessment {
            risk_decision: RiskDecision::Reject,
            rules_version: rules.rules_version.clone(),
            rules_sha256: rules.rules_sha256.clone(),
            cost_model_version: cost_model.version.clone(),
            cost_model_sha256: cost_model.sha256.clone(),
            equity_idr: equity,
            account_margin_cap_idr,
            allocated_capital_idr,
            margin_utilization_pct,
            max_trade_risk_budget_idr,
            planned_risk_idr,
            stressed_risk_idr,
            estimated_roundtrip_cost_idr: cost_at_tp,
            net_tp_idr,
            net_rr,
            lot_size_calculated: final_lots,
            shares_calculated: shares,
            reasons,
        };
    }

    let decision = if was_reduced {
        RiskDecision::Reduce
    } else {
        reasons.push(format!(
            "passed Tier-1 screening & Tier-2 portfolio limits: {final_lots} lots, net_rr={:.2}",
            net_rr.round_dp(2)
        ));
        RiskDecision::Allow
    };

    RiskAssessment {
        risk_decision: decision,
        rules_version: rules.rules_version.clone(),
        rules_sha256: rules.rules_sha256.clone(),
        cost_model_version: cost_model.version.clone(),
        cost_model_sha256: cost_model.sha256.clone(),
        equity_idr: equity,
        account_margin_cap_idr,
        allocated_capital_idr,
        margin_utilization_pct,
        max_trade_risk_budget_idr,
        planned_risk_idr,
        stressed_risk_idr,
        estimated_roundtrip_cost_idr: cost_at_tp,
        net_tp_idr,
        net_rr,
        lot_size_calculated: final_lots,
        shares_calculated: shares,
        reasons,
    }
}

/// Evaluates the Event Gate from the Market Clock assessment and versioned config:
/// - Venue availability from Market Clock (calendar in database); missing calendar is
///   explicit `deferred_no_provider` WARNING, never silently OPEN and never automatic LOCKOUT
/// - Suspension / zero-trade state (`LOCKOUT`)
/// - Unscheduled price shock bar (`LOCKOUT` / `WARNING`) using thresholds from config
/// - Post-ex-date / unverified corporate action (`WARNING`)
/// - Macro economic calendar explicitly reported as `deferred_no_provider`
/// - News metadata explicitly reported as `optional_not_loaded`
pub fn evaluate_event_gate(
    decision_date: NaiveDate,
    decision_time: DateTime<Utc>,
    decision_bar: Option<&DailyBar>,
    profile: &MarketProfile,
    corporate_actions: &[CorporateActionEvent],
    market_clock: &MarketClockAssessment,
    config: &EventGateConfig,
) -> EventAssessment {
    let mut reasons = Vec::new();
    let mut decision = EventDecision::Clear;
    let trading_calendar_status = market_clock.calendar_status.clone();

    match market_clock.availability {
        Some(Availability::Open) => {}
        Some(other) => {
            decision = EventDecision::Lockout;
            reasons.push(market_clock.reason.clone().unwrap_or_else(|| {
                format!("{decision_date} venue availability is {}", other.as_str())
            }));
        }
        None => {
            // FR-EVENT-08: missing calendar/provider is recorded explicitly and fails
            // closed as WARNING without automatic LOCKOUT; availability stays None.
            decision = EventDecision::Warning;
            reasons.push(market_clock.reason.clone().unwrap_or_else(|| {
                format!("venue calendar unavailable for {decision_date}: {DEFERRED_NO_PROVIDER}")
            }));
        }
    }

    if let Some(bar) = decision_bar {
        if bar.has_known_availability_block() {
            decision = EventDecision::Lockout;
            reasons.push(format!(
                "instrument {} has non-open/unverified state ({})",
                bar.symbol,
                bar.availability_label()
            ));
        }
        if bar.has_data_quality_block() {
            decision = EventDecision::Lockout;
            reasons.push(format!(
                "decision_date bar data_quality is {} (not FRESH; fail-closed)",
                bar.data_quality.as_str()
            ));
        }

        // Unscheduled shock detection from measurable price move and intraday range,
        // using versioned thresholds from EventGateConfig (never hardcoded constants).
        // A check that cannot run is reported as WARNING, never as "no shock detected".
        let mut shock_unavailable: Vec<&str> = Vec::new();
        if let Some(prev) = bar.prev_close.filter(|&p| p > Decimal::ZERO) {
            let abs_move_pct = ((bar.close - prev) / prev).abs() * dec!(100);
            if abs_move_pct >= config.shock_move_lockout_pct {
                decision = EventDecision::Lockout;
                reasons.push(format!(
                    "unscheduled shock move detected ({:.2}% >= {:.2}%)",
                    abs_move_pct.round_dp(2),
                    config.shock_move_lockout_pct
                ));
            }
        } else {
            shock_unavailable.push("prev_close");
        }
        match (bar.high, bar.low) {
            (Some(h), Some(l)) if h > Decimal::ZERO && l > Decimal::ZERO => {
                if ((h - l) / l) * dec!(100) >= config.shock_range_warning_pct
                    && decision != EventDecision::Lockout
                {
                    decision = EventDecision::Warning;
                    reasons.push(format!(
                        "elevated intraday range volatility (>= {}%)",
                        config.shock_range_warning_pct
                    ));
                }
            }
            _ => shock_unavailable.push("high/low"),
        }
        if !shock_unavailable.is_empty() {
            if decision == EventDecision::Clear {
                decision = EventDecision::Warning;
            }
            reasons.push(format!(
                "shock_check_unavailable: missing or non-positive {}",
                shock_unavailable.join(", ")
            ));
        }
    } else {
        decision = EventDecision::Lockout;
        reasons.push("missing decision_date market bar (fail-closed)".to_string());
    }

    if profile.has_unverified_corporate_action && decision == EventDecision::Clear {
        decision = EventDecision::Warning;
        reasons.push("unverified corporate action flagged on MarketProfile".to_string());
    }

    for ca in corporate_actions {
        // Point-in-time: an action published after the decision was not known yet.
        // Unknown availability still counts (conservative).
        if ca.timestamps.point_in_time(decision_time) == PointInTime::NotYetAvailable {
            continue;
        }
        if ca.symbol == profile.symbol {
            if let Some(ex) = ca.ex_date {
                let delta = (decision_date - ex).num_days().abs();
                if delta <= 5 && decision == EventDecision::Clear {
                    decision = EventDecision::Warning;
                    reasons.push(format!(
                        "within 5 days of corporate action {} (ex_date={}, post_ex_rev={})",
                        ca.form_code, ex, ca.is_post_ex_revision
                    ));
                }
            }
        }
    }

    if reasons.is_empty() {
        reasons.push("venue trading calendar open, no suspension/shock detected".to_string());
    }

    EventAssessment {
        event_decision: decision,
        trading_calendar_status,
        macro_calendar_status: "deferred_no_provider".to_string(),
        news_metadata_status: "optional_not_loaded".to_string(),
        reasons,
    }
}

/// Combines Research, Risk, and Event decisions into a single record WITHOUT overwriting
/// `research.research_decision`, preserving rejected candidates for SAKSI counterfactual evaluation.
pub fn combine_decisions(
    research: ResearchOutput,
    risk: RiskAssessment,
    event: EventAssessment,
) -> EvaluatedResearchRecord {
    let is_candidate = research.research_decision == ResearchDecision::SignalCandidate;
    let risk_ok = matches!(
        risk.risk_decision,
        RiskDecision::Allow | RiskDecision::Reduce
    );
    let event_ok = matches!(
        event.event_decision,
        EventDecision::Clear | EventDecision::Warning
    );

    let eligible_for_saksi_primary = is_candidate && risk_ok && event_ok;
    let counterfactual_eligible = is_candidate && !eligible_for_saksi_primary;

    EvaluatedResearchRecord {
        research,
        risk,
        event,
        eligible_for_saksi_primary,
        counterfactual_eligible,
    }
}

fn empty_risk_assessment(
    decision: RiskDecision,
    rules: &RiskMasterRules,
    cost_model: &CostModel,
    equity_idr: Decimal,
    account_margin_cap_idr: Decimal,
    max_trade_risk_budget_idr: Decimal,
    reasons: Vec<String>,
) -> RiskAssessment {
    RiskAssessment {
        risk_decision: decision,
        rules_version: rules.rules_version.clone(),
        rules_sha256: rules.rules_sha256.clone(),
        cost_model_version: cost_model.version.clone(),
        cost_model_sha256: cost_model.sha256.clone(),
        equity_idr,
        account_margin_cap_idr,
        allocated_capital_idr: Decimal::ZERO,
        margin_utilization_pct: Decimal::ZERO,
        max_trade_risk_budget_idr,
        planned_risk_idr: Decimal::ZERO,
        stressed_risk_idr: Decimal::ZERO,
        estimated_roundtrip_cost_idr: Decimal::ZERO,
        net_tp_idr: Decimal::ZERO,
        net_rr: Decimal::ZERO,
        lot_size_calculated: Decimal::ZERO,
        shares_calculated: Decimal::ZERO,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{
        Availability, DataQuality, Direction, EntryMode, ListingId, MarketContextSnapshot,
        MarketRegimeState, PriceAdjustmentBasis, ResearchCandidate, Symbol, TimestampSet,
        VenueCalendar, VenueCalendarDay, VenueId, VenueSegment,
        AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE,
    };
    use rust_decimal_macros::dec;

    const RULES_TOML: &str = include_str!("../../../config/master_rules.idx_exploratory_p0.toml");
    const COST_TOML: &str = include_str!("../../../config/cost_model.idx_exploratory_v0_2.toml");
    const EVENT_GATE_TOML: &str =
        include_str!("../../../config/event_gate.idx_exploratory_v0_1.toml");
    const TEST_DECISION_TIME: &str = "2026-12-18T00:00:00Z";

    fn test_rules() -> RiskMasterRules {
        aiges_domain::load_master_rules_from_str(RULES_TOML).expect("repo rules config must load")
    }

    fn test_cost_model() -> CostModel {
        aiges_domain::load_cost_model_from_str(COST_TOML).expect("repo cost config must load")
    }

    fn test_event_config() -> EventGateConfig {
        aiges_domain::load_event_gate_config_from_str(EVENT_GATE_TOML)
            .expect("repo event gate config must load")
    }

    fn test_decision_time() -> DateTime<Utc> {
        aiges_domain::utc_from_text(TEST_DECISION_TIME).unwrap()
    }

    fn test_listing() -> ListingId {
        ListingId::new("bei:IDX:BBCA:MB").unwrap()
    }

    fn test_calendar_day(y: i32, m: u32, d: u32, availability: Availability) -> VenueCalendarDay {
        VenueCalendarDay {
            calendar_date: NaiveDate::from_ymd_opt(y, m, d).unwrap(),
            availability,
            note: Some("unit_test_fixture".to_string()),
            sessions: vec![],
        }
    }

    fn test_idx_calendar() -> VenueCalendar {
        VenueCalendar {
            calendar_id: "test-idx-calendar".to_string(),
            venue_id: VenueId::new("IDX").unwrap(),
            calendar_version: "v1".to_string(),
            source: "legacy_hardcoded_unverified".to_string(),
            source_status: "legacy_hardcoded_unverified".to_string(),
            valid_from: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            valid_to: NaiveDate::from_ymd_opt(2021, 12, 31).unwrap(),
            recorded_at: aiges_domain::utc_from_text("2020-01-01T00:00:00Z").unwrap(),
            days: vec![
                test_calendar_day(2021, 1, 2, Availability::Closed),
                test_calendar_day(2021, 1, 4, Availability::Open),
                test_calendar_day(2021, 2, 5, Availability::Open),
                test_calendar_day(2021, 2, 12, Availability::Holiday),
            ],
        }
    }

    fn open_clock(decision_date: NaiveDate) -> MarketClockAssessment {
        let venue = VenueId::new("IDX").unwrap();
        evaluate_market_clock(
            &test_listing(),
            Some(&venue),
            decision_date,
            aiges_domain::utc_from_text(TEST_DECISION_TIME).unwrap(),
            &[test_idx_calendar()],
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn test_decision_bar(
        decision_date: NaiveDate,
        prev_close: Option<Decimal>,
        high: Option<Decimal>,
        low: Option<Decimal>,
        close: Decimal,
        data_quality: DataQuality,
        availability: Option<Availability>,
        availability_note: Option<&str>,
    ) -> DailyBar {
        DailyBar {
            listing_id: test_listing(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            trade_date: decision_date,
            prev_close,
            open: None,
            high,
            low,
            close,
            change: Some(Decimal::ZERO),
            volume: Some(1_000),
            value: Some(dec!(34_000_000)),
            frequency: Some(10),
            offer: Some(dec!(34_025)),
            offer_volume: Some(100),
            bid: Some(dec!(34_000)),
            bid_volume: Some(100),
            remarks: None,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability,
            availability_note: availability_note.map(str::to_string),
            data_quality,
            source_product: "test".to_string(),
            source_file: "test.txt".to_string(),
            timestamps: TimestampSet::received(
                aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
            ),
        }
    }

    fn test_profile() -> MarketProfile {
        let spec = aiges_domain::load_market_profile_spec_from_str(include_str!(
            "../../../config/market_profile.idx_equity_v0_1.toml"
        ))
        .expect("repo market profile config must load");
        MarketProfile::from_spec(
            &spec,
            ListingId::new("bei:IDX:BBCA:MB").unwrap(),
            Symbol::new("BBCA").unwrap(),
            None,
            NaiveDate::from_ymd_opt(2021, 1, 1).unwrap(),
            None,
            aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            false,
        )
    }

    fn sample_candidate_output(entry: Decimal, sl: Decimal, tp: Decimal) -> ResearchOutput {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        ResearchOutput {
            signal_id: "sig-test".to_string(),
            decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            listing_id: ListingId::new(&format!("bei:IDX:{}:MB", "BBCA")).unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            decision_date: d,
            engine_version: "test".to_string(),
            pattern_id: "TEST".to_string(),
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
                expiry_bars: 5,
                valid_until: d,
            }),
            supporting_evidence: vec![],
            opposing_evidence: vec![],
            market_context: MarketContextSnapshot {
                trade_date: d,
                decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
                ihsg_close: Some(dec!(6150)),
                ihsg_sma: Some(dec!(6050)),
                ihsg_regime: MarketRegimeState::Uptrend,
                top_movers_derived: vec![],
                context_note: "test".to_string(),
            },
        }
    }

    #[test]
    fn separates_allocation_cap_from_risk_budget_and_preserves_rejected_candidate() {
        let rules = test_rules();
        let cost = test_cost_model();
        let profile = test_profile();

        // Equity 100M IDR -> 30% allocation cap = 30M IDR, 1% risk budget = 1M IDR (distinct!)
        let port = PortfolioState::empty(dec!(100_000_000));

        // Tight 2.0 gross RR on 2.9% stop: 60 bps IDX round-trip costs drag net RR to ~1.49 < 1.50 -> REJECT!
        let tight_gross = sample_candidate_output(dec!(34_000), dec!(33_000), dec!(36_000));
        let tight_risk = evaluate_risk(&tight_gross, &profile, &rules, &cost, &port);
        assert_eq!(tight_risk.risk_decision, RiskDecision::Reject);
        assert!(tight_risk.net_rr < rules.min_net_rr);

        // Net-positive target (36,500): net RR ~1.90 >= 1.50 -> ALLOW
        let research = sample_candidate_output(dec!(34_000), dec!(33_000), dec!(36_500));
        let risk = evaluate_risk(&research, &profile, &rules, &cost, &port);
        assert_eq!(risk.account_margin_cap_idr, dec!(30_000_000));
        assert_eq!(risk.max_trade_risk_budget_idr, dec!(1_000_000));
        assert_eq!(risk.risk_decision, RiskDecision::Allow);
        assert!(risk.lot_size_calculated >= Decimal::ONE);
        assert!(risk.stressed_risk_idr > risk.planned_risk_idr);
        assert!(risk.net_tp_idr > Decimal::ZERO);
        assert!(risk.net_rr >= rules.min_net_rr);

        // Wide SL: 1 lot risk = 15,000 * 100 = 1.5M IDR > 1M risk budget -> REJECT (never tighten SL)
        // AND combined record preserves SIGNAL_CANDIDATE + counterfactual_eligible = true!
        let wide_sl_research = sample_candidate_output(dec!(34_000), dec!(19_000), dec!(64_000));
        let wide_risk = evaluate_risk(&wide_sl_research, &profile, &rules, &cost, &port);
        assert_eq!(wide_risk.risk_decision, RiskDecision::Reject);
        let ev = EventAssessment {
            event_decision: EventDecision::Clear,
            trading_calendar_status: "open_trading_day".to_string(),
            macro_calendar_status: "deferred_no_provider".to_string(),
            news_metadata_status: "optional_not_loaded".to_string(),
            reasons: vec![],
        };
        let combined = combine_decisions(wide_sl_research, wide_risk, ev);
        assert_eq!(
            combined.research.research_decision,
            ResearchDecision::SignalCandidate
        );
        assert!(!combined.eligible_for_saksi_primary);
        assert!(combined.counterfactual_eligible);
    }

    #[test]
    fn tier2_hard_daily_loss_halts_entries() {
        let rules = test_rules();
        let cost = test_cost_model();
        let profile = test_profile();
        let mut port = PortfolioState::empty(dec!(100_000_000));
        port.realized_daily_pnl_idr = dec!(-3_500_000);
        port.floating_daily_pnl_idr = dec!(-2_000_000); // -5.5% >= 5% hard stop
        let research = sample_candidate_output(dec!(34_000), dec!(33_000), dec!(36_000));
        let risk = evaluate_risk(&research, &profile, &rules, &cost, &port);
        assert_eq!(risk.risk_decision, RiskDecision::Halt);
    }

    #[test]
    fn short_candidate_geometry_and_risk_mirror_long() {
        let rules = test_rules();
        let cost = test_cost_model();
        let profile = test_profile();
        let port = PortfolioState::empty(dec!(100_000_000));
        let as_short = |entry: Decimal, sl: Decimal, tp: Decimal| {
            let mut r = sample_candidate_output(entry, sl, tp);
            let c = r.candidate.as_mut().unwrap();
            c.direction = Direction::Short;
            c.entry_zone_low = entry;
            c.entry_zone_high = entry + dec!(25);
            r
        };

        // Short: SL above entry, TP below. Same distances as the long ALLOW case above.
        let short = evaluate_risk(
            &as_short(dec!(34_000), dec!(35_000), dec!(31_500)),
            &profile,
            &rules,
            &cost,
            &port,
        );
        assert_eq!(
            short.risk_decision,
            RiskDecision::Allow,
            "{:?}",
            short.reasons
        );
        assert!(short.lot_size_calculated >= Decimal::ONE);
        assert!(short.planned_risk_idr > Decimal::ZERO);
        assert!(short.net_tp_idr > Decimal::ZERO);
        let shares = short.shares_calculated;
        let expected_net_tp = dec!(2_500) * shares
            - cost
                .roundtrip_cost_for(Direction::Short, dec!(34_000), dec!(31_500), shares)
                .unwrap();
        assert_eq!(short.net_tp_idr, expected_net_tp);
        let expected_planned = dec!(1_000) * shares
            + cost
                .roundtrip_cost_for(Direction::Short, dec!(34_000), dec!(35_000), shares)
                .unwrap();
        assert_eq!(short.planned_risk_idr, expected_planned);

        // Long-shaped levels on a short candidate are invalid geometry.
        let wrong = evaluate_risk(
            &as_short(dec!(34_000), dec!(33_000), dec!(36_500)),
            &profile,
            &rules,
            &cost,
            &port,
        );
        assert_eq!(wrong.risk_decision, RiskDecision::Reject);
        assert!(wrong.reasons.iter().any(|r| r.contains("SHORT")));
    }

    #[test]
    fn allocation_cap_lots_round_down_not_up_or_nearest() {
        let rules = test_rules();
        let cost = test_cost_model();
        let profile = test_profile();
        let port = PortfolioState::empty(dec!(100_000_000));

        // Allocation cap 30M / (34,000 * 100) = 8.8235... lots -> floor 8.
        // Risk budget 1M / ((900 + 200.85) * 100) = 9.08... lots -> floor 9.
        // Allocation binds; ceil/nearest would wrongly pick 9 lots.
        let research = sample_candidate_output(dec!(34_000), dec!(33_100), dec!(36_500));
        let risk = evaluate_risk(&research, &profile, &rules, &cost, &port);

        assert_eq!(
            risk.risk_decision,
            RiskDecision::Reduce,
            "{:?}",
            risk.reasons
        );
        assert_eq!(risk.lot_size_calculated, dec!(8));
        assert_eq!(risk.shares_calculated, dec!(800));
        assert_eq!(risk.allocated_capital_idr, dec!(27_200_000));
        assert!(
            risk.reasons.iter().any(|r| r
                .contains("reduced from 9 lots (risk budget) to 8 lots (account margin limit)")),
            "{:?}",
            risk.reasons
        );
    }

    #[test]
    fn g10_account_margin_limit_applies_to_total_open_exposure_not_per_position() {
        // Owner decision G-10 (ADR-032): `max_margin_utilization_pct` (0.30) is the ACCOUNT
        // margin limit — total margin across ALL open positions — not a per-position cap.
        // Deliberate behavior change vs. pre-G-10 sizing, same inputs both ways:
        // equity 100M, open allocated capital 20M, candidate entry 34,000 / SL 33,100 / TP 36,500:
        //   BEFORE G-10 (per-position allocation cap 30% = 30M, margin ceiling 100%):
        //     effective cap = min(30M, 100M - 20M) = 30M -> floor(30M / 3.4M) = 8 lots
        //     -> 800 shares, allocated 27,200,000, total margin utilization 47.2%.
        //   AFTER G-10 (account margin limit 30% = 30M total):
        //     remaining capacity = 30M - 20M = 10M -> floor(10M / 3.4M) = 2 lots
        //     -> 200 shares, allocated 6,800,000, total margin utilization 26.8%.
        let rules = test_rules();
        let cost = test_cost_model();
        let profile = test_profile();
        let mut port = PortfolioState::empty(dec!(100_000_000));
        port.open_allocated_capital_idr = dec!(20_000_000);
        port.open_tickers = vec!["AALI".to_string()];

        let research = sample_candidate_output(dec!(34_000), dec!(33_100), dec!(36_500));
        let risk = evaluate_risk(&research, &profile, &rules, &cost, &port);

        assert_eq!(risk.account_margin_cap_idr, dec!(30_000_000));
        assert_eq!(
            risk.risk_decision,
            RiskDecision::Reduce,
            "{:?}",
            risk.reasons
        );
        assert_eq!(risk.lot_size_calculated, dec!(2));
        assert_eq!(risk.shares_calculated, dec!(200));
        assert_eq!(risk.allocated_capital_idr, dec!(6_800_000));
        assert_eq!(risk.margin_utilization_pct, dec!(0.268));
        assert!(
            risk.reasons.iter().any(|r| r
                .contains("reduced from 9 lots (risk budget) to 2 lots (account margin limit)")),
            "{:?}",
            risk.reasons
        );

        // The account margin limit is shared: once open exposure already reaches 30M,
        // there is zero remaining margin capacity and the candidate is rejected.
        let mut at_limit = PortfolioState::empty(dec!(100_000_000));
        at_limit.open_allocated_capital_idr = dec!(30_000_000);
        at_limit.open_tickers = vec!["AALI".to_string()];
        let rejected = evaluate_risk(&research, &profile, &rules, &cost, &at_limit);
        assert_eq!(rejected.risk_decision, RiskDecision::Reject);
        assert_eq!(rejected.lot_size_calculated, Decimal::ZERO);
        assert!(
            rejected
                .reasons
                .iter()
                .any(|r| r.contains("exceeds available account margin capacity")),
            "{:?}",
            rejected.reasons
        );

        // Config version + content hashes are recorded on every RiskAssessment (ADR-032).
        assert_eq!(risk.rules_version, rules.rules_version);
        assert_eq!(risk.rules_sha256, rules.rules_sha256);
        assert_eq!(risk.rules_sha256, aiges_domain::config_sha256(RULES_TOML));
        assert_eq!(risk.cost_model_version, cost.version);
        assert_eq!(risk.cost_model_sha256, cost.sha256);
        assert_eq!(
            risk.cost_model_sha256,
            aiges_domain::config_sha256(COST_TOML)
        );
    }

    #[test]
    fn margin_requirement_divides_notional_by_leverage() {
        let rules = test_rules();
        let mut cost = test_cost_model();
        let profile = test_profile();
        let port = PortfolioState::empty(dec!(100_000_000));
        let research = sample_candidate_output(dec!(34_000), dec!(33_100), dec!(36_500));

        // Leverage 1 (IDX): margin per lot = 34,000 * 100 = 3,400,000 IDR;
        // 30M cap / 3.4M = 8 lots while risk budget allows 9 -> Reduce 8 lots.
        let idx = evaluate_risk(&research, &profile, &rules, &cost, &port);
        assert_eq!(idx.risk_decision, RiskDecision::Reduce);
        assert_eq!(idx.lot_size_calculated, dec!(8));
        assert_eq!(idx.allocated_capital_idr, dec!(27_200_000));

        // Leverage 100: margin per lot = 3,400,000 / 100 = 34,000 IDR;
        // 30M cap / 34,000 = 882 lots, so risk budget binds at 9 lots -> Allow 9.
        // Margin allocated = 900 * 34,000 / 100 = 306,000; utilization = 0.00306.
        cost.margin_leverage = dec!(100);
        let leveraged = evaluate_risk(&research, &profile, &rules, &cost, &port);
        assert_eq!(
            leveraged.risk_decision,
            RiskDecision::Allow,
            "{:?}",
            leveraged.reasons
        );
        assert_eq!(leveraged.lot_size_calculated, dec!(9));
        assert_eq!(leveraged.allocated_capital_idr, dec!(306_000));
        assert_eq!(leveraged.margin_utilization_pct, dec!(0.00306));
    }

    #[test]
    fn zero_entry_price_is_rejected_instead_of_dividing_by_zero() {
        let rules = test_rules();
        let cost = test_cost_model();
        let profile = test_profile();
        let port = PortfolioState::empty(dec!(100_000_000));

        let research = sample_candidate_output(dec!(0), dec!(-100), dec!(1_000));
        let risk = evaluate_risk(&research, &profile, &rules, &cost, &port);

        assert_eq!(risk.risk_decision, RiskDecision::Reject);
        assert_eq!(risk.lot_size_calculated, Decimal::ZERO);
        assert!(
            risk.reasons
                .iter()
                .any(|r| r.contains("invalid sizing inputs")),
            "{:?}",
            risk.reasons
        );
    }

    #[test]
    fn event_gate_locks_out_stale_or_gap_decision_bar() {
        let decision_date = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let profile = test_profile();
        let clock = open_clock(decision_date);
        let config = test_event_config();
        let bar_with_quality = |quality: DataQuality| {
            test_decision_bar(
                decision_date,
                Some(dec!(34_000)),
                Some(dec!(34_300)),
                Some(dec!(33_700)),
                dec!(34_000),
                quality,
                None,
                None,
            )
        };

        let fresh = evaluate_event_gate(
            decision_date,
            test_decision_time(),
            Some(&bar_with_quality(DataQuality::Fresh)),
            &profile,
            &[],
            &clock,
            &config,
        );
        assert_eq!(
            fresh.event_decision,
            EventDecision::Clear,
            "{:?}",
            fresh.reasons
        );
        assert_eq!(fresh.trading_calendar_status, "open_trading_day");

        for quality in [DataQuality::Stale, DataQuality::Gap] {
            let locked = evaluate_event_gate(
                decision_date,
                test_decision_time(),
                Some(&bar_with_quality(quality)),
                &profile,
                &[],
                &clock,
                &config,
            );
            assert_eq!(
                locked.event_decision,
                EventDecision::Lockout,
                "{} must lock out: {:?}",
                quality.as_str(),
                locked.reasons
            );
            assert!(locked
                .reasons
                .iter()
                .any(|r| r.contains("data_quality") && r.contains(quality.as_str())));
        }

        // Data-quality lockout remains independent from availability semantics.
        let mut suspended = bar_with_quality(DataQuality::Fresh);
        suspended.availability = Some(Availability::HaltSuspended);
        let suspended_out = evaluate_event_gate(
            decision_date,
            test_decision_time(),
            Some(&suspended),
            &profile,
            &[],
            &clock,
            &config,
        );
        assert_eq!(suspended_out.event_decision, EventDecision::Lockout);
        assert!(suspended_out
            .reasons
            .iter()
            .any(|r| r.contains("HALT_SUSPENDED")));
        let _ = AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE;
    }

    #[test]
    fn market_clock_missing_calendar_is_none_deferred_no_provider_not_open() {
        let listing = test_listing();
        let venue = VenueId::new("IDX").unwrap();
        let decision_date = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let decision_time = aiges_domain::utc_from_text(TEST_DECISION_TIME).unwrap();

        // No calendar at all.
        let missing =
            evaluate_market_clock(&listing, Some(&venue), decision_date, decision_time, &[]);
        assert_eq!(missing.availability, None, "must never default to OPEN");
        assert_eq!(missing.calendar_status, DEFERRED_NO_PROVIDER);
        assert!(missing
            .reason
            .as_deref()
            .unwrap_or("")
            .contains("deferred_no_provider"));

        // Unknown venue for the listing.
        let no_venue = evaluate_market_clock(&listing, None, decision_date, decision_time, &[]);
        assert_eq!(no_venue.availability, None);
        assert_eq!(no_venue.calendar_status, DEFERRED_NO_PROVIDER);

        // Calendar exists but does not cover this date (validity window or missing day row).
        let calendar = test_idx_calendar();
        let outside_window = evaluate_market_clock(
            &listing,
            Some(&venue),
            NaiveDate::from_ymd_opt(2026, 2, 27).unwrap(),
            decision_time,
            std::slice::from_ref(&calendar),
        );
        assert_eq!(outside_window.availability, None);
        assert_eq!(outside_window.calendar_status, DEFERRED_NO_PROVIDER);
        let missing_day = evaluate_market_clock(
            &listing,
            Some(&venue),
            NaiveDate::from_ymd_opt(2021, 3, 1).unwrap(),
            decision_time,
            &[calendar],
        );
        assert_eq!(missing_day.availability, None);
        assert_eq!(missing_day.calendar_status, DEFERRED_NO_PROVIDER);

        // Event Gate records explicit WARNING (not Clear/OPEN, not automatic Lockout).
        let bar = test_decision_bar(
            decision_date,
            Some(dec!(34_000)),
            Some(dec!(34_300)),
            Some(dec!(33_700)),
            dec!(34_000),
            DataQuality::Fresh,
            None,
            None,
        );
        let event = evaluate_event_gate(
            decision_date,
            test_decision_time(),
            Some(&bar),
            &test_profile(),
            &[],
            &missing,
            &test_event_config(),
        );
        assert_eq!(event.event_decision, EventDecision::Warning);
        assert_eq!(event.trading_calendar_status, DEFERRED_NO_PROVIDER);
        assert!(event
            .reasons
            .iter()
            .any(|r| r.contains("deferred_no_provider")));
    }

    #[test]
    fn market_clock_holiday_and_weekend_lock_out_event_gate() {
        let config = test_event_config();
        let profile = test_profile();

        for (date, expected_availability) in [
            (
                NaiveDate::from_ymd_opt(2021, 2, 12).unwrap(),
                Availability::Holiday,
            ),
            (
                NaiveDate::from_ymd_opt(2021, 1, 2).unwrap(),
                Availability::Closed,
            ),
        ] {
            let clock = open_clock(date);
            assert_eq!(clock.availability, Some(expected_availability));
            assert_eq!(clock.calendar_status, "closed_holiday_or_weekend");
            let bar = test_decision_bar(
                date,
                Some(dec!(34_000)),
                Some(dec!(34_300)),
                Some(dec!(33_700)),
                dec!(34_000),
                DataQuality::Fresh,
                None,
                None,
            );
            let event = evaluate_event_gate(
                date,
                test_decision_time(),
                Some(&bar),
                &profile,
                &[],
                &clock,
                &config,
            );
            assert_eq!(
                event.event_decision,
                EventDecision::Lockout,
                "{date} {expected_availability:?} must lock out: {:?}",
                event.reasons
            );
            assert_eq!(event.trading_calendar_status, "closed_holiday_or_weekend");
            assert!(event
                .reasons
                .iter()
                .any(|r| r.contains(expected_availability.as_str())));
        }
    }

    #[test]
    fn market_clock_uses_decision_time_not_system_clock_and_selects_latest_known_version() {
        let listing = test_listing();
        let venue = VenueId::new("IDX").unwrap();
        let decision_date = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();

        let mut early = test_idx_calendar();
        early.recorded_at = aiges_domain::utc_from_text("2026-12-15T00:00:00Z").unwrap();

        // decision_time BEFORE recorded_at -> calendar is not yet known: deferred, None.
        let before = evaluate_market_clock(
            &listing,
            Some(&venue),
            decision_date,
            aiges_domain::utc_from_text("2026-12-14T23:59:59Z").unwrap(),
            &[early.clone()],
        );
        assert_eq!(before.availability, None);
        assert_eq!(before.calendar_status, DEFERRED_NO_PROVIDER);

        // At/after recorded_at -> visible and OPEN.
        let at = evaluate_market_clock(
            &listing,
            Some(&venue),
            decision_date,
            aiges_domain::utc_from_text("2026-12-15T00:00:00Z").unwrap(),
            &[early.clone()],
        );
        assert_eq!(at.availability, Some(Availability::Open));

        // Two versions: a later-recorded version flips the day to HOLIDAY and is only
        // selected once decision_time reaches its recorded_at.
        let mut later = early.clone();
        later.calendar_id = "test-idx-calendar-v2".to_string();
        later.calendar_version = "v2".to_string();
        later.recorded_at = aiges_domain::utc_from_text("2026-12-20T00:00:00Z").unwrap();
        later.days = vec![test_calendar_day(2021, 2, 5, Availability::Holiday)];

        let picks_v1 = evaluate_market_clock(
            &listing,
            Some(&venue),
            decision_date,
            aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            &[early.clone(), later.clone()],
        );
        assert_eq!(picks_v1.availability, Some(Availability::Open));
        assert_eq!(picks_v1.calendar_version.as_deref(), Some("v1"));

        let picks_v2 = evaluate_market_clock(
            &listing,
            Some(&venue),
            decision_date,
            aiges_domain::utc_from_text("2026-12-21T00:00:00Z").unwrap(),
            &[early, later],
        );
        assert_eq!(picks_v2.availability, Some(Availability::Holiday));
        assert_eq!(picks_v2.calendar_version.as_deref(), Some("v2"));
    }

    #[test]
    fn event_gate_shock_thresholds_are_read_from_config() {
        let decision_date = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let profile = test_profile();
        let clock = open_clock(decision_date);

        // 16% single-day move: legacy 15% config locks out; a 20% config does not.
        let move_bar = test_decision_bar(
            decision_date,
            Some(dec!(100)),
            Some(dec!(102)),
            Some(dec!(100)),
            dec!(116),
            DataQuality::Fresh,
            None,
            None,
        );
        let legacy = test_event_config();
        let locked = evaluate_event_gate(
            decision_date,
            test_decision_time(),
            Some(&move_bar),
            &profile,
            &[],
            &clock,
            &legacy,
        );
        assert_eq!(locked.event_decision, EventDecision::Lockout);
        assert!(locked.reasons.iter().any(|r| r.contains("shock move")));

        let relaxed_toml = EVENT_GATE_TOML.replace(
            "shock_move_lockout_pct = \"15\"",
            "shock_move_lockout_pct = \"20\"",
        );
        let relaxed = aiges_domain::load_event_gate_config_from_str(&relaxed_toml).unwrap();
        let not_locked = evaluate_event_gate(
            decision_date,
            test_decision_time(),
            Some(&move_bar),
            &profile,
            &[],
            &clock,
            &relaxed,
        );
        assert_ne!(
            not_locked.event_decision,
            EventDecision::Lockout,
            "20% config must not lock out a 16% move: {:?}",
            not_locked.reasons
        );

        // 13% intraday range: legacy 18% config stays Clear; a 10% config warns.
        let range_bar = test_decision_bar(
            decision_date,
            Some(dec!(100)),
            Some(dec!(113)),
            Some(dec!(100)),
            dec!(100),
            DataQuality::Fresh,
            None,
            None,
        );
        let clear = evaluate_event_gate(
            decision_date,
            test_decision_time(),
            Some(&range_bar),
            &profile,
            &[],
            &clock,
            &legacy,
        );
        assert_eq!(clear.event_decision, EventDecision::Clear);

        let strict_toml = EVENT_GATE_TOML.replace(
            "shock_range_warning_pct = \"18\"",
            "shock_range_warning_pct = \"10\"",
        );
        let strict = aiges_domain::load_event_gate_config_from_str(&strict_toml).unwrap();
        let warned = evaluate_event_gate(
            decision_date,
            test_decision_time(),
            Some(&range_bar),
            &profile,
            &[],
            &clock,
            &strict,
        );
        assert_eq!(warned.event_decision, EventDecision::Warning);
        assert!(warned
            .reasons
            .iter()
            .any(|r| r.contains("range") && r.contains("10")));
    }

    #[test]
    fn evaluate_risk_rejects_bid_ask_cost_model_without_quotes_without_panic() {
        let mut cost = test_cost_model();
        cost.spread = aiges_domain::SpreadCostModel::BidAsk;
        let rules = test_rules();
        let profile = test_profile();
        let port = PortfolioState::empty(dec!(100_000_000));
        let research = sample_candidate_output(dec!(34_000), dec!(33_100), dec!(36_500));

        let assessment = evaluate_risk(&research, &profile, &rules, &cost, &port);
        assert_eq!(assessment.risk_decision, RiskDecision::Reject);
        assert!(
            assessment
                .reasons
                .iter()
                .any(|r| r.contains("bid_ask") || r.contains("cost model error")),
            "expected fail-closed cost model rejection reason, got {:?}",
            assessment.reasons
        );
    }

    #[test]
    fn event_gate_warns_when_shock_check_inputs_are_missing() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let gate = |prev, high, low, close, quality| {
            evaluate_event_gate(
                d,
                test_decision_time(),
                Some(&test_decision_bar(
                    d, prev, high, low, close, quality, None, None,
                )),
                &test_profile(),
                &[],
                &open_clock(d),
                &test_event_config(),
            )
        };
        let p = dec!(100);
        for (name, prev, high, low) in [
            ("prev none", None, Some(p), Some(p)),
            ("prev zero", Some(Decimal::ZERO), Some(p), Some(p)),
            ("high none", Some(p), None, Some(p)),
            ("low none", Some(p), Some(p), None),
            ("low zero", Some(p), Some(p), Some(Decimal::ZERO)),
        ] {
            let e = gate(prev, high, low, p, DataQuality::Fresh);
            assert_eq!(e.event_decision, EventDecision::Warning, "{name}");
            assert!(
                e.reasons
                    .iter()
                    .any(|r| r.starts_with("shock_check_unavailable")),
                "{name}: {:?}",
                e.reasons
            );
        }
        assert_eq!(
            gate(Some(p), Some(p), Some(p), p, DataQuality::Fresh).event_decision,
            EventDecision::Clear
        );
        // An unavailable check never downgrades a LOCKOUT.
        let shock = gate(Some(dec!(50)), None, None, p, DataQuality::Fresh);
        assert_eq!(shock.event_decision, EventDecision::Lockout);
        let stale = gate(None, None, None, p, DataQuality::Stale);
        assert_eq!(stale.event_decision, EventDecision::Lockout);
    }

    #[test]
    fn event_gate_ignores_corporate_actions_not_yet_known_at_decision_time() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let decision_time = aiges_domain::utc_from_text("2021-02-05T09:00:00Z").unwrap();
        let bar = test_decision_bar(
            d,
            Some(dec!(100)),
            Some(dec!(100)),
            Some(dec!(100)),
            dec!(100),
            DataQuality::Fresh,
            None,
            None,
        );
        let decide = |available_at: Option<&str>| {
            let mut timestamps = TimestampSet::received(test_decision_time());
            timestamps.available_at = available_at.map(|t| aiges_domain::utc_from_text(t).unwrap());
            let ca = CorporateActionEvent {
                form_code: "E0X3".to_string(),
                form_name: "test".to_string(),
                data_id: None,
                data_version: 1,
                correction_from: None,
                canonical_instrument_id: aiges_domain::CanonicalInstrumentId::new("bei:BBCA")
                    .unwrap(),
                symbol: Symbol::new("BBCA").unwrap(),
                isin: None,
                issuer_name: None,
                issuer_status: None,
                action_type: aiges_domain::CorporateActionType::StockSplit,
                raw_jenis_form: "test".to_string(),
                letter_number: None,
                subject: None,
                submit_datetime: None,
                effective_date: None,
                cum_date: None,
                ex_date: NaiveDate::from_ymd_opt(2021, 2, 8),
                dps_datetime: None,
                payment_date: None,
                ratio_numerator: None,
                ratio_denominator: None,
                is_post_ex_revision: false,
                source_product: "test".to_string(),
                source_file: "test".to_string(),
                timestamps,
            };
            evaluate_event_gate(
                d,
                decision_time,
                Some(&bar),
                &test_profile(),
                &[ca],
                &open_clock(d),
                &test_event_config(),
            )
            .event_decision
        };
        assert_eq!(decide(Some("2021-02-20T03:00:00Z")), EventDecision::Clear);
        assert_eq!(decide(Some("2021-02-05T09:00:00Z")), EventDecision::Warning);
        assert_eq!(decide(Some("2021-02-01T03:00:00Z")), EventDecision::Warning);
        assert_eq!(decide(None), EventDecision::Warning);
    }
}
