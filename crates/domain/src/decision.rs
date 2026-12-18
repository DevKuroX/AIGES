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
    Short,
}

impl Direction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Long => "LONG",
            Self::Short => "SHORT",
        }
    }

    /// `+1` for long, `-1` for short. Every price difference in the direction of profit is
    /// `sign × (later − earlier)`; this is the single place the mirror is defined.
    pub fn sign(&self) -> f64 {
        match self {
            Self::Long => 1.0,
            Self::Short => -1.0,
        }
    }

    /// Price profit per unit from `entry` to `exit` before costs (negative = loss).
    pub fn pnl_per_unit(&self, entry: f64, exit: f64) -> f64 {
        self.sign() * (exit - entry)
    }

    /// Adverse distance per unit from `entry` to `stop_loss`; positive when the stop
    /// lies on the losing side (below entry for long, above entry for short).
    pub fn risk_per_unit(&self, entry: f64, stop_loss: f64) -> f64 {
        self.sign() * (entry - stop_loss)
    }

    /// Valid geometry: stop on the losing side and target on the winning side of entry.
    pub fn geometry_is_valid(&self, entry: f64, stop_loss: f64, take_profit: f64) -> bool {
        self.risk_per_unit(entry, stop_loss) > 0.0 && self.pnl_per_unit(entry, take_profit) > 0.0
    }

    /// `true` when `price` is at or beyond `level` on the adverse side (stop reached).
    pub fn reached_adverse(&self, price: f64, level: f64) -> bool {
        match self {
            Self::Long => price <= level,
            Self::Short => price >= level,
        }
    }

    /// `true` when `price` is at or beyond `level` on the favourable side (target reached).
    pub fn reached_favourable(&self, price: f64, level: f64) -> bool {
        match self {
            Self::Long => price >= level,
            Self::Short => price <= level,
        }
    }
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

    /// Round-trip cost of a **long** position (buy at entry, sell at exit).
    /// Use [`CostModel::roundtrip_cost_for`] when the direction is not fixed.
    pub fn roundtrip_cost_idr(&self, entry_price: f64, exit_price: f64, shares: i64) -> f64 {
        self.roundtrip_cost_for(Direction::Long, entry_price, exit_price, shares)
    }

    /// Round-trip cost by direction. Buy-side and sell-side rates follow the side of each leg:
    /// long buys at entry and sells at exit; short sells at entry and buys back at exit.
    pub fn roundtrip_cost_for(
        &self,
        direction: Direction,
        entry_price: f64,
        exit_price: f64,
        shares: i64,
    ) -> f64 {
        let s = shares as f64;
        let (buy_price, sell_price) = match direction {
            Direction::Long => (entry_price, exit_price),
            Direction::Short => (exit_price, entry_price),
        };
        let buy_notional = buy_price * s;
        let sell_notional = sell_price * s;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_mirrors_profit_risk_and_level_checks() {
        let (l, s) = (Direction::Long, Direction::Short);
        assert_eq!(l.pnl_per_unit(100.0, 110.0), 10.0);
        assert_eq!(s.pnl_per_unit(100.0, 110.0), -10.0);
        assert_eq!(l.risk_per_unit(100.0, 95.0), 5.0);
        assert_eq!(s.risk_per_unit(100.0, 105.0), 5.0);
        assert!(l.geometry_is_valid(100.0, 95.0, 110.0));
        assert!(!l.geometry_is_valid(100.0, 105.0, 90.0));
        assert!(s.geometry_is_valid(100.0, 105.0, 90.0));
        assert!(!s.geometry_is_valid(100.0, 95.0, 110.0));
        assert!(l.reached_adverse(95.0, 95.0) && !l.reached_adverse(96.0, 95.0));
        assert!(s.reached_adverse(105.0, 105.0) && !s.reached_adverse(104.0, 105.0));
        assert!(l.reached_favourable(110.0, 110.0) && !l.reached_favourable(109.0, 110.0));
        assert!(s.reached_favourable(90.0, 90.0) && !s.reached_favourable(91.0, 90.0));
        assert_eq!(s.as_str(), "SHORT");
    }

    #[test]
    fn short_cost_charges_sell_rate_on_entry_and_buy_rate_on_exit() {
        let cm = CostModel::idx_exploratory_default();
        // buy 15+10 bps, sell 25+10 bps
        let long = cm.roundtrip_cost_for(Direction::Long, 10_000.0, 9_000.0, 100);
        let short = cm.roundtrip_cost_for(Direction::Short, 10_000.0, 9_000.0, 100);
        assert!((long - (1_000_000.0 * 0.0025 + 900_000.0 * 0.0035)).abs() < 1e-6);
        assert!((short - (1_000_000.0 * 0.0035 + 900_000.0 * 0.0025)).abs() < 1e-6);
        assert_eq!(cm.roundtrip_cost_idr(10_000.0, 9_000.0, 100), long);
    }
}
