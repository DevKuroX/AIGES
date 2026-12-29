use chrono::{DateTime, NaiveDate, Utc, Weekday};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};

use crate::error::{DomainError, DomainResult};
use crate::identity::{Isin, ListingId, Symbol, VenueSegment};
use crate::numeric::decimal_to_canonical_text;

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
    pub fn sign(&self) -> Decimal {
        match self {
            Self::Long => dec!(1),
            Self::Short => dec!(-1),
        }
    }

    /// Price profit per unit from `entry` to `exit` before costs (negative = loss).
    pub fn pnl_per_unit(&self, entry: Decimal, exit: Decimal) -> Decimal {
        self.sign() * (exit - entry)
    }

    /// Adverse distance per unit from `entry` to `stop_loss`; positive when the stop
    /// lies on the losing side (below entry for long, above entry for short).
    pub fn risk_per_unit(&self, entry: Decimal, stop_loss: Decimal) -> Decimal {
        self.sign() * (entry - stop_loss)
    }

    /// Valid geometry: stop on the losing side and target on the winning side of entry.
    pub fn geometry_is_valid(
        &self,
        entry: Decimal,
        stop_loss: Decimal,
        take_profit: Decimal,
    ) -> bool {
        self.risk_per_unit(entry, stop_loss) > Decimal::ZERO
            && self.pnl_per_unit(entry, take_profit) > Decimal::ZERO
    }

    /// `true` when `price` is at or beyond `level` on the adverse side (stop reached).
    pub fn reached_adverse(&self, price: Decimal, level: Decimal) -> bool {
        match self {
            Self::Long => price <= level,
            Self::Short => price >= level,
        }
    }

    /// `true` when `price` is at or beyond `level` on the favourable side (target reached).
    pub fn reached_favourable(&self, price: Decimal, level: Decimal) -> bool {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub pct_change: Decimal,
    pub value_idr: Decimal,
    /// Strictly true — Top Mover is market context only, never an entry trigger.
    pub context_only: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketContextSnapshot {
    pub trade_date: NaiveDate,
    /// Instant the decision is made; point-in-time filter for every input (ARCHITECTURE Bab 7.5).
    pub decision_time: DateTime<Utc>,
    pub ihsg_close: Option<Decimal>,
    pub ihsg_sma: Option<Decimal>,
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
    pub entry_price: Decimal,
    pub entry_zone_low: Decimal,
    pub entry_zone_high: Decimal,
    pub stop_loss: Decimal,
    pub take_profit_gross: Decimal,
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

/// A component rate that is either explicitly not applicable to the
/// instrument/account or a concrete value. "Not applicable" is never a
/// fabricated zero (FR-RISK-09, SAKSI-C08).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentRate {
    NotApplicable,
    Rate(Decimal),
}

impl ComponentRate {
    pub fn is_not_applicable(&self) -> bool {
        matches!(self, Self::NotApplicable)
    }

    pub fn rate(&self) -> Option<Decimal> {
        match self {
            Self::NotApplicable => None,
            Self::Rate(value) => Some(*value),
        }
    }
}

impl Serialize for ComponentRate {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::NotApplicable => serializer.serialize_str("not_applicable"),
            Self::Rate(value) => serializer.serialize_str(&decimal_to_canonical_text(value)),
        }
    }
}

impl<'de> Deserialize<'de> for ComponentRate {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        if raw == "not_applicable" {
            Ok(Self::NotApplicable)
        } else {
            raw.parse::<Decimal>()
                .map(Self::Rate)
                .map_err(serde::de::Error::custom)
        }
    }
}

/// Spread component. `BidAsk` charges half of the quoted bid/ask spread per
/// side when quotes are supplied; `NotApplicable` means the instance has no
/// separate spread component (the legacy IDX bps model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpreadCostModel {
    NotApplicable,
    BidAsk,
}

