use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::identity::{Isin, ListingId, Symbol, VenueSegment};

/// Independent output of the Research Engine (never overwritten by Risk/Event rejections).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResearchDecision {
    SignalCandidate,
    AbstainNoSetup,
    AbstainInsufficientData,
}

impl ResearchDecision {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SignalCandidate => "SIGNAL_CANDIDATE",
            Self::AbstainNoSetup => "ABSTAIN_NO_SETUP",
            Self::AbstainInsufficientData => "ABSTAIN_INSUFFICIENT_DATA",
        }
    }
}

/// Independent output of Risk Guard (Tier 1 Screening & Tier 2 Portfolio Control).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskDecision {
    Allow,
    Reduce,
    Reject,
    Halt,
}

impl RiskDecision {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allow => "ALLOW",
            Self::Reduce => "REDUCE",
            Self::Reject => "REJECT",
            Self::Halt => "HALT",
        }
    }
}

/// Independent output of Event Gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventDecision {
    Clear,
    Warning,
    Lockout,
}

impl EventDecision {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clear => "CLEAR",
            Self::Warning => "WARNING",
            Self::Lockout => "LOCKOUT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Direction {
    Long,
}

/// Candidate entry posture within P0's limited order contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryMode {
    /// Enter immediately on next session open/limit near current close.
    ImmediateAtClose,
    /// Wait for pullback into a defined limit entry zone before expiry.
    WaitLimitLevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketRegimeState {
    Uptrend,
    Downtrend,
    Ranging,
    InsufficientData,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub layer: String,
    pub summary: String,
    pub observed_value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopMoverSnapshotItem {
    pub rank: usize,
    pub listing_id: ListingId,
    pub symbol: Symbol,
    pub pct_change: f64,
    pub value_idr: f64,
    /// Strictly true — Top Mover is market context only, never an entry trigger.
    pub context_only: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketContextSnapshot {
    pub trade_date: NaiveDate,
    /// Instant the decision is made; point-in-time filter for every input (ARCHITECTURE Bab 7.5).
    pub decision_time: DateTime<Utc>,
    pub ihsg_close: Option<f64>,
    pub ihsg_sma: Option<f64>,
    pub ihsg_regime: MarketRegimeState,
    pub top_movers_derived: Vec<TopMoverSnapshotItem>,
    pub context_note: String,
}

/// Full trade candidate parameters emitted ONLY when `research_decision == SignalCandidate`.
/// Must remain `None` on `AbstainNoSetup` and `AbstainInsufficientData` (no synthetic values).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResearchCandidate {
    pub direction: Direction,
    pub entry_mode: EntryMode,
    pub entry_price: f64,
    pub entry_zone_low: f64,
    pub entry_zone_high: f64,
    pub stop_loss: f64,
    pub take_profit_gross: f64,
    pub invalidation_condition: String,
    pub expiry_bars: u32,
    pub valid_until: NaiveDate,
}

/// Research Engine output for a single instrument on a single close date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResearchOutput {
    pub signal_id: String,
    /// Copied from `market_context.decision_time`.
    pub decision_time: DateTime<Utc>,
    pub listing_id: ListingId,
    pub symbol: Symbol,
    pub isin: Option<Isin>,
    pub segment: VenueSegment,
    pub decision_date: NaiveDate,
    pub engine_version: String,
    pub pattern_id: String,
    pub pattern_version: String,
    pub profile_version: String,
    pub research_decision: ResearchDecision,
    pub abstain_reason: Option<String>,
    pub candidate: Option<ResearchCandidate>,
    pub supporting_evidence: Vec<EvidenceItem>,
    pub opposing_evidence: Vec<EvidenceItem>,
    pub market_context: MarketContextSnapshot,
}

/// Versioned IDX transaction cost model (never assumes zero cost).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostModel {
    pub version: String,
    /// Buy brokerage + exchange/clearing fees in basis points (e.g., 15 bps = 0.15%).
    pub buy_fee_bps: f64,
    /// Sell brokerage + IDX sales tax (0.10%) + exchange fees in basis points (e.g., 25 bps = 0.25%).
    pub sell_fee_and_tax_bps: f64,
    /// Conservative one-way slippage assumption in basis points.
    pub slippage_bps_per_side: f64,
}

