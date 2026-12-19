//! Strategy interface and compile-time registry (ADR-034, ARCHITECTURE Bab 9.2).
//!
//! A strategy is a pure, deterministic hypothesis: it reads only data available
//! at `decision_time` through [`ResearchContext`] and returns a [`ResearchOutput`].
//! Strategies are registered at compile time; Research callers resolve a strategy
//! through the registry instead of calling an implementation directly.

use aiges_domain::{
    DailyBar, DerivedMarketMetrics, DomainError, DomainResult, Isin, MarketContextSnapshot,
    MarketProfile, ResearchOutput, Symbol, VenueSegment,
};
use chrono::NaiveDate;
use serde::Serialize;

pub const IDX_PULLBACK_LIMIT_V1_ID: &str = "IDX_PULLBACK_LIMIT_V1";
/// Strategy version bumped for the G-11 structural take-profit change
/// (ARCHITECTURE Bab 9.2: a parameter/behaviour change is a new version).
pub const IDX_PULLBACK_LIMIT_V1_VERSION: &str = "1.1.0";

/// Declared exit type (`FR-RISK-15`): fixed take-profit/stop-loss or signal reversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitKind {
    TpSl,
    SignalReversal,
}

impl ExitKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TpSl => "tp_sl",
            Self::SignalReversal => "signal_reversal",
        }
    }
}

/// Signal family (one family, one vote — PRD Bab 7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalFamily {
    PricePullback,
}

impl SignalFamily {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PricePullback => "price_pullback",
        }
    }
}

/// Data required by the strategy (bar-based or microstructure tick-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DataRequirement {
    Bar,
    Tick,
}

impl DataRequirement {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Tick => "tick",
        }
    }
}

/// Minimal declarative strategy specification (`FR-RESEARCH-05`, ARCHITECTURE 9.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StrategySpec {
    pub id: &'static str,
    pub version: &'static str,
    pub exit_kind: ExitKind,
    pub signal_family: SignalFamily,
    pub data_requirement: DataRequirement,
}

/// Point-in-time input for a pure strategy evaluation. Every field is already
/// filtered to data available at `market_context.decision_time`.
pub struct ResearchContext<'a> {
    pub ticker: &'a Symbol,
    pub isin: Option<&'a Isin>,
    pub board: &'a VenueSegment,
    pub bars_all: &'a [DailyBar],
    pub decision_date: NaiveDate,
    pub profile: &'a MarketProfile,
    pub derived: &'a DerivedMarketMetrics,
    pub market_context: &'a MarketContextSnapshot,
}

/// Pure strategy contract: no I/O, deterministic output.
pub trait Strategy: Send + Sync {
    fn spec(&self) -> &'static StrategySpec;
    fn evaluate(&self, ctx: &ResearchContext<'_>) -> DomainResult<ResearchOutput>;
}

/// Legacy IDX pullback limit strategy, registered behind the `Strategy` trait.
pub struct IdxPullbackLimitV1;

static IDX_PULLBACK_SPEC: StrategySpec = StrategySpec {
    id: IDX_PULLBACK_LIMIT_V1_ID,
    version: IDX_PULLBACK_LIMIT_V1_VERSION,
    exit_kind: ExitKind::TpSl,
    signal_family: SignalFamily::PricePullback,
    data_requirement: DataRequirement::Bar,
};

impl Strategy for IdxPullbackLimitV1 {
    fn spec(&self) -> &'static StrategySpec {
        &IDX_PULLBACK_SPEC
    }

    fn evaluate(&self, ctx: &ResearchContext<'_>) -> DomainResult<ResearchOutput> {
        crate::evaluate_idx_pullback(ctx)
    }
}

static IDX_PULLBACK_STRATEGY: IdxPullbackLimitV1 = IdxPullbackLimitV1;
static REGISTRY: [&'static dyn Strategy; 1] = [&IDX_PULLBACK_STRATEGY];

/// Compile-time strategy registry.
pub fn registry() -> &'static [&'static dyn Strategy] {
    &REGISTRY
}

/// Finds a registered strategy by its spec id.
pub fn find_strategy(id: &str) -> Option<&'static dyn Strategy> {
    registry()
        .iter()
        .copied()
        .find(|strategy| strategy.spec().id == id)
}

/// Fail-closed lookup: an unknown strategy id is an error, never a silent fallback.
pub fn require_strategy(id: &str) -> DomainResult<&'static dyn Strategy> {
    find_strategy(id).ok_or_else(|| {
        DomainError::ValidationError(format!(
            "unknown strategy id '{id}' not present in registry"
        ))
    })
}

/// Evaluates the registered strategy for `id` through the compile-time registry.
pub fn evaluate_strategy(id: &str, ctx: &ResearchContext<'_>) -> DomainResult<ResearchOutput> {
    require_strategy(id)?.evaluate(ctx)
}