/// Commission per side of each leg: bps of executed notional and/or a fixed
/// amount per lot in account currency. Each component is explicit; an
/// inapplicable component is `NotApplicable`, never a silent zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommissionCostModel {
    pub buy_bps: ComponentRate,
    pub sell_bps: ComponentRate,
    pub per_lot_per_side: ComponentRate,
}

/// Rollover profile stored as data (SAKSI-C08): local rollover time, timezone
/// label, unit, and explicit day multipliers (Mon..Sun, index 0..6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolloverProfile {
    pub time: String,
    pub timezone: String,
    pub unit: String,
    /// Multiplier indexed by ISO weekday (Monday = 0 .. Sunday = 6).
    pub day_multipliers: [Decimal; 7],
}

impl RolloverProfile {
    pub fn multiplier_for(&self, weekday: Weekday) -> Decimal {
        self.day_multipliers[weekday.num_days_from_monday() as usize]
    }
}

/// Swap/rollover component: explicitly not applicable, or per-night rates in
/// account currency per lot with a data-driven rollover profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SwapCostModel {
    NotApplicable,
    PerNight {
        long_per_lot_per_night: Decimal,
        short_per_lot_per_night: Decimal,
        rollover: Box<RolloverProfile>,
    },
}

/// Universal transaction cost and margin model loaded from TOML configuration
/// (ADR-032, FR-RISK-09, SAKSI-C08). The legacy IDX model (buy 15 bps, sell
/// 25 bps, slippage 10 bps per side) is one instance of this model. Never
/// assumes zero cost; construction goes through `domain::config`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostModel {
    /// Config document version.
    pub version: String,
    /// SHA-256 of the canonical config document content.
    pub sha256: String,
    /// Account/settlement currency of this instance (e.g., "IDR", "USD").
    pub account_currency: String,
    /// Units per lot (contract size) used for per-lot and swap components.
    pub contract_size: Decimal,
    /// Spread component from bid/ask.
    pub spread: SpreadCostModel,
    /// Commission per side.
    pub commission: CommissionCostModel,
    /// Swap/rollover component.
    pub swap: SwapCostModel,
    /// Slippage assumption in basis points, applied per side.
    pub slippage_bps_per_side: Decimal,
    /// Margin requirement: margin = notional / leverage. IDX cash equity is 1.
    pub margin_leverage: Decimal,
}

impl CostModel {
    /// Margin required for a notional value: `notional / leverage`.
    pub fn margin_required(&self, notional: Decimal) -> Decimal {
        notional / self.margin_leverage
    }

    /// Lots represented by `shares` at the configured contract size.
    pub fn lots_for_shares(&self, shares: Decimal) -> Decimal {
        shares / self.contract_size
    }

    /// Spread cost for one side given quoted bid/ask (half-spread per side).
    /// A `BidAsk` model without a valid quote fails closed instead of charging
    /// a silent zero; a `NotApplicable` model charges no spread component.
    pub fn spread_cost_per_side(
        &self,
        shares: Decimal,
        bid: Option<Decimal>,
        ask: Option<Decimal>,
    ) -> DomainResult<Decimal> {
        match self.spread {
            SpreadCostModel::NotApplicable => Ok(Decimal::ZERO),
            SpreadCostModel::BidAsk => {
                let (bid, ask) = match (bid, ask) {
                    (Some(b), Some(a)) if b > Decimal::ZERO && a >= b => (b, a),
                    _ => {
                        return Err(DomainError::ValidationError(
                            "spread component 'bid_ask' requires bid > 0 and ask >= bid"
                                .to_string(),
                        ))
                    }
                };
                Ok((ask - bid) / dec!(2) * shares)
            }
        }
    }

    fn bps_or_zero(rate: ComponentRate) -> Decimal {
        match rate {
            ComponentRate::NotApplicable => Decimal::ZERO,
            ComponentRate::Rate(bps) => bps,
        }
    }