impl CostModel {
    pub fn idx_exploratory_default() -> Self {
        Self {
            version: "idx-cost-exploratory-v0.1".to_string(),
            buy_fee_bps: 15.0,
            sell_fee_and_tax_bps: 25.0,
            slippage_bps_per_side: 10.0,
        }
    }

    pub fn roundtrip_cost_idr(&self, entry_price: f64, exit_price: f64, shares: i64) -> f64 {
        let s = shares as f64;
        let buy_notional = entry_price * s;
        let sell_notional = exit_price * s;
        let buy_cost = buy_notional * ((self.buy_fee_bps + self.slippage_bps_per_side) / 10_000.0);
        let sell_cost =
            sell_notional * ((self.sell_fee_and_tax_bps + self.slippage_bps_per_side) / 10_000.0);
        buy_cost + sell_cost
    }
}

/// Versioned exploratory master rules for P0 screening and portfolio control.
/// Explicitly separates capital allocation, margin utilization, and maximum loss.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskMasterRules {
    pub rules_version: String,
    /// Maximum % of equity allocated to a single strategy/position (NOT max loss!).
    pub capital_allocation_cap_pct: f64,
    /// Maximum margin utilization % (1.0 = 100% cash, no leverage for P0 IDX).
    pub max_margin_utilization_pct: f64,
    /// Maximum planned loss % of equity per trade (risk budget).
    pub max_trade_risk_pct: f64,
    /// Multiplier applied to stop distance for gap/slippage stressed risk estimation.
    pub gap_stress_multiplier: f64,
    /// Minimum net Reward-to-Risk ratio after all fees and slippage.
    pub min_net_rr: f64,
    /// Portfolio soft daily loss limit % (halts new entries).
    pub soft_daily_loss_pct: f64,
    /// Portfolio hard daily loss limit % (locks trading day).
    pub hard_daily_loss_pct: f64,
    pub max_concurrent_positions: usize,
}

impl RiskMasterRules {
    pub fn idx_exploratory_p0() -> Self {
        Self {
            rules_version: "master-rules-exploratory-p0-v0.1".to_string(),
            capital_allocation_cap_pct: 0.30,
            max_margin_utilization_pct: 1.00,
            max_trade_risk_pct: 0.01, // 1% planned risk per trade (distinct from 30% capital allocation!)
            gap_stress_multiplier: 1.50,
            min_net_rr: 1.50,
            soft_daily_loss_pct: 0.03,
            hard_daily_loss_pct: 0.05,
            max_concurrent_positions: 3,
        }
    }
}

/// Independent Risk Guard assessment (Tier 1 Screening + Tier 2 Portfolio checks).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub risk_decision: RiskDecision,
    pub rules_version: String,
    pub cost_model_version: String,
    pub equity_idr: f64,
    pub capital_allocation_cap_idr: f64,
    pub allocated_capital_idr: f64,
    pub margin_utilization_pct: f64,
    pub max_trade_risk_budget_idr: f64,
    pub planned_risk_idr: f64,
    pub stressed_risk_idr: f64,
    pub estimated_roundtrip_cost_idr: f64,
    pub net_tp_idr: f64,
    pub net_rr: f64,
    pub lot_size_calculated: i64,
    pub shares_calculated: i64,
    pub reasons: Vec<String>,
}

/// Independent Event Gate assessment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventAssessment {
    pub event_decision: EventDecision,
    pub trading_calendar_status: String,
    pub macro_calendar_status: String,
    pub news_metadata_status: String,
    pub reasons: Vec<String>,
}

/// Unified evaluated record keeping Research, Risk, and Event decisions strictly separated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedResearchRecord {
    pub research: ResearchOutput,
    pub risk: RiskAssessment,
    pub event: EventAssessment,
    /// True iff `SIGNAL_CANDIDATE` AND Risk in `{ALLOW, REDUCE}` AND Event in `{CLEAR, WARNING}`.
    pub eligible_for_saksi_primary: bool,
    /// True iff `SIGNAL_CANDIDATE` AND rejected/locked out by Risk or Event (evaluated counterfactually in SAKSI).
    pub counterfactual_eligible: bool,
}
