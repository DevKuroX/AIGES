use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::identity::{Board, Isin, Ticker};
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
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    pub spread_bps: Option<f64>,
    pub last_price: Option<f64>,
    pub available_bars_count: usize,
    pub source_published_at: Option<String>,
    pub received_at: String,
    pub instrument_state: String,
    pub session_timezone: String,
    pub data_freshness: String,
    pub engine_version: String,
    pub pattern_id: String,
    pub pattern_version: String,
}

/// Strict cohort separation for SAKSI evaluation — cohorts are NEVER pooled into one statistic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaksiCohort {
    PrimaryPassedRiskAndEvent,
    CounterfactualRiskRejected,
    CounterfactualEventLockout,
    CounterfactualRiskAndEventRejected,
}

impl SaksiCohort {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PrimaryPassedRiskAndEvent => "primary_passed_risk_and_event",
            Self::CounterfactualRiskRejected => "counterfactual_risk_rejected",
            Self::CounterfactualEventLockout => "counterfactual_event_lockout",
            Self::CounterfactualRiskAndEventRejected => "counterfactual_risk_and_event_rejected",
        }
    }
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
    pub cost_model_version: String,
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
    pub ticker: Ticker,
    pub isin: Option<Isin>,
    pub board: Board,
    pub decision_date: NaiveDate,
    pub pre_signal_snapshot: PreSignalSnapshot,
    pub entry_zone_low: f64,
    pub entry_zone_high: f64,
    pub stop_loss: f64,
    pub take_profit_gross: f64,
    pub fill_date: Option<NaiveDate>,
    pub fill_price: Option<f64>,
    pub exit_date: Option<NaiveDate>,
    pub exit_price: Option<f64>,
    pub outcome: SaksiOutcome,
    pub is_ambiguous: bool,
    pub stale_mark_price: Option<f64>,
    pub exposure_retained_while_suspended: bool,
    pub lots: i64,
    pub shares: i64,
    pub gross_pnl_idr: f64,
    pub total_cost_idr: f64,
    pub net_pnl_idr: f64,
    pub planned_risk_idr: f64,
    pub actual_simulated_risk_idr: f64,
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
    pub tp_hits: usize,
    pub sl_hits: usize,
    pub ambiguous_conservative_sl_first: usize,
    pub gap_through_sl: usize,
    pub timeout_closes: usize,
    pub frozen_suspended_stale_mark: usize,
    pub win_rate_closed_filled: Option<f64>,
    pub net_expectancy_r: Option<f64>,
    pub total_net_pnl_idr: f64,
    pub total_cost_idr: f64,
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
    pub primary_cohort: CohortSummary,
    pub counterfactual_risk_rejected: CohortSummary,
    pub counterfactual_event_lockout: CohortSummary,
    pub counterfactual_risk_and_event_rejected: CohortSummary,
    pub assumption_validity_notes: Vec<String>,
    pub gate_separation_notice: String,
}