    /// Round-trip cost with optional bid/ask quotes. Buy-side and sell-side
    /// rates follow the side of each leg: long buys at entry and sells at exit;
    /// short sells at entry and buys back at exit (T0-06). Per-lot commission
    /// and slippage are charged on both sides.
    pub fn roundtrip_cost_with_quotes(
        &self,
        direction: Direction,
        entry_price: Decimal,
        exit_price: Decimal,
        shares: Decimal,
        bid: Option<Decimal>,
        ask: Option<Decimal>,
    ) -> DomainResult<Decimal> {
        let (buy_price, sell_price) = match direction {
            Direction::Long => (entry_price, exit_price),
            Direction::Short => (exit_price, entry_price),
        };
        let buy_notional = buy_price * shares;
        let sell_notional = sell_price * shares;

        let buy_bps = Self::bps_or_zero(self.commission.buy_bps) + self.slippage_bps_per_side;
        let sell_bps = Self::bps_or_zero(self.commission.sell_bps) + self.slippage_bps_per_side;
        let mut cost =
            buy_notional * buy_bps / dec!(10_000) + sell_notional * sell_bps / dec!(10_000);

        if let ComponentRate::Rate(per_lot) = self.commission.per_lot_per_side {
            // Per-lot commission is charged once on entry and once on exit.
            cost += per_lot * self.lots_for_shares(shares) * dec!(2);
        }

        if self.spread == SpreadCostModel::BidAsk {
            let per_side = self.spread_cost_per_side(shares, bid, ask)?;
            cost += per_side * dec!(2);
        }

        Ok(cost)
    }

    /// Round-trip cost for models that do not need bid/ask quotes. Models with
    /// a `BidAsk` spread require [`CostModel::roundtrip_cost_with_quotes`] and
    /// fail closed with `Err(DomainError::ValidationError(_))` when called here
    /// without quotes (never panics; F-03).
    pub fn roundtrip_cost_for(
        &self,
        direction: Direction,
        entry_price: Decimal,
        exit_price: Decimal,
        shares: Decimal,
    ) -> DomainResult<Decimal> {
        self.roundtrip_cost_with_quotes(direction, entry_price, exit_price, shares, None, None)
    }

    /// Round-trip cost of a **long** position (buy at entry, sell at exit).
    /// Use [`CostModel::roundtrip_cost_for`] when the direction is not fixed.
    pub fn roundtrip_cost_idr(
        &self,
        entry_price: Decimal,
        exit_price: Decimal,
        shares: Decimal,
    ) -> DomainResult<Decimal> {
        self.roundtrip_cost_for(Direction::Long, entry_price, exit_price, shares)
    }

    /// Swap cost for one rollover night on `weekday`: rate (account currency
    /// per lot per night) × lots × that day's rollover multiplier. Calling this
    /// on a model whose swap component is `NotApplicable` fails closed rather
    /// than returning a silent zero.
    pub fn swap_cost_for_night(
        &self,
        direction: Direction,
        lots: Decimal,
        weekday: Weekday,
    ) -> DomainResult<Decimal> {
        match &self.swap {
            SwapCostModel::NotApplicable => Err(DomainError::ValidationError(
                "swap component is not applicable for this cost model".to_string(),
            )),
            SwapCostModel::PerNight {
                long_per_lot_per_night,
                short_per_lot_per_night,
                rollover,
            } => {
                let rate = match direction {
                    Direction::Long => *long_per_lot_per_night,
                    Direction::Short => *short_per_lot_per_night,
                };
                Ok(rate * lots * rollover.multiplier_for(weekday))
            }
        }
    }

    /// Swap cost summed over a sequence of rollover nights.
    pub fn swap_cost_for_nights(
        &self,
        direction: Direction,
        lots: Decimal,
        weekdays: &[Weekday],
    ) -> DomainResult<Decimal> {
        let mut total = Decimal::ZERO;
        for weekday in weekdays {
            total += self.swap_cost_for_night(direction, lots, *weekday)?;
        }
        Ok(total)
    }
}

