use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::identity::{Isin, ListingId, Symbol, VenueSegment};
use crate::provenance::DataOriginClass;

/// Candidate lifecycle progression, strictly separate from
/// `ResearchDecision`, `RiskDecision`, and `EventDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CandidateLifecycle {
    Watchlist,
    Candidate,
    Confirmed,
    Armed,
    Active,
    Weakened,
    Invalidated,
    Expired,
    Closed,
}

impl CandidateLifecycle {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Watchlist => "WATCHLIST",
            Self::Candidate => "CANDIDATE",
            Self::Confirmed => "CONFIRMED",
            Self::Armed => "ARMED",
            Self::Active => "ACTIVE",
            Self::Weakened => "WEAKENED",
            Self::Invalidated => "INVALIDATED",
            Self::Expired => "EXPIRED",
            Self::Closed => "CLOSED",
        }
    }
}

/// Captures exact observable conditions at decision time (never fabricates missing pre-signal data).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreSignalSnapshot {
    /// True only if captured from a running recorder prior to signal emission;
    /// false when reconstructed from historical EoD bars.
    pub recorder_pre_signal_available: bool,
    /// Explicit evidence limitation when live pre-signal recorder data is absent.
    pub evidence_limitation: Option<String>,
    pub bid: Option<Decimal>,
    pub ask: Option<Decimal>,
    pub spread_bps: Option<Decimal>,
    pub last_price: Option<Decimal>,
    pub available_bars_count: usize,
    pub source_published_at: Option<DateTime<Utc>>,
    pub received_at: DateTime<Utc>,
    pub instrument_state: String,
    /// From the Market Profile; `None` when no profile is known (never a default zone).
    pub session_timezone: Option<String>,
    pub data_freshness: String,
    pub engine_version: String,
    pub pattern_id: String,
    pub pattern_version: String,
}

/// Strict cohort separation for SAKSI evaluation — cohorts are NEVER pooled into one statistic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaksiCohort {
    /// Legacy Vertical Slice #3 label retained only so old evidence payloads remain readable.
    PrimaryPassedRiskAndEvent,
    /// Primary candidates evaluated without Portfolio Tier-2 limits.
    PrimarySignalQuality,
    /// The same Primary candidates evaluated under the baseline Portfolio Tier-2 limits.
    PrimaryPortfolioConstrained,
    CounterfactualRiskRejected,
    CounterfactualEventLockout,
    CounterfactualRiskAndEventRejected,
}

impl SaksiCohort {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PrimaryPassedRiskAndEvent => "primary_passed_risk_and_event",
            Self::PrimarySignalQuality => "primary_signal_quality",
            Self::PrimaryPortfolioConstrained => "primary_portfolio_constrained",
            Self::CounterfactualRiskRejected => "counterfactual_risk_rejected",
            Self::CounterfactualEventLockout => "counterfactual_event_lockout",
            Self::CounterfactualRiskAndEventRejected => "counterfactual_risk_and_event_rejected",
        }
    }
}

/// First Portfolio Tier-2 rule that blocked a Primary candidate.
///
/// Evaluation order is part of the simulator contract and must not be
/// reordered without measuring the impact against the recorded baseline:
/// hard daily loss, soft daily loss, max concurrent positions, duplicate
/// ticker, then account margin limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier2SkipReason {
    HardDailyLoss,
    SoftDailyLoss,
    MaxConcurrentPositions,
    DuplicateTicker,
    MarginCap,
}

impl Tier2SkipReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::HardDailyLoss => "hard_daily_loss",
            Self::SoftDailyLoss => "soft_daily_loss",
            Self::MaxConcurrentPositions => "max_concurrent_positions",
            Self::DuplicateTicker => "duplicate_ticker",
            Self::MarginCap => "margin_cap",
        }
    }
}

/// Aggregate first-blocker counts for Portfolio Tier-2.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier2Breakdown {
    pub hard_daily_loss: usize,
    pub soft_daily_loss: usize,
    pub max_concurrent_positions: usize,
    pub duplicate_ticker: usize,
    pub margin_cap: usize,
}

impl Tier2Breakdown {
    pub fn total(&self) -> usize {
        self.hard_daily_loss
            + self.soft_daily_loss
            + self.max_concurrent_positions
            + self.duplicate_ticker
            + self.margin_cap
    }