/// Versioned exploratory master rules loaded from TOML configuration (ADR-032).
/// Explicitly separates the account margin limit, the per-trade risk budget, and
/// the portfolio daily loss limits. Construction goes through `domain::config`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskMasterRules {
    /// Config document version.
    pub rules_version: String,
    /// SHA-256 of the canonical config document content.
    pub rules_sha256: String,
    /// Account margin limit: maximum margin used in total across open positions as
    /// a fraction of equity (owner decision G-10: 30% is the account margin limit,
    /// NOT a per-position allocation cap and NOT a maximum loss).
    pub max_margin_utilization_pct: Decimal,
    /// Maximum planned loss % of equity per trade (risk budget).
    pub max_trade_risk_pct: Decimal,
    /// Multiplier applied to stop distance for gap/slippage stressed risk estimation.
    pub gap_stress_multiplier: Decimal,
    /// Minimum net Reward-to-Risk ratio after all fees and slippage.
    pub min_net_rr: Decimal,
    /// Portfolio soft daily loss limit % (halts new entries).
    pub soft_daily_loss_pct: Decimal,
    /// Portfolio hard daily loss limit % (locks trading day).
    pub hard_daily_loss_pct: Decimal,
    pub max_concurrent_positions: usize,
}

/// Strategy exit contract declared in the proposal (FR-RISK-15, OD-21, AUD-P0-RESEARCH-20).
/// Unified across `aiges-domain`, `aiges-research`, and `aiges-risk-event`: serializes as
/// `"tp_sl"` / `"signal_reversal"` and accepts legacy `"fixed_target"` on read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitKind {
    /// Fixed take-profit/stop-loss level derived from market structure.
    #[serde(alias = "fixed_target")]
    TpSl,
    /// Exit by signal reversal without fixed TP (OD-21 substitute check required).
    SignalReversal,
}

impl ExitKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TpSl => "tp_sl",
            Self::SignalReversal => "signal_reversal",
        }
    }

    pub fn parse(raw: &str) -> crate::DomainResult<Self> {
        match raw.trim() {
            "tp_sl" | "fixed_target" => Ok(Self::TpSl),
            "signal_reversal" => Ok(Self::SignalReversal),
            other => Err(crate::DomainError::ValidationError(format!(
                "unknown exit_kind '{other}' (expected tp_sl, fixed_target, or signal_reversal)"
            ))),
        }
    }
}

/// Point-in-time FX conversion quote for currency conversion when
/// `account_currency != quote_currency` (B-04a owner decision 2.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxRateQuote {
    pub base_currency: String,
    pub quote_currency: String,
    /// Units of `quote_currency` per 1 unit of `base_currency` (strictly > 0).
    pub rate: Decimal,
    /// Timestamp when this FX quote was observed (UTC; must be `<= decision_time`).
    pub as_of_utc: DateTime<Utc>,
    /// Maximum allowed age in seconds relative to `decision_time`.
    pub max_age_seconds: i64,
    /// Provenance/source identifier of the FX rate (must be non-empty).
    pub source: String,
}

/// Versioned universal Risk Tier-1 master rules loaded from TOML (ADR-032, B-04a).
/// All numeric thresholds live in config, never in code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier1MasterRules {
    pub version: String,
    pub sha256: String,
    pub status: String,
    /// Maximum planned loss per trade as a fraction of equity (risk budget).
    pub max_trade_risk_pct: Decimal,
    /// Account margin limit: max total margin used across open positions as a fraction of equity (G-10).
    pub max_margin_utilization_pct: Decimal,
    /// Minimum net Reward-to-Risk ratio after all costs (FR-RISK-05, FR-RISK-15).
    pub min_net_rr: Decimal,
    /// Maximum effective leverage (`gross notional exposure / equity`, FR-RISK-17).
    pub max_effective_leverage: Decimal,
    /// Stressed risk budget multiplier `M`: `Budget_stressed = M * Budget_planned` (FR-RISK-19).
    pub stressed_budget_multiplier_m: Decimal,
    /// Exposure caps as fractions of account equity (FR-RISK-17).
    pub max_gross_exposure_pct: Decimal,
    pub max_instrument_exposure_pct: Decimal,
    pub max_currency_exposure_pct: Decimal,
    pub max_asset_class_exposure_pct: Decimal,
}

/// Per-instrument gap stress parameter `G` (in quote price units, FR-RISK-19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapProfileEntry {
    pub canonical_instrument: String,
    pub gap_price: Decimal,
    pub methodology: String,
}

/// Versioned, validity-windowed gap profile configuration (FR-RISK-19, ADR-032).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapProfileConfig {
    pub version: String,
    pub sha256: String,
    pub status: String,
    pub valid_from: DateTime<Utc>,
    pub valid_to: DateTime<Utc>,
    pub recorded_at: DateTime<Utc>,
    pub instruments: Vec<GapProfileEntry>,
}

impl GapProfileConfig {
    /// Returns the gap profile entry for `canonical_instrument` iff the profile
    /// is recorded at or before `decision_time` and `decision_time` falls within
    /// `[valid_from, valid_to)` (fail-closed on missing or expired profile).
    pub fn gap_for(
        &self,
        canonical_instrument: &str,
        decision_time: DateTime<Utc>,
    ) -> Option<&GapProfileEntry> {
        if self.recorded_at > decision_time
            || decision_time < self.valid_from
            || decision_time >= self.valid_to
        {
            return None;
        }
        self.instruments.iter().find(|e| {
            e.canonical_instrument
                .eq_ignore_ascii_case(canonical_instrument)
        })
    }
}

/// Versioned Event Gate configuration (G-06, ADR-032).
///
/// Shock-detection thresholds are data, not code: they are loaded from a versioned
/// TOML document and carry the document version plus the SHA-256 of the canonical
/// content. Values are exploratory until OD-03 is resolved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventGateConfig {
    /// Config document version.
    pub version: String,
    /// SHA-256 of the canonical config document content.
    pub sha256: String,
    /// Single-day absolute close move (%) that triggers LOCKOUT.
    pub shock_move_lockout_pct: Decimal,
    /// Intraday high-low range (%) that triggers WARNING.
    pub shock_range_warning_pct: Decimal,
}