    pub fn record(&mut self, reason: Tier2SkipReason) {
        match reason {
            Tier2SkipReason::HardDailyLoss => self.hard_daily_loss += 1,
            Tier2SkipReason::SoftDailyLoss => self.soft_daily_loss += 1,
            Tier2SkipReason::MaxConcurrentPositions => self.max_concurrent_positions += 1,
            Tier2SkipReason::DuplicateTicker => self.duplicate_ticker += 1,
            Tier2SkipReason::MarginCap => self.margin_cap += 1,
        }
    }
}

/// Portfolio state captured immediately before the Tier-2 decision.
///
/// The snapshot is intentionally taken after positions whose exit date has
/// already been reached are settled, but before the candidate is accepted,
/// skipped, filled, or registered into the portfolio book.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier2PortfolioSnapshot {
    pub evaluation_sequence: usize,
    pub decision_date: NaiveDate,
    /// Deterministic simulation-context timestamp. Historical EoD decisions
    /// do not invent an intraday clock time; this is the decision date in
    /// ISO-8601 calendar form unless a source timestamp is available.
    /// Source publication instant of the decision input, when known; `decision_date` carries the date.
    pub decision_timestamp: Option<DateTime<Utc>>,
    pub equity_idr: Decimal,
    pub open_positions_count: usize,
    pub max_concurrent_positions: usize,
    pub open_tickers: Vec<String>,
    pub conflicting_ticker: Option<String>,
    pub allocated_capital_used_idr: Decimal,
    pub allocated_capital_requested_idr: Decimal,
    /// Account margin limit in IDR (`equity * max_margin_utilization_pct`).
    pub margin_cap_idr: Decimal,
    pub realized_pnl_today_idr: Decimal,
    pub floating_pnl_idr: Decimal,
    pub daily_loss_pct: Decimal,
    pub soft_daily_loss_pct: Decimal,
    pub hard_daily_loss_pct: Decimal,
}

/// Structured Tier-2 audit attached to every Primary Portfolio-Constrained
/// result, whether the candidate was accepted or skipped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier2Audit {
    pub skip_reason: Option<Tier2SkipReason>,
    pub portfolio_snapshot: Tier2PortfolioSnapshot,
}

/// Deterministic conservative outcome taxonomy for P0-C shadow simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaksiOutcome {
    /// Limit entry zone was never met before expiry. Reported separately from win/loss.
    UnfilledExpired,
    /// Passed Tier-1 Risk Screening, blocked by Tier-2 Portfolio Risk Control (overlap/cap/daily stop).
    SkippedPortfolioTier2Limit,
    /// Take profit target reached cleanly without ambiguity.
    TakeProfitHit,
    /// Stop loss reached cleanly on normal bar.
    StopLossHit,
    /// Both TP and SL fell inside the same OHLC bar; deterministic conservative policy assumes SL first.
    /// Explicitly flagged ambiguous (NOT proof of actual intra-candle path).
    AmbiguousConservativeSlFirst,
    /// Price gapped strictly beyond SL; exited at first executable price (`actual_simulated_risk > planned_risk`).
    GapThroughSl,
    /// Position held through evaluation horizon and closed at first executable price after horizon.
    TimeoutClose,
    /// Instrument remained suspended through end of observation window: exposure retained,
    /// last valid price recorded as `stale_mark_price`, distinguished from economic liquidation.
    FrozenSuspendedStaleMark,
}

impl SaksiOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UnfilledExpired => "unfilled_expired",
            Self::SkippedPortfolioTier2Limit => "skipped_portfolio_tier2_limit",
            Self::TakeProfitHit => "take_profit_hit",
            Self::StopLossHit => "stop_loss_hit",
            Self::AmbiguousConservativeSlFirst => "ambiguous_conservative_sl_first",
            Self::GapThroughSl => "gap_through_sl",
            Self::TimeoutClose => "timeout_close",
            Self::FrozenSuspendedStaleMark => "frozen_suspended_stale_mark",
        }
    }

    pub fn is_filled_trade(&self) -> bool {
        matches!(
            self,
            Self::TakeProfitHit
                | Self::StopLossHit
                | Self::AmbiguousConservativeSlFirst
                | Self::GapThroughSl
                | Self::TimeoutClose
                | Self::FrozenSuspendedStaleMark
        )
    }
}