/// Independent Risk Guard assessment (Tier 1 Screening + Tier 2 Portfolio checks).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub risk_decision: RiskDecision,
    pub rules_version: String,
    pub rules_sha256: String,
    pub cost_model_version: String,
    pub cost_model_sha256: String,
    pub equity_idr: Decimal,
    /// Account margin cap in IDR (`equity * max_margin_utilization_pct`).
    pub account_margin_cap_idr: Decimal,
    pub allocated_capital_idr: Decimal,
    pub margin_utilization_pct: Decimal,
    pub max_trade_risk_budget_idr: Decimal,
    pub planned_risk_idr: Decimal,
    pub stressed_risk_idr: Decimal,
    pub estimated_roundtrip_cost_idr: Decimal,
    pub net_tp_idr: Decimal,
    pub net_rr: Decimal,
    pub lot_size_calculated: Decimal,
    pub shares_calculated: Decimal,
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
        assert_eq!(l.pnl_per_unit(dec!(100), dec!(110)), dec!(10));
        assert_eq!(s.pnl_per_unit(dec!(100), dec!(110)), dec!(-10));
        assert_eq!(l.risk_per_unit(dec!(100), dec!(95)), dec!(5));
        assert_eq!(s.risk_per_unit(dec!(100), dec!(105)), dec!(5));
        assert!(l.geometry_is_valid(dec!(100), dec!(95), dec!(110)));
        assert!(!l.geometry_is_valid(dec!(100), dec!(105), dec!(90)));
        assert!(s.geometry_is_valid(dec!(100), dec!(105), dec!(90)));
        assert!(!s.geometry_is_valid(dec!(100), dec!(95), dec!(110)));
        assert!(l.reached_adverse(dec!(95), dec!(95)) && !l.reached_adverse(dec!(96), dec!(95)));
        assert!(
            s.reached_adverse(dec!(105), dec!(105)) && !s.reached_adverse(dec!(104), dec!(105))
        );
        assert!(
            l.reached_favourable(dec!(110), dec!(110))
                && !l.reached_favourable(dec!(109), dec!(110))
        );
        assert!(
            s.reached_favourable(dec!(90), dec!(90)) && !s.reached_favourable(dec!(91), dec!(90))
        );
        assert_eq!(s.as_str(), "SHORT");
    }

    #[test]
    fn short_cost_charges_sell_rate_on_entry_and_buy_rate_on_exit() {
        let cm = crate::config::load_cost_model_from_str(include_str!(
            "../../../config/cost_model.idx_exploratory_v0_2.toml"
        ))
        .unwrap();
        // IDX legacy instance: buy 15 bps + 10 bps slippage = 25 bps;
        // sell 25 bps + 10 bps slippage = 35 bps.
        // Long 10,000 -> 9,000, 100 shares:
        //   buy  notional 1,000,000 * 0.0025 = 2,500
        //   sell notional   900,000 * 0.0035 = 3,150  => total 5,650
        // Short 10,000 -> 9,000, 100 shares (sell entry, buy exit):
        //   sell notional 1,000,000 * 0.0035 = 3,500
        //   buy  notional   900,000 * 0.0025 = 2,250  => total 5,750
        let long = cm
            .roundtrip_cost_for(Direction::Long, dec!(10000), dec!(9000), dec!(100))
            .unwrap();
        let short = cm
            .roundtrip_cost_for(Direction::Short, dec!(10000), dec!(9000), dec!(100))
            .unwrap();
        assert_eq!(long, dec!(5_650));
        assert_eq!(
            long,
            dec!(1000000) * dec!(0.0025) + dec!(900000) * dec!(0.0035)
        );
        assert_eq!(
            short,
            dec!(1000000) * dec!(0.0035) + dec!(900000) * dec!(0.0025)
        );
        assert_eq!(
            cm.roundtrip_cost_idr(dec!(10000), dec!(9000), dec!(100))
                .unwrap(),
            long
        );
        // IDX margin requirement is 1x: margin == notional.
        assert_eq!(cm.margin_required(dec!(1_000_000)), dec!(1_000_000));
    }

    const FX_SYNTHETIC_TOML: &str = r#"
version = "fx-cost-synthetic-v0.1"
status = "exploratory_assumption_od03_open"
account_currency = "USD"
contract_size = "100000"
slippage_bps_per_side = "0"

[spread]
mode = "bid_ask"

[commission]
buy_bps = "not_applicable"
sell_bps = "not_applicable"
per_lot_per_side = "3.50"

[swap]
mode = "per_night"
long_per_lot_per_night = "-7"
short_per_lot_per_night = "2"
unit = "account_currency_per_lot_per_night"
rollover_time = "17:00"
rollover_timezone = "America/New_York"

[swap.day_multipliers]
monday = "1"
tuesday = "1"
wednesday = "3"
thursday = "1"
friday = "1"
saturday = "0"
sunday = "0"