/// Versioned simulation contract manifest stored alongside every SAKSI run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationManifest {
    pub run_id: String,
    pub simulator_version: String,
    pub engine_version: String,
    pub rules_version: String,
    /// SHA-256 of the canonical master rules config document used for the run (ADR-032).
    pub rules_sha256: String,
    pub cost_model_version: String,
    /// SHA-256 of the canonical cost model config document used for the run (ADR-032).
    pub cost_model_sha256: String,
    pub data_origin_class: DataOriginClass,
    pub fill_policy: String,
    pub tp_sl_ambiguity_policy: String,
    pub suspension_policy: String,
    pub horizon_bars: u32,
}

/// Append-only Evidence Ledger entry linking a single candidate (`signal_id`) to its simulated consequence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaksiTradeResult {
    pub signal_id: String,
    pub cohort: SaksiCohort,
    pub lifecycle_final: CandidateLifecycle,
    pub listing_id: ListingId,
    pub symbol: Symbol,
    pub isin: Option<Isin>,
    pub segment: VenueSegment,
    pub decision_date: NaiveDate,
    /// One-based sequence among SIGNAL_CANDIDATE records in deterministic
    /// `(decision_date, signal_id)` evaluation order.
    #[serde(default)]
    pub evaluation_sequence: usize,
    pub pre_signal_snapshot: PreSignalSnapshot,
    /// Present only for Primary Portfolio-Constrained results.
    #[serde(default)]
    pub tier2_audit: Option<Tier2Audit>,
    pub entry_zone_low: Decimal,
    pub entry_zone_high: Decimal,
    pub stop_loss: Decimal,
    pub take_profit_gross: Decimal,
    pub fill_date: Option<NaiveDate>,
    pub fill_price: Option<Decimal>,
    pub exit_date: Option<NaiveDate>,
    pub exit_price: Option<Decimal>,
    pub outcome: SaksiOutcome,
    pub is_ambiguous: bool,
    pub stale_mark_price: Option<Decimal>,
    pub exposure_retained_while_suspended: bool,
    pub lots: Decimal,
    pub shares: Decimal,
    pub gross_pnl_idr: Decimal,
    pub total_cost_idr: Decimal,
    pub net_pnl_idr: Decimal,
    pub planned_risk_idr: Decimal,
    pub actual_simulated_risk_idr: Decimal,
    pub r_multiple_net: Option<f64>,
    pub mfe_r: Option<f64>,
    pub mae_r: Option<f64>,
    pub bars_held: u32,
    pub audit_note: String,
}

/// Aggregate metrics computed strictly within ONE cohort (never pooling primary + counterfactual).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CohortSummary {
    pub cohort: SaksiCohort,
    pub candidates_total: usize,
    pub filled_trades: usize,
    pub unfilled_expired: usize,
    pub skipped_portfolio_tier2: usize,
    #[serde(default)]
    pub tier2_breakdown: Tier2Breakdown,
    pub tp_hits: usize,
    pub sl_hits: usize,
    pub ambiguous_conservative_sl_first: usize,
    pub gap_through_sl: usize,
    pub timeout_closes: usize,
    pub frozen_suspended_stale_mark: usize,
    pub win_rate_closed_filled: Option<f64>,
    pub net_expectancy_r: Option<f64>,
    pub total_net_pnl_idr: Decimal,
    pub total_cost_idr: Decimal,
    pub max_drawdown_r: f64,
    pub avg_mfe_r: Option<f64>,
    pub avg_mae_r: Option<f64>,
}

/// Complete auditable SAKSI evaluation report preserving 3-gate separation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaksiReport {
    pub manifest: SimulationManifest,
    pub golden_replay_digest_sha256: String,
    pub total_evaluated_records: usize,
    pub abstain_no_setup_count: usize,
    pub abstain_insufficient_data_count: usize,
    /// Backward-compatible alias for `primary_portfolio_constrained_cohort`.
    pub primary_cohort: CohortSummary,
    #[serde(default)]
    pub primary_signal_quality_cohort: Option<CohortSummary>,
    #[serde(default)]
    pub primary_portfolio_constrained_cohort: Option<CohortSummary>,
    pub counterfactual_risk_rejected: CohortSummary,
    pub counterfactual_event_lockout: CohortSummary,
    pub counterfactual_risk_and_event_rejected: CohortSummary,
    pub assumption_validity_notes: Vec<String>,
    pub gate_separation_notice: String,
}