[margin]
leverage = "100"
"#;

    fn fx_model() -> CostModel {
        crate::config::load_cost_model_from_str(FX_SYNTHETIC_TOML).unwrap()
    }

    #[test]
    fn synthetic_forex_components_match_hand_numbers() {
        let fx = fx_model();
        // Contract size 100,000 units; per-lot commission 3.50 USD per side.
        // 1 lot, entry 1.1000, exit 1.1050, quotes bid 1.0995 / ask 1.1005.
        // Spread half = (1.1005 - 1.0995) / 2 = 0.0005 per unit per side.
        //   spread per side = 0.0005 * 100,000 = 50.00 USD; two sides = 100.00
        //   commission      = 3.50 * 1 lot * 2 sides = 7.00 USD
        //   slippage        = 0 bps
        //   total roundtrip = 107.00 USD
        let shares = dec!(100_000);
        let bid = Some(dec!(1.0995));
        let ask = Some(dec!(1.1005));
        let long = fx
            .roundtrip_cost_with_quotes(
                Direction::Long,
                dec!(1.1000),
                dec!(1.1050),
                shares,
                bid,
                ask,
            )
            .unwrap();
        assert_eq!(long, dec!(107));
        let short = fx
            .roundtrip_cost_with_quotes(
                Direction::Short,
                dec!(1.1000),
                dec!(1.1050),
                shares,
                bid,
                ask,
            )
            .unwrap();
        assert_eq!(short, dec!(107));

        // Swap: long -7 USD/lot/night, short +2 USD/lot/night.
        // Wednesday multiplier = 3, 2 lots:
        //   long  = -7 * 2 lots * 3 = -42 USD
        //   short = +2 * 2 lots * 3 = +12 USD
        assert_eq!(
            fx.swap_cost_for_night(Direction::Long, dec!(2), Weekday::Wed)
                .unwrap(),
            dec!(-42)
        );
        assert_eq!(
            fx.swap_cost_for_night(Direction::Short, dec!(2), Weekday::Wed)
                .unwrap(),
            dec!(12)
        );
        // Monday multiplier = 1: long -7 * 1 * 1 = -7 USD.
        assert_eq!(
            fx.swap_cost_for_night(Direction::Long, dec!(1), Weekday::Mon)
                .unwrap(),
            dec!(-7)
        );
        // Weekend multiplier 0: no swap charge.
        assert_eq!(
            fx.swap_cost_for_night(Direction::Long, dec!(1), Weekday::Sat)
                .unwrap(),
            Decimal::ZERO
        );
        // Two nights Mon + Wed, 1 lot long: -7 + (-21) = -28 USD.
        assert_eq!(
            fx.swap_cost_for_nights(Direction::Long, dec!(1), &[Weekday::Mon, Weekday::Wed])
                .unwrap(),
            dec!(-28)
        );

        // Margin = notional / leverage: 1 lot at 1.1000 = 110,000 USD / 100 = 1,100 USD.
        assert_eq!(fx.margin_required(dec!(110_000)), dec!(1_100));
        assert_eq!(fx.lots_for_shares(dec!(200_000)), dec!(2));
    }

    #[test]
    fn not_applicable_components_are_not_silently_zero() {
        let idx = crate::config::load_cost_model_from_str(include_str!(
            "../../../config/cost_model.idx_exploratory_v0_2.toml"
        ))
        .unwrap();
        // Explicit "not_applicable" is preserved as a distinct state, not Rate(0).
        assert_eq!(idx.spread, SpreadCostModel::NotApplicable);
        assert_eq!(
            idx.commission.per_lot_per_side,
            ComponentRate::NotApplicable
        );
        assert!(idx.commission.per_lot_per_side.rate().is_none());
        assert_ne!(
            idx.commission.per_lot_per_side,
            ComponentRate::Rate(Decimal::ZERO)
        );
        assert_eq!(idx.swap, SwapCostModel::NotApplicable);

        // Using an inapplicable swap component fails closed instead of returning 0.
        let err = idx
            .swap_cost_for_night(Direction::Long, dec!(1), Weekday::Mon)
            .expect_err("not_applicable swap must not silently return zero");
        assert!(err.to_string().contains("not applicable"));

        // A bid_ask model without valid quotes fails closed, never charges silent zero or panics.
        let fx = fx_model();
        assert!(fx
            .roundtrip_cost_for(Direction::Long, dec!(1.1000), dec!(1.1050), dec!(100_000))
            .is_err());
        assert!(fx
            .roundtrip_cost_idr(dec!(1.1000), dec!(1.1050), dec!(100_000))
            .is_err());
        assert!(fx
            .roundtrip_cost_with_quotes(
                Direction::Long,
                dec!(1.1000),
                dec!(1.1050),
                dec!(100_000),
                None,
                None
            )
            .is_err());
        assert!(fx
            .roundtrip_cost_with_quotes(
                Direction::Long,
                dec!(1.1000),
                dec!(1.1050),
                dec!(100_000),
                Some(dec!(1.1005)),
                Some(dec!(1.0995))
            )
            .is_err());
    }
}
