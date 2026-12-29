//! Portfolio-level Risk Engine additions (B-04b / P0B-03): FR-RISK-04 (daily loss circuit
//! breaker), FR-RISK-16 (combined risk without double counting), FR-RISK-19 (aggregate
//! stressed exposure, swap stress band, conditional gap profile), and cluster limits
//! (OD-23d).
//!
//! Pure and deterministic: zero I/O, zero system clock reads (`decision_time` explicit), all
//! money/risk arithmetic in `rust_decimal::Decimal` (ADR-031), all thresholds from versioned
//! hashed TOML configs (ADR-032). Fail-closed: missing/expired gap profile, missing FX,
//! missing SL, or a `synthetic_test_only` profile on the production path never pass silently.

use std::collections::BTreeMap;

pub use aiges_domain::config::RETROSPECTIVE_GAP_PROFILE_LABEL;
use aiges_domain::config::{
    validate_gap_profile_mode, GapProfileAccessMode, GapProfileConfigV2, GapQuantiles,
    Tier1MasterRulesV2,
};
use aiges_domain::{
    Availability, CostModel, Decimal, Direction, FxRateQuote, GapProfileConfig, GapProfileEntry,
    MarketClass, RiskDecision, SwapCostModel, VenueCalendar,
};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

use crate::tier1::{
    compute_exposure_breakdown, compute_net_rr_and_breakeven, entry_cost_per_lot_account,
    evaluate_tier1_risk_with_mode, exit_cost_per_lot_account, exit_cost_per_lot_with_quotes,
    floor_lot_to_step, resolve_fx_rate, verify_all_limits_at_lot, AccountRiskSnapshot,
    ExposureBreakdown, InstrumentRiskSpec, OpenPositionExposure, Tier1Proposal,
    Tier1RiskAssessment, REASON_BELOW_LOT_MIN_STRESSED_RISK, REASON_FX_CONVERSION_UNAVAILABLE,
    REASON_GAP_PROFILE_UNAVAILABLE, REASON_LIMIT_BREACHED_AT_FINAL_LOT,
    REASON_REDUCED_BY_STRESSED_RISK,
};

pub const REASON_DAILY_LOSS_SOFT_STOP: &str = "daily_loss_soft_stop";
pub const REASON_DAILY_LOSS_HARD_STOP: &str = "daily_loss_hard_stop";
pub const REASON_SOFT_STOP_REOPENED_BY_OWNER: &str = "soft_stop_reopened_by_owner";
pub const REASON_OPEN_POSITION_SL_MISSING: &str = "open_position_sl_missing";
pub const REASON_GAP_PROFILE_UNAVAILABLE_OPEN_POSITION: &str =
    "gap_profile_unavailable_open_position";
/// An open position carries a non-positive lot, contract size, or exit price.
pub const REASON_INVALID_OPEN_POSITION_INPUTS: &str = "invalid_position_inputs";
/// The day-start equity anchor does not belong to the current UTC trading day.
pub const REASON_DAILY_ANCHOR_STALE: &str = "daily_anchor_stale";
/// The account snapshot is older than its declared maximum age, or dated in the future.
pub const REASON_ACCOUNT_SNAPSHOT_STALE: &str = "account_snapshot_stale";
/// No cost model for the instrument, or one with a different contract size.
pub const REASON_COST_MODEL_UNAVAILABLE: &str = "cost_model_unavailable";
pub const REASON_AGGREGATE_RISK_CAPACITY_EXHAUSTED: &str = "aggregate_risk_capacity_exhausted";
pub const REASON_STRESSED_AGGREGATE_BUDGET_EXHAUSTED: &str = "stressed_aggregate_budget_exhausted";
pub const REASON_CLUSTER_LIMIT_EXCEEDED: &str = "cluster_exposure_limit_exceeded";
pub const REASON_REDUCED_BY_AGGREGATE_RISK: &str = "reduced_by_aggregate_risk";
pub const REASON_REDUCED_BY_STRESSED_AGGREGATE: &str = "reduced_by_stressed_aggregate";
pub const REASON_REDUCED_BY_CLUSTER_LIMIT: &str = "reduced_by_cluster_limit";
pub const REASON_ALLOW_PASSED_ALL_PORTFOLIO_LIMITS: &str = "passed_all_tier1_and_portfolio_limits";

/// Trading-day boundary for forex and crypto is 00:00 UTC (OD-23a). Returns the UTC date.
pub fn trading_day_for(now_utc: DateTime<Utc>) -> NaiveDate {
    now_utc.date_naive()
}

/// Rolls the daily anchor at 00:00 UTC: when `now_utc` is on a later UTC date than the
/// anchor's trading day, a new trading day starts with `equity_now` as day-start equity.
pub fn roll_daily_anchor(
    trading_day: NaiveDate,
    equity_day_start: Decimal,
    now_utc: DateTime<Utc>,
    equity_now: Decimal,
) -> (NaiveDate, Decimal) {
    let today = trading_day_for(now_utc);
    if today > trading_day {
        (today, equity_now)
    } else {
        (trading_day, equity_day_start)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailyLossStatus {
    Normal,
    SoftStop,
    HardStop,
    /// The day-start anchor does not belong to today, so today's loss is not known.
    Unknown,
}

/// Circuit-breaker state of one account for one UTC trading day. A stop that was hit stays
/// hit until the next 00:00 UTC even when equity recovers (FR-RISK-04, OD-23b).
///
/// The caller persists `DailyLossAssessment::stop_state` after every evaluation (an equity
/// update between proposals counts too), passes it back, and starts the next trading day
/// with `DailyStopState::new(day)` together with `roll_daily_anchor`. State of another day is
/// never applied: neither its stops nor the owner's permission to reopen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyStopState {
    pub trading_day: NaiveDate,
    pub hard_stop_hit: bool,
    pub soft_stop_hit: bool,
    /// Owner decision to reopen today's soft stop; never overrides a hard stop.
    pub soft_stop_reopened_by_owner: bool,
}

impl DailyStopState {
    pub fn new(trading_day: NaiveDate) -> Self {
        Self {
            trading_day,
            hard_stop_hit: false,
            soft_stop_hit: false,
            soft_stop_reopened_by_owner: false,
        }
    }
}

impl DailyLossStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::SoftStop => "soft_stop",
            Self::HardStop => "hard_stop",
            Self::Unknown => "unknown",
        }
    }
}

/// FR-RISK-04 daily loss assessment (`Equity_start(day boundary) - Equity_now`, equity
/// including floating PnL is supplied by the caller as `equity_now`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyLossAssessment {
    pub trading_day: NaiveDate,
    pub day_start_utc: DateTime<Utc>,
    pub equity_day_start: Decimal,
    pub equity_now: Decimal,
    pub current_loss: Decimal,
    pub current_loss_pct: Decimal,
    pub soft_limit_amount: Decimal,
    pub hard_limit_amount: Decimal,
    pub remaining_hard_capacity: Decimal,
    pub status: DailyLossStatus,
    /// State after this evaluation, to be persisted by the caller.
    pub stop_state: DailyStopState,
    pub reason_codes: Vec<String>,
    pub reasons: Vec<String>,
}

/// Evaluates the daily loss circuit breaker at `now_utc` (pure, OD-23a/b). It never rolls the
/// anchor: an anchor from another day gives `Unknown`, not a loss of zero.
pub fn evaluate_daily_loss(
    trading_day: NaiveDate,
    equity_day_start: Decimal,
    now_utc: DateTime<Utc>,
    equity_now: Decimal,
    rules: &Tier1MasterRulesV2,
    stop_state: DailyStopState,
) -> DailyLossAssessment {
    let mut out = DailyLossAssessment {
        trading_day,
        day_start_utc: trading_day
            .and_hms_opt(0, 0, 0)
            .expect("valid midnight")
            .and_utc(),
        equity_day_start,
        equity_now,
        current_loss: Decimal::ZERO,
        current_loss_pct: Decimal::ZERO,
        soft_limit_amount: Decimal::ZERO,
        hard_limit_amount: Decimal::ZERO,
        remaining_hard_capacity: Decimal::ZERO,
        status: DailyLossStatus::Unknown,
        stop_state,
        reason_codes: Vec::new(),
        reasons: Vec::new(),
    };
    let today = trading_day_for(now_utc);
    if trading_day != today || stop_state.trading_day != today {
        // The caller must roll once with `roll_daily_anchor` at 00:00 UTC and persist it.
        out.reason_codes.push(REASON_DAILY_ANCHOR_STALE.to_string());
        out.reasons.push(format!(
            "day-start equity belongs to trading day {trading_day} and the stop state to {}, not both to {today}; today's loss state is unknown (fail-closed HALT)",
            stop_state.trading_day
        ));
        return out;
    }
    if equity_day_start <= Decimal::ZERO {
        out.status = DailyLossStatus::HardStop;
        out.current_loss_pct = Decimal::ONE;
        out.reason_codes
            .push(REASON_DAILY_LOSS_HARD_STOP.to_string());
        out.reasons.push(format!(
            "day-start equity {equity_day_start} is not positive; daily loss state cannot be validated (fail-closed)"
        ));
        return out;
    }

    let pct = |v: Decimal| (v * Decimal::from(100)).round_dp(2);
    out.current_loss = (equity_day_start - equity_now).max(Decimal::ZERO);
    out.current_loss_pct = out.current_loss / equity_day_start;
    out.soft_limit_amount = equity_day_start * rules.soft_daily_loss_pct;
    out.hard_limit_amount = equity_day_start * rules.hard_daily_loss_pct;
    out.remaining_hard_capacity = (out.hard_limit_amount - out.current_loss).max(Decimal::ZERO);
    out.stop_state.hard_stop_hit |= out.current_loss >= out.hard_limit_amount;
    out.stop_state.soft_stop_hit |= out.current_loss >= out.soft_limit_amount;

    let numbers = format!(
        "loss now {} ({}%), soft limit {} ({}%), hard limit {} ({}%) on trading day {trading_day}",
        out.current_loss.round_dp(4),
        pct(out.current_loss_pct),
        out.soft_limit_amount.round_dp(4),
        pct(rules.soft_daily_loss_pct),
        out.hard_limit_amount.round_dp(4),
        pct(rules.hard_daily_loss_pct),
    );
    let (status, code, reason) = if out.stop_state.hard_stop_hit {
        (
            DailyLossStatus::HardStop,
            REASON_DAILY_LOSS_HARD_STOP,
            "HARD daily loss limit was hit today; all new entries blocked until next 00:00 UTC",
        )
    } else if out.stop_state.soft_stop_hit && !stop_state.soft_stop_reopened_by_owner {
        (
            DailyLossStatus::SoftStop,
            REASON_DAILY_LOSS_SOFT_STOP,
            "SOFT daily loss limit was hit today; new entries blocked (reopenable by owner)",
        )
    } else if out.stop_state.soft_stop_hit {
        (
            DailyLossStatus::Normal,
            REASON_SOFT_STOP_REOPENED_BY_OWNER,
            "soft daily loss limit was hit today and reopened by owner (OD-23b)",
        )
    } else {
        out.status = DailyLossStatus::Normal;
        return out;
    };
    out.status = status;
    out.reason_codes.push(code.to_string());
    out.reasons.push(format!("{reason}: {numbers}"));
    out
}

/// Gap condition chosen for an instrument/position (OD-22d).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapCondition {
    IntraSession,
    CrossClose,
}

impl GapCondition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::IntraSession => "intra_session",
            Self::CrossClose => "cross_close",
        }
    }
}

/// Selected effective `G` for one instrument/condition with provenance (OD-22c/22d, K-41).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveGap {
    pub condition: GapCondition,
    pub gap_price: Decimal,
    pub observations: u64,
    pub profile_version: String,
    pub profile_sha256: String,
    pub profile_status: String,
    pub profile_data_cutoff: DateTime<Utc>,
    pub profile_recorded_at: DateTime<Utc>,
    pub retrospective: bool,
    pub retrospective_label: Option<String>,
    pub profiles_considered: usize,
    pub selection_note: String,
}

/// Identifies a gap profile used in an assessment (version + hash + status + K-41 provenance).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapProfileRef {
    pub version: String,
    pub sha256: String,
    pub status: String,
    pub data_cutoff: DateTime<Utc>,
    pub recorded_at: DateTime<Utc>,
    pub retrospective: bool,
    pub retrospective_label: Option<String>,
}

/// One open position with the fields needed for forward/stressed exposure (FR-RISK-16/19).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenPositionRisk {
    pub canonical_instrument: String,
    pub asset_class: MarketClass,
    pub base_currency: Option<String>,
    pub quote_currency: String,
    pub direction: Direction,
    pub lot_size: Decimal,
    pub contract_size: Decimal,
    pub entry_price: Decimal,
    /// Current bid quote (exit side for a long position).
    pub current_bid: Decimal,
    /// Current ask quote (exit side for a short position).
    pub current_ask: Decimal,
    /// Time of the bid/ask quote.
    pub quote_as_of_utc: DateTime<Utc>,
    /// Maximum quote age. The caller sets it from the venue state: the last quote before a
    /// scheduled close stays usable while that venue is closed.
    pub quote_max_age_seconds: i64,
    /// Structural stop-loss; `None` means missing/unconfirmed (OD-23c).
    pub stop_loss: Option<Decimal>,
    /// Maximum remaining holding horizon from `decision_time` (conditional G and swap nights).
    pub max_holding_horizon_seconds: i64,
    /// Optional venue id used to select the venue calendar (e.g. `EXNESS:EURUSD`).
    pub venue_id: Option<String>,
}

impl OpenPositionRisk {
    /// Price to close now: bid for a long position, ask for a short position.
    pub fn current_exit_price(&self) -> Decimal {
        match self.direction {
            Direction::Long => self.current_bid,
            Direction::Short => self.current_ask,
        }
    }
}

/// Per-position forward/stressed exposure breakdown (account currency).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionRiskBreakdown {
    pub canonical_instrument: String,
    pub direction: Direction,
    pub lot_size: Decimal,
    pub current_exit_price: Decimal,
    pub stop_loss: Option<Decimal>,
    pub sl_missing: bool,
    pub notional_now: Decimal,
    pub forward_exposure: Decimal,
    pub stressed_exposure: Decimal,
    pub swap_stress: Decimal,
    pub gap_condition: Option<GapCondition>,
    pub effective_gap: Option<Decimal>,
    pub gap_profile_version: Option<String>,
    pub gap_profile_sha256: Option<String>,
    pub gap_profile_data_cutoff: Option<DateTime<Utc>>,
    pub gap_profile_recorded_at: Option<DateTime<Utc>>,
    pub gap_profile_retrospective: bool,
    pub gap_profile_retrospective_label: Option<String>,
    pub fx_quote_to_account: Option<Decimal>,
    pub fx_source: Option<String>,
    pub reason_codes: Vec<String>,
    pub reasons: Vec<String>,
}

/// Account snapshot for the portfolio risk path (equity includes floating PnL).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountPortfolioSnapshot {
    pub account_id: String,
    pub account_currency: String,
    pub equity_now: Decimal,
    pub equity_day_start: Decimal,
    pub margin_used: Decimal,
    pub open_positions: Vec<OpenPositionRisk>,
    /// Time equity, margin, and positions were read from the broker.
    pub as_of_utc: DateTime<Utc>,
    pub max_age_seconds: i64,
}

/// New proposal with its risk spec, venue, and maximum holding horizon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioProposal {
    pub tier1: Tier1Proposal,
    pub spec: InstrumentRiskSpec,
    pub max_holding_horizon_seconds: i64,
    pub venue_id: Option<String>,
}

/// Complete input of the pure portfolio risk evaluation (B-04b).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioRiskRequest {
    pub proposal: PortfolioProposal,
    pub account: AccountPortfolioSnapshot,
    /// Trading day of `equity_day_start` (UTC date; boundary 00:00 UTC, OD-23a).
    pub trading_day: NaiveDate,
    /// Persisted circuit-breaker state of `trading_day`.
    pub daily_stop: DailyStopState,
}

/// Structured portfolio-level risk assessment (B-04a + B-04b in one result).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioRiskAssessment {
    pub decision: RiskDecision,
    pub account_id: String,
    pub account_currency: String,
    pub rules_version: String,
    pub rules_sha256: String,
    pub rules_status: String,
    pub cost_model_version: String,
    pub cost_model_sha256: String,
    pub gap_profile_refs: Vec<GapProfileRef>,
    /// True iff any gap profile used in this assessment was recorded after `decision_time` (K-41).
    pub retrospective_gap_profile_used: bool,
    /// Exact K-41 disclosure label when [`Self::retrospective_gap_profile_used`] is true.
    pub retrospective_gap_profile_label: Option<String>,
    pub daily_loss: DailyLossAssessment,
    pub open_positions: Vec<PositionRiskBreakdown>,
    pub forward_exposure_open_total: Decimal,
    pub stressed_exposure_open_total: Decimal,
    pub swap_stress_open_total: Decimal,
    pub proposal_gap_condition: Option<GapCondition>,
    pub proposal_gap_price: Option<Decimal>,
    pub swap_stress_proposal: Decimal,
    pub planned_risk_budget: Decimal,
    pub stressed_risk_budget: Decimal,
    pub portfolio_stress_budget: Decimal,
    pub remaining_hard_capacity: Decimal,
    pub lot_by_tier1: Decimal,
    pub lot_by_stressed_per_trade: Decimal,
    pub lot_by_aggregate_risk: Decimal,
    pub lot_by_stressed_aggregate: Decimal,
    pub lot_by_cluster: Decimal,
    pub lot_size: Decimal,
    pub planned_risk: Decimal,
    pub stressed_risk: Decimal,
    pub entry_cost_total: Decimal,
    pub exit_cost_at_sl_total: Decimal,
    pub roundtrip_cost_at_tp_total: Decimal,
    pub net_tp: Decimal,
    pub net_rr: Decimal,
    pub breakeven_winrate: Option<Decimal>,
    pub margin_required: Decimal,
    pub margin_utilization_after_pct: Decimal,
    pub exposure: ExposureBreakdown,
    pub cluster_limit_amount: Decimal,
    pub cluster_exposures: BTreeMap<String, Decimal>,
    pub aggregate_risk_used: Decimal,
    pub aggregate_stress_used: Decimal,
    /// B-04a single-proposal assessment for the effective conditional G (regression anchor).
    pub tier1_baseline: Option<Tier1RiskAssessment>,
    pub reason_codes: Vec<String>,
    pub reasons: Vec<String>,
}

/// True when `as_of` is not in the future and at most `max_age_seconds` old.
pub(crate) fn is_fresh(as_of: DateTime<Utc>, max_age_seconds: i64, now: DateTime<Utc>) -> bool {
    max_age_seconds >= 0
        && as_of <= now
        && now - as_of <= Duration::try_seconds(max_age_seconds).unwrap_or(Duration::MAX)
}

/// Cost models by canonical instrument. Swap, commission, and contract size differ per
/// instrument, so a model is never reused for another one.
pub type CostModels = BTreeMap<String, CostModel>;

/// Model of `instrument` (case-insensitive) when its contract size matches the position/spec.
/// Two models for one instrument are ambiguous and count as none.
pub(crate) fn cost_model_for<'a>(
    models: &'a CostModels,
    instrument: &str,
    contract_size: Decimal,
) -> Option<&'a CostModel> {
    let mut matches = models
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case(instrument));
    match (matches.next(), matches.next()) {
        (Some((_, m)), None) if m.contract_size == contract_size => Some(m),
        _ => None,
    }
}

/// A forex pair needs both currencies, otherwise one side of its exposure is not counted.
fn currencies_known(asset_class: MarketClass, base: Option<&str>, quote: &str) -> bool {
    !quote.trim().is_empty()
        && (asset_class != MarketClass::Forex || base.is_some_and(|b| !b.trim().is_empty()))
}

fn parse_hms_or_hm(raw: &str) -> Option<NaiveTime> {
    let s = raw.trim();
    NaiveTime::parse_from_str(s, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M"))
        .ok()
}

fn select_latest_calendar<'a>(
    date: NaiveDate,
    at_utc: DateTime<Utc>,
    calendars: &[&'a VenueCalendar],
) -> Option<&'a VenueCalendar> {
    let mut applicable: Vec<&VenueCalendar> = calendars
        .iter()
        .copied()
        .filter(|cal| cal.covers_date(date) && cal.recorded_at <= at_utc)
        .collect();
    if applicable.is_empty() {
        return None;
    }
    applicable.sort_by(|a, b| {
        a.recorded_at
            .cmp(&b.recorded_at)
            .then_with(|| a.calendar_version.cmp(&b.calendar_version))
            .then_with(|| a.calendar_id.cmp(&b.calendar_id))
    });
    applicable.last().copied()
}

fn horizon_crosses_market_closure_refs(
    decision_time: DateTime<Utc>,
    horizon_seconds: i64,
    calendars: &[&VenueCalendar],
) -> bool {
    // A non-positive horizon is unknown or overdue, not "closes immediately" (fail-closed).
    if horizon_seconds <= 0 {
        return true;
    }
    // Without a calendar we cannot prove the market stays open through the horizon, so the
    // conservative cross-close G is used (fail-closed, OD-22d).
    if calendars.is_empty() {
        return true;
    }
    let Some(end) = decision_time.checked_add_signed(Duration::seconds(horizon_seconds)) else {
        return true;
    };
    let start_date = decision_time.date_naive();
    let end_date = end.date_naive();
    let mut cursor = decision_time;
    let mut date = start_date;
    let mut iterations = 0usize;
    while date <= end_date {
        if cursor >= end {
            return false;
        }
        iterations += 1;
        if iterations > 800 {
            return true;
        }
        let Some(cal) = select_latest_calendar(date, decision_time, calendars) else {
            return true;
        };
        let Some(day) = cal.day_on(date) else {
            return true;
        };
        if day.availability != Availability::Open {
            return true;
        }
        let day_start = date.and_hms_opt(0, 0, 0).expect("valid midnight").and_utc();
        let day_end = day_start + Duration::days(1);
        if day.sessions.is_empty() {
            if day_end > cursor {
                cursor = day_end;
            }
        } else {
            let mut sessions: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
            for s in &day.sessions {
                if !s.timezone.eq_ignore_ascii_case("UTC") {
                    return true;
                }
                let (Some(open), Some(close)) = (
                    parse_hms_or_hm(&s.open_time_local),
                    parse_hms_or_hm(&s.close_time_local),
                ) else {
                    return true;
                };
                let s_start = date.and_time(open).and_utc();
                let s_end = date.and_time(close).and_utc() + Duration::seconds(1);
                sessions.push((s_start, s_end));
            }
            sessions.sort();
            for (s_start, s_end) in sessions {
                if s_end <= cursor {
                    continue;
                }
                if s_start > cursor {
                    // Market closed between cursor and the next session inside the horizon.
                    return true;
                }
                if s_end > cursor {
                    cursor = s_end;
                }
                if cursor >= end {
                    return false;
                }
            }
        }
        if cursor >= end {
            return false;
        }
        if day_end < cursor {
            return true;
        }
        date = match date.succ_opt() {
            Some(d) => d,
            None => return true,
        };
    }
    cursor < end
}

/// True when the market is closed at some instant inside `[decision_time,
/// decision_time + horizon_seconds]` according to the calendars. Missing/unsupported
/// calendar data returns `true` (conservative cross-close, OD-22d).
pub fn horizon_crosses_market_closure(
    decision_time: DateTime<Utc>,
    horizon_seconds: i64,
    calendars: &[VenueCalendar],
) -> bool {
    let refs: Vec<&VenueCalendar> = calendars.iter().collect();
    horizon_crosses_market_closure_refs(decision_time, horizon_seconds, &refs)
}

fn matching_calendars<'a>(
    calendars: &'a [VenueCalendar],
    venue_id: Option<&str>,
    instrument: &str,
) -> Vec<&'a VenueCalendar> {
    match venue_id {
        Some(v) => calendars
            .iter()
            .filter(|c| c.venue_id.as_str().eq_ignore_ascii_case(v))
            .collect(),
        None => {
            let inst = instrument.to_uppercase();
            let suffix = format!(":{inst}");
            calendars
                .iter()
                .filter(|c| {
                    let vid = c.venue_id.as_str().to_uppercase();
                    vid == inst || vid.ends_with(&suffix)
                })
                .collect()
        }
    }
}

/// Selects the effective `G` for `instrument` at `decision_time` (OD-22c/22d/22e, K-41):
/// - condition from the venue calendar over `horizon_seconds` (cross-close if the position
///   can cross a market closure before the horizon, otherwise intra-session);
/// - among all valid profiles (`data_cutoff <= valid_from <= decision_time < valid_to`) that
///   have the instrument and the needed group, picks the LARGEST G, never the sum and never
///   the smallest; on equal G the profile recorded last wins (then the larger hash), so the
///   result never depends on input order and a retrospective profile is always disclosed;
/// - profiles with `recorded_at > decision_time` are marked retrospective from timestamps (K-41);
/// - missing/expired profile or missing group returns `Ok(None)` (fail-closed);
/// - `synthetic_test_only` on the production path returns `Err` (F-75).
#[allow(clippy::too_many_arguments)]
pub fn select_effective_gap(
    instrument: &str,
    decision_time: DateTime<Utc>,
    horizon_seconds: i64,
    venue_id: Option<&str>,
    calendars: &[VenueCalendar],
    profiles: &[GapProfileConfigV2],
    mode: GapProfileAccessMode,
) -> Result<Option<EffectiveGap>, String> {
    for p in profiles {
        validate_gap_profile_mode(&p.status, mode).map_err(|e| e.to_string())?;
    }
    let cals = matching_calendars(calendars, venue_id, instrument);
    let crosses = horizon_crosses_market_closure_refs(decision_time, horizon_seconds, &cals);
    let condition = if crosses {
        GapCondition::CrossClose
    } else {
        GapCondition::IntraSession
    };
    let mut best: Option<(Decimal, u64, &GapProfileConfigV2)> = None;
    let mut considered = 0usize;
    for p in profiles {
        let Some(entry) = p.entry_for(instrument, decision_time) else {
            continue;
        };
        let group: Option<&GapQuantiles> = match condition {
            GapCondition::IntraSession => entry.intra_session.as_ref(),
            GapCondition::CrossClose => entry.cross_close.as_ref(),
        };
        let Some(q) = group else {
            continue;
        };
        considered += 1;
        let g = q.gap();
        let better = match &best {
            None => true,
            Some((cur, _, b)) => (g, p.recorded_at, &p.sha256) > (*cur, b.recorded_at, &b.sha256),
        };
        if better {
            best = Some((g, q.observations, p));
        }
    }
    let Some((gap_price, observations, p)) = best else {
        return Ok(None);
    };
    let retrospective = p.is_retrospective_at(decision_time);
    let retrospective_label = p.retrospective_label_at(decision_time).map(str::to_string);
    Ok(Some(EffectiveGap {
        condition,
        gap_price,
        observations,
        profile_version: p.version.clone(),
        profile_sha256: p.sha256.clone(),
        profile_status: p.status.clone(),
        profile_data_cutoff: p.data_cutoff,
        profile_recorded_at: p.recorded_at,
        retrospective,
        retrospective_label,
        profiles_considered: considered,
        selection_note: format!(
            "condition={}; profiles_considered={considered}; chosen=max G among valid profiles (OD-22c), not summed",
            condition.as_str()
        ),
    }))
}

/// Number of rollover nights a position can be held over within `horizon_seconds`
/// (ceil(horizon / 24h)). A non-positive horizon is unknown or overdue, not "already closed":
/// it counts at least one night, like the conservative cross-close G.
pub fn nights_over_horizon(horizon_seconds: i64) -> u32 {
    u32::try_from(horizon_seconds.max(1).unsigned_abs().div_ceil(86_400)).unwrap_or(u32::MAX)
}

/// Debit swap cost per lot per night for `direction` (credit swap does not reduce stressed
/// risk; only a debit swap adds to stressed exposure, OD-22a).
pub fn swap_debit_per_lot_per_night(cost_model: &CostModel, direction: Direction) -> Decimal {
    match &cost_model.swap {
        SwapCostModel::NotApplicable => Decimal::ZERO,
        SwapCostModel::PerNight {
            long_per_lot_per_night,
            short_per_lot_per_night,
            ..
        } => {
            let rate = match direction {
                Direction::Long => *long_per_lot_per_night,
                Direction::Short => *short_per_lot_per_night,
            };
            (-rate).max(Decimal::ZERO)
        }
    }
}

/// Worst-case number of swap charges over `nights` consecutive rollovers, using the cost
/// model's `day_multipliers` (e.g. triple swap on Wednesday). The rollover weekday depends on
/// a DST timezone (F-27), so the maximum over every possible start weekday is used.
pub fn worst_case_swap_charges(cost_model: &CostModel, nights: u32) -> Decimal {
    let SwapCostModel::PerNight { rollover, .. } = &cost_model.swap else {
        return Decimal::ZERO;
    };
    let m = &rollover.day_multipliers;
    let week: Decimal = m.iter().copied().sum();
    let rem = (nights % 7) as usize;
    let worst_partial = (0..7)
        .map(|start| (0..rem).map(|i| m[(start + i) % 7]).sum::<Decimal>())
        .max()
        .unwrap_or(Decimal::ZERO);
    Decimal::from(nights / 7) * week + worst_partial
}

/// Swap uncertainty band added to stressed risk per lot (OD-22a):
/// `debit swap per night * worst-case charges over the nights * (1 + band)` converted to
/// account currency.
pub fn swap_stress_per_lot(
    cost_model: &CostModel,
    direction: Direction,
    horizon_seconds: i64,
    band: Decimal,
    fx_cm_to_account: Decimal,
) -> Decimal {
    swap_debit_per_lot_per_night(cost_model, direction)
        * worst_case_swap_charges(cost_model, nights_over_horizon(horizon_seconds))
        * (Decimal::ONE + band)
        * fx_cm_to_account
}

/// Cluster keys (OD-23d): FX pairs belong to both their base and quote currency clusters;
/// crypto is one cluster; other asset classes fall back to their asset class label.
pub fn cluster_keys_for(
    asset_class: MarketClass,
    base_currency: Option<&str>,
    quote_currency: &str,
) -> Vec<String> {
    match asset_class {
        MarketClass::Forex => {
            let mut keys = Vec::new();
            if let Some(base) = base_currency {
                let b = base.trim().to_uppercase();
                if !b.is_empty() {
                    keys.push(b);
                }
            }
            let q = quote_currency.trim().to_uppercase();
            if !q.is_empty() && !keys.iter().any(|k| k == &q) {
                keys.push(q);
            }
            keys
        }
        MarketClass::Crypto => vec!["CRYPTO".to_string()],
        other => vec![other.as_str().to_uppercase()],
    }
}

/// Evaluates one open position: forward exposure (FR-RISK-16, from current exit price to SL
/// plus exit cost; missing SL -> full notional * stress factor), stressed exposure
/// (FR-RISK-19, from current exit price to `SL -/+ G` plus exit cost plus swap stress), and
/// cluster notional. Pure and fail-closed.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_open_position(
    position: &OpenPositionRisk,
    account_currency: &str,
    decision_time: DateTime<Utc>,
    rules: &Tier1MasterRulesV2,
    cost_models: &CostModels,
    gap_profiles: &[GapProfileConfigV2],
    calendars: &[VenueCalendar],
    fx_rates: &[FxRateQuote],
    mode: GapProfileAccessMode,
) -> Result<PositionRiskBreakdown, String> {
    let reason_codes = Vec::new();
    let reasons = Vec::new();
    let current_exit = position.current_exit_price();
    // An SL of zero (MT5 "no SL") or one the current price has already reached/passed does not
    // protect the position any more: unconfirmed, never "zero exposure" (OD-23c).
    let confirmed_sl = position.stop_loss.filter(|sl| {
        *sl > Decimal::ZERO && position.direction.risk_per_unit(current_exit, *sl) > Decimal::ZERO
    });
    let sl_missing = confirmed_sl.is_none();

    let fx_q2a = resolve_fx_rate(
        &position.quote_currency,
        account_currency,
        decision_time,
        fx_rates,
    );
    let gap = select_effective_gap(
        &position.canonical_instrument,
        decision_time,
        position.max_holding_horizon_seconds,
        position.venue_id.as_deref(),
        calendars,
        gap_profiles,
        mode,
    )?;

    let mut out = PositionRiskBreakdown {
        canonical_instrument: position.canonical_instrument.clone(),
        direction: position.direction,
        lot_size: position.lot_size,
        current_exit_price: current_exit,
        stop_loss: position.stop_loss,
        sl_missing,
        notional_now: Decimal::ZERO,
        forward_exposure: Decimal::ZERO,
        stressed_exposure: Decimal::ZERO,
        swap_stress: Decimal::ZERO,
        gap_condition: gap.as_ref().map(|g| g.condition),
        effective_gap: gap.as_ref().map(|g| g.gap_price),
        gap_profile_version: gap.as_ref().map(|g| g.profile_version.clone()),
        gap_profile_sha256: gap.as_ref().map(|g| g.profile_sha256.clone()),
        gap_profile_data_cutoff: gap.as_ref().map(|g| g.profile_data_cutoff),
        gap_profile_recorded_at: gap.as_ref().map(|g| g.profile_recorded_at),
        gap_profile_retrospective: gap.as_ref().is_some_and(|g| g.retrospective),
        gap_profile_retrospective_label: gap.as_ref().and_then(|g| g.retrospective_label.clone()),
        fx_quote_to_account: fx_q2a.as_ref().map(|(r, _)| *r),
        fx_source: fx_q2a.as_ref().map(|(_, s)| s.clone()),
        reason_codes,
        reasons,
    };

    if position.lot_size <= Decimal::ZERO
        || position.contract_size <= Decimal::ZERO
        || position.current_bid <= Decimal::ZERO
        || position.current_ask < position.current_bid
        || !is_fresh(
            position.quote_as_of_utc,
            position.quote_max_age_seconds,
            decision_time,
        )
        || !currencies_known(
            position.asset_class,
            position.base_currency.as_deref(),
            &position.quote_currency,
        )
    {
        out.reason_codes
            .push(REASON_INVALID_OPEN_POSITION_INPUTS.to_string());
        out.reasons.push(format!(
            "open position {}: lot, contract size, and bid/ask must be positive and uncrossed, the quote fresh, and both forex currencies known",
            position.canonical_instrument
        ));
        return Ok(out);
    }

    let Some(cost_model) = cost_model_for(
        cost_models,
        &position.canonical_instrument,
        position.contract_size,
    ) else {
        out.reason_codes
            .push(REASON_COST_MODEL_UNAVAILABLE.to_string());
        out.reasons.push(format!(
            "no cost model with contract size {} for open position {}",
            position.contract_size, position.canonical_instrument
        ));
        return Ok(out);
    };
    let fx_cm2a = resolve_fx_rate(
        &cost_model.account_currency,
        account_currency,
        decision_time,
        fx_rates,
    );
    let (Some((fx_q, _)), Some((fx_cm, _))) = (fx_q2a, fx_cm2a) else {
        out.reason_codes
            .push(REASON_FX_CONVERSION_UNAVAILABLE.to_string());
        out.reasons.push(format!(
            "no valid/fresh FX conversion for open position {} ({} and cost model currency {} -> {}) at {decision_time}",
            position.canonical_instrument,
            position.quote_currency,
            cost_model.account_currency,
            account_currency
        ));
        return Ok(out);
    };

    out.notional_now = position.lot_size * position.contract_size * current_exit * fx_q;

    out.swap_stress = swap_stress_per_lot(
        cost_model,
        position.direction,
        position.max_holding_horizon_seconds,
        rules.swap_stress_band,
        fx_cm,
    ) * position.lot_size;

    let exit_cost = |exit_price: Decimal| {
        exit_cost_per_lot_with_quotes(
            cost_model,
            position.contract_size,
            position.direction,
            exit_price,
            Some(position.current_bid),
            Some(position.current_ask),
            fx_q,
            fx_cm,
        )
    };

    match confirmed_sl {
        Some(sl) => {
            let dist_now = position
                .direction
                .risk_per_unit(current_exit, sl)
                .max(Decimal::ZERO);
            let exit_cost_sl = exit_cost(sl).map_err(|e| {
                format!(
                    "cost model error for open position {}: {e}",
                    position.canonical_instrument
                )
            })?;
            out.forward_exposure = dist_now * position.contract_size * position.lot_size * fx_q
                + exit_cost_sl * position.lot_size;

            match &gap {
                Some(g) => {
                    let stressed_exit = match position.direction {
                        Direction::Long => (sl - g.gap_price).max(Decimal::ZERO),
                        Direction::Short => sl + g.gap_price,
                    };
                    let dist_stressed = position
                        .direction
                        .risk_per_unit(current_exit, stressed_exit)
                        .max(Decimal::ZERO);
                    let exit_cost_stressed = exit_cost(stressed_exit).map_err(|e| {
                        format!(
                            "cost model error for stressed exit of {}: {e}",
                            position.canonical_instrument
                        )
                    })?;
                    out.stressed_exposure =
                        dist_stressed * position.contract_size * position.lot_size * fx_q
                            + exit_cost_stressed * position.lot_size
                            + out.swap_stress;
                }
                None => {
                    out.reason_codes
                        .push(REASON_GAP_PROFILE_UNAVAILABLE_OPEN_POSITION.to_string());
                    out.reasons.push(format!(
                        "gap profile unavailable or expired for open position {} at {decision_time} (OD-22b: HALT new entries, positions are not closed)",
                        position.canonical_instrument
                    ));
                }
            }
        }
        None => {
            // OD-23c: missing SL -> forward exposure = full notional * stress factor and the
            // account refuses new entries (fail-closed).
            out.forward_exposure = out.notional_now * rules.missing_sl_exposure_stress_factor;
            out.stressed_exposure = out.forward_exposure + out.swap_stress;
            out.reason_codes
                .push(REASON_OPEN_POSITION_SL_MISSING.to_string());
            out.reasons.push(format!(
                "open position {} has no confirmed SL (missing, zero, or already passed by the current price): forward exposure = full notional {} * stress factor {} = {}; account refuses new entries (OD-23c)",
                position.canonical_instrument,
                out.notional_now,
                rules.missing_sl_exposure_stress_factor,
                out.forward_exposure
            ));
        }
    }

    Ok(out)
}

fn dedup_push(codes: &mut Vec<String>, reasons: &mut Vec<String>, code: &str, reason: String) {
    if !codes.iter().any(|c| c == code) {
        codes.push(code.to_string());
    }
    reasons.push(reason);
}

/// Per-lot proposal costs, risk, margin, and notional at the effective gap. Shared by
/// `evaluate_portfolio_risk` and the manual-order assessment so both use one formula.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProposalPerLot {
    pub entry_cost_per_lot: Decimal,
    pub exit_cost_sl_per_lot: Decimal,
    pub exit_cost_tp_per_lot: Decimal,
    pub roundtrip_cost_tp_per_lot: Decimal,
    pub sl_dist_price: Decimal,
    pub tp_dist_price: Decimal,
    pub sl_price_loss_per_lot: Decimal,
    pub planned_risk_per_lot: Decimal,
    pub stressed_risk_per_lot_no_swap: Decimal,
    pub swap_stress_proposal_per_lot: Decimal,
    pub stressed_risk_per_lot_total: Decimal,
    pub notional_per_lot: Decimal,
    pub margin_per_lot: Decimal,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_proposal_per_lot(
    cost_model: &CostModel,
    spec: &InstrumentRiskSpec,
    proposal: &Tier1Proposal,
    gap_price: Decimal,
    rules: &Tier1MasterRulesV2,
    max_holding_horizon_seconds: i64,
    fx_q2a: Decimal,
    fx_cm2a: Decimal,
) -> Result<ProposalPerLot, String> {
    let dir = proposal.direction;
    let entry_cost_per_lot =
        entry_cost_per_lot_account(cost_model, spec, proposal, fx_q2a, fx_cm2a)
            .map_err(|e| format!("entry cost model error: {e}"))?;
    let exit_cost_sl_per_lot = exit_cost_per_lot_account(
        cost_model,
        spec,
        proposal,
        proposal.stop_loss,
        fx_q2a,
        fx_cm2a,
    )
    .map_err(|e| format!("exit SL cost model error: {e}"))?;
    let (exit_cost_tp_per_lot, tp_dist_price) = match proposal.take_profit {
        Some(take_profit) => (
            exit_cost_per_lot_account(cost_model, spec, proposal, take_profit, fx_q2a, fx_cm2a)
                .map_err(|e| format!("exit TP cost model error: {e}"))?,
            dir.pnl_per_unit(proposal.entry_worst, take_profit),
        ),
        None => (Decimal::ZERO, Decimal::ZERO),
    };
    let sl_dist_price = dir.risk_per_unit(proposal.entry_worst, proposal.stop_loss);
    let stressed_exit_price = match dir {
        Direction::Long => (proposal.stop_loss - gap_price).max(Decimal::ZERO),
        Direction::Short => proposal.stop_loss + gap_price,
    };
    let exit_cost_stressed_per_lot = exit_cost_per_lot_account(
        cost_model,
        spec,
        proposal,
        stressed_exit_price,
        fx_q2a,
        fx_cm2a,
    )
    .map_err(|e| format!("stressed exit cost model error: {e}"))?;

    let sl_price_loss_per_lot = sl_dist_price * spec.contract_size * fx_q2a;
    let planned_risk_per_lot = sl_price_loss_per_lot + entry_cost_per_lot + exit_cost_sl_per_lot;
    let stressed_risk_per_lot_no_swap = (sl_dist_price + gap_price) * spec.contract_size * fx_q2a
        + entry_cost_per_lot
        + exit_cost_stressed_per_lot;
    let swap_stress_proposal_per_lot = swap_stress_per_lot(
        cost_model,
        dir,
        max_holding_horizon_seconds,
        rules.swap_stress_band,
        fx_cm2a,
    );
    let stressed_risk_per_lot_total = stressed_risk_per_lot_no_swap + swap_stress_proposal_per_lot;
    let notional_per_lot =
        proposal_notional_per_lot(proposal.entry_worst, spec.contract_size, fx_q2a);
    let margin_per_lot = margin_for_notional(notional_per_lot, spec.margin_requirement_rate);
    let roundtrip_cost_tp_per_lot = entry_cost_per_lot + exit_cost_tp_per_lot;

    Ok(ProposalPerLot {
        entry_cost_per_lot,
        exit_cost_sl_per_lot,
        exit_cost_tp_per_lot,
        roundtrip_cost_tp_per_lot,
        sl_dist_price,
        tp_dist_price,
        sl_price_loss_per_lot,
        planned_risk_per_lot,
        stressed_risk_per_lot_no_swap,
        swap_stress_proposal_per_lot,
        stressed_risk_per_lot_total,
        notional_per_lot,
        margin_per_lot,
    })
}

/// Notional of one lot in account currency (shared formula for proposals and margin sufficiency).
pub(crate) fn proposal_notional_per_lot(
    entry_worst: Decimal,
    contract_size: Decimal,
    fx_q2a: Decimal,
) -> Decimal {
    entry_worst * contract_size * fx_q2a
}

/// Margin required for a notional in account currency (shared formula).
pub(crate) fn margin_for_notional(
    notional_account: Decimal,
    margin_requirement_rate: Decimal,
) -> Decimal {
    notional_account * margin_requirement_rate
}

/// Exact totals and limits of a proposal at a concrete lot. Shared by
/// `evaluate_portfolio_risk` and `assess_manual_order`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProposalAtLot {
    pub entry_cost_total: Decimal,
    pub exit_cost_at_sl_total: Decimal,
    pub roundtrip_cost_at_tp_total: Decimal,
    pub planned_risk: Decimal,
    pub stressed_risk: Decimal,
    pub net_tp: Decimal,
    pub net_rr: Decimal,
    pub breakeven_winrate: Option<Decimal>,
    pub margin_required: Decimal,
    pub margin_utilization_after_pct: Decimal,
    pub exposure: ExposureBreakdown,
    pub cluster_exposures: BTreeMap<String, Decimal>,
    pub swap_stress_proposal: Decimal,
    pub aggregate_risk_used: Decimal,
    pub aggregate_stress_used: Decimal,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_proposal_at_lot(
    per_lot: &ProposalPerLot,
    lot_final: Decimal,
    direction: Direction,
    spec: &InstrumentRiskSpec,
    account: &AccountPortfolioSnapshot,
    b04a_account: &AccountRiskSnapshot,
    forward_open_total: Decimal,
    stressed_open_total: Decimal,
    cluster_open: &BTreeMap<String, Decimal>,
    proposal_cluster_keys: &[String],
    fx_q2a: Decimal,
) -> ProposalAtLot {
    let entry_cost_total = per_lot.entry_cost_per_lot * lot_final;
    let exit_cost_at_sl_total = per_lot.exit_cost_sl_per_lot * lot_final;
    let roundtrip_cost_at_tp_total = per_lot.roundtrip_cost_tp_per_lot * lot_final;
    let planned_risk = per_lot.planned_risk_per_lot * lot_final;
    let stressed_risk = per_lot.stressed_risk_per_lot_total * lot_final;
    let net_tp = per_lot.tp_dist_price * spec.contract_size * fx_q2a * lot_final
        - roundtrip_cost_at_tp_total;
    let (net_rr, breakeven_winrate) = compute_net_rr_and_breakeven(net_tp, planned_risk);
    let margin_required = per_lot.margin_per_lot * lot_final;
    let margin_utilization_after_pct = (account.margin_used + margin_required) / account.equity_now;
    let new_notional = per_lot.notional_per_lot * lot_final;
    let exposure = compute_exposure_breakdown(b04a_account, spec, direction, new_notional);
    let mut cluster_exposures = cluster_open.clone();
    for key in proposal_cluster_keys {
        *cluster_exposures
            .entry(key.clone())
            .or_insert(Decimal::ZERO) += new_notional;
    }
    let aggregate_risk_used = forward_open_total + planned_risk;
    let aggregate_stress_used = stressed_open_total + stressed_risk;
    ProposalAtLot {
        entry_cost_total,
        exit_cost_at_sl_total,
        roundtrip_cost_at_tp_total,
        planned_risk,
        stressed_risk,
        net_tp,
        net_rr,
        breakeven_winrate,
        margin_required,
        margin_utilization_after_pct,
        exposure,
        cluster_exposures,
        swap_stress_proposal: per_lot.swap_stress_proposal_per_lot * lot_final,
        aggregate_risk_used,
        aggregate_stress_used,
    }
}

/// Evaluates a proposal against B-04a Tier-1 plus B-04b portfolio constraints (FR-RISK-04,
/// FR-RISK-16, FR-RISK-19, cluster OD-23d) and returns one structured assessment.
///
/// `mode` must be `GapProfileAccessMode::Production` on the production path; a
/// `synthetic_test_only` profile returns `Err` in production mode (F-75).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_portfolio_risk(
    request: &PortfolioRiskRequest,
    rules: &Tier1MasterRulesV2,
    cost_models: &CostModels,
    gap_profiles: &[GapProfileConfigV2],
    calendars: &[VenueCalendar],
    fx_rates: &[FxRateQuote],
    mode: GapProfileAccessMode,
) -> Result<PortfolioRiskAssessment, String> {
    // F-75: validate every profile against the access mode before any evaluation.
    for p in gap_profiles {
        validate_gap_profile_mode(&p.status, mode).map_err(|e| e.to_string())?;
    }

    let decision_time = request.proposal.tier1.decision_time;
    let account = &request.account;
    let equity_now = account.equity_now;
    let planned_risk_budget = if equity_now > Decimal::ZERO {
        equity_now * rules.max_trade_risk_pct
    } else {
        Decimal::ZERO
    };
    let stressed_risk_budget = rules.stressed_budget_multiplier_m * planned_risk_budget;
    let portfolio_stress_budget = if equity_now > Decimal::ZERO {
        equity_now * rules.portfolio_stress_budget_pct
    } else {
        Decimal::ZERO
    };
    let cluster_limit_amount = if equity_now > Decimal::ZERO {
        equity_now * rules.max_cluster_exposure_pct
    } else {
        Decimal::ZERO
    };

    // 1. Open positions: forward exposure, stressed exposure, swap stress, clusters.
    let mut open_breakdowns = Vec::with_capacity(account.open_positions.len());
    let mut forward_open_total = Decimal::ZERO;
    let mut stressed_open_total = Decimal::ZERO;
    let mut swap_open_total = Decimal::ZERO;
    let mut open_fx_missing = false;
    let mut open_cost_model_missing = false;
    let mut open_profile_missing = false;
    let mut open_sl_missing = false;
    let mut open_inputs_invalid = false;
    let mut cluster_open: BTreeMap<String, Decimal> = BTreeMap::new();
    for pos in &account.open_positions {
        let bd = evaluate_open_position(
            pos,
            &account.account_currency,
            decision_time,
            rules,
            cost_models,
            gap_profiles,
            calendars,
            fx_rates,
            mode,
        )?;
        let has = |code: &str| bd.reason_codes.iter().any(|c| c == code);
        open_fx_missing |= has(REASON_FX_CONVERSION_UNAVAILABLE);
        open_cost_model_missing |= has(REASON_COST_MODEL_UNAVAILABLE);
        open_inputs_invalid |= has(REASON_INVALID_OPEN_POSITION_INPUTS);
        if bd.effective_gap.is_none() && !bd.sl_missing {
            open_profile_missing = true;
        } else if bd.sl_missing && bd.gap_profile_version.is_none() {
            // Missing SL already blocks the account; a missing profile is recorded too.
            open_profile_missing = true;
        }
        if bd.sl_missing {
            open_sl_missing = true;
        }
        forward_open_total += bd.forward_exposure;
        stressed_open_total += bd.stressed_exposure;
        swap_open_total += bd.swap_stress;
        if bd.notional_now > Decimal::ZERO {
            for key in cluster_keys_for(
                pos.asset_class,
                pos.base_currency.as_deref(),
                &pos.quote_currency,
            ) {
                *cluster_open.entry(key).or_insert(Decimal::ZERO) += bd.notional_now;
            }
        }
        open_breakdowns.push(bd);
    }

    // 2. Daily loss circuit breaker (00:00 UTC boundary).
    let daily_loss = evaluate_daily_loss(
        request.trading_day,
        account.equity_day_start,
        decision_time,
        equity_now,
        rules,
        request.daily_stop,
    );
    let proposal_cost_model = cost_model_for(
        cost_models,
        &request.proposal.tier1.canonical_instrument,
        request.proposal.spec.contract_size,
    );

    // 3. Effective gap for the proposal (OD-22c/22d/22e).
    let proposal_gap = select_effective_gap(
        &request.proposal.tier1.canonical_instrument,
        decision_time,
        request.proposal.max_holding_horizon_seconds,
        request.proposal.venue_id.as_deref(),
        calendars,
        gap_profiles,
        mode,
    )?;

    // 4. Gap profile references used (version + hash + status + K-41 provenance), deterministic order.
    type GapProfileRefKey = (String, String, String, DateTime<Utc>, DateTime<Utc>, bool);
    let mut refs: BTreeMap<GapProfileRefKey, GapProfileRef> = BTreeMap::new();
    for bd in &open_breakdowns {
        if let (Some(v), Some(h), Some(cutoff), Some(rec_at)) = (
            &bd.gap_profile_version,
            &bd.gap_profile_sha256,
            bd.gap_profile_data_cutoff,
            bd.gap_profile_recorded_at,
        ) {
            let status = gap_profiles
                .iter()
                .find(|p| {
                    p.version == *v
                        && p.sha256 == *h
                        && p.data_cutoff == cutoff
                        && p.recorded_at == rec_at
                })
                .map(|p| p.status.clone())
                .unwrap_or_default();
            refs.insert(
                (
                    v.clone(),
                    h.clone(),
                    status.clone(),
                    cutoff,
                    rec_at,
                    bd.gap_profile_retrospective,
                ),
                GapProfileRef {
                    version: v.clone(),
                    sha256: h.clone(),
                    status,
                    data_cutoff: cutoff,
                    recorded_at: rec_at,
                    retrospective: bd.gap_profile_retrospective,
                    retrospective_label: bd.gap_profile_retrospective_label.clone(),
                },
            );
        }
    }
    if let Some(g) = &proposal_gap {
        refs.insert(
            (
                g.profile_version.clone(),
                g.profile_sha256.clone(),
                g.profile_status.clone(),
                g.profile_data_cutoff,
                g.profile_recorded_at,
                g.retrospective,
            ),
            GapProfileRef {
                version: g.profile_version.clone(),
                sha256: g.profile_sha256.clone(),
                status: g.profile_status.clone(),
                data_cutoff: g.profile_data_cutoff,
                recorded_at: g.profile_recorded_at,
                retrospective: g.retrospective,
                retrospective_label: g.retrospective_label.clone(),
            },
        );
    }
    let gap_profile_refs: Vec<GapProfileRef> = refs.into_values().collect();
    let retrospective_gap_profile_used = gap_profile_refs.iter().any(|r| r.retrospective);
    let retrospective_gap_profile_label =
        retrospective_gap_profile_used.then(|| RETROSPECTIVE_GAP_PROFILE_LABEL.to_string());

    let b04a_account = AccountRiskSnapshot {
        account_id: account.account_id.clone(),
        account_currency: account.account_currency.clone(),
        equity: equity_now,
        margin_used: account.margin_used,
        open_positions: account
            .open_positions
            .iter()
            .zip(open_breakdowns.iter())
            .map(|(pos, bd)| OpenPositionExposure {
                canonical_instrument: pos.canonical_instrument.clone(),
                asset_class: pos.asset_class,
                base_currency: pos.base_currency.clone(),
                quote_currency: pos.quote_currency.clone(),
                direction: pos.direction,
                notional_account: bd.notional_now,
            })
            .collect(),
    };

    let base_exposure = compute_exposure_breakdown(
        &b04a_account,
        &request.proposal.spec,
        request.proposal.tier1.direction,
        Decimal::ZERO,
    );
    let margin_utilization_initial = if equity_now > Decimal::ZERO {
        account.margin_used / equity_now
    } else {
        Decimal::ZERO
    };

    let mut out = PortfolioRiskAssessment {
        decision: RiskDecision::Reject,
        account_id: account.account_id.clone(),
        account_currency: account.account_currency.clone(),
        rules_version: rules.version.clone(),
        rules_sha256: rules.sha256.clone(),
        rules_status: rules.status.clone(),
        cost_model_version: proposal_cost_model.map_or_else(String::new, |m| m.version.clone()),
        cost_model_sha256: proposal_cost_model.map_or_else(String::new, |m| m.sha256.clone()),
        gap_profile_refs,
        retrospective_gap_profile_used,
        retrospective_gap_profile_label,
        daily_loss: daily_loss.clone(),
        open_positions: open_breakdowns.clone(),
        forward_exposure_open_total: forward_open_total,
        stressed_exposure_open_total: stressed_open_total,
        swap_stress_open_total: swap_open_total,
        proposal_gap_condition: proposal_gap.as_ref().map(|g| g.condition),
        proposal_gap_price: proposal_gap.as_ref().map(|g| g.gap_price),
        swap_stress_proposal: Decimal::ZERO,
        planned_risk_budget,
        stressed_risk_budget,
        portfolio_stress_budget,
        remaining_hard_capacity: daily_loss.remaining_hard_capacity,
        lot_by_tier1: Decimal::ZERO,
        lot_by_stressed_per_trade: Decimal::ZERO,
        lot_by_aggregate_risk: Decimal::ZERO,
        lot_by_stressed_aggregate: Decimal::ZERO,
        lot_by_cluster: Decimal::ZERO,
        lot_size: Decimal::ZERO,
        planned_risk: Decimal::ZERO,
        stressed_risk: Decimal::ZERO,
        entry_cost_total: Decimal::ZERO,
        exit_cost_at_sl_total: Decimal::ZERO,
        roundtrip_cost_at_tp_total: Decimal::ZERO,
        net_tp: Decimal::ZERO,
        net_rr: Decimal::ZERO,
        breakeven_winrate: None,
        margin_required: Decimal::ZERO,
        margin_utilization_after_pct: margin_utilization_initial,
        exposure: base_exposure,
        cluster_limit_amount,
        cluster_exposures: cluster_open,
        aggregate_risk_used: forward_open_total,
        aggregate_stress_used: stressed_open_total,
        tier1_baseline: None,
        reason_codes: Vec::new(),
        reasons: Vec::new(),
    };

    let snapshot_fresh = is_fresh(account.as_of_utc, account.max_age_seconds, decision_time);
    if !snapshot_fresh {
        // Old equity must not change the state the caller persists for today.
        out.daily_loss.stop_state = request.daily_stop;
    }
    // 5. Account-wide fail-closed precedence: stale snapshot, daily circuit breaker (including
    //    a stale day anchor), then unvalidated open positions (inputs / cost model / FX /
    //    gap profile / missing SL).
    if !snapshot_fresh {
        out.decision = RiskDecision::Halt;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_ACCOUNT_SNAPSHOT_STALE,
            format!(
                "account snapshot of {} is older than {} s or in the future at {decision_time} (fail-closed HALT)",
                account.as_of_utc, account.max_age_seconds
            ),
        );
        return Ok(out);
    }
    if daily_loss.status != DailyLossStatus::Normal {
        out.decision = RiskDecision::Halt;
        out.reason_codes = daily_loss.reason_codes.clone();
        out.reasons = daily_loss.reasons.clone();
        return Ok(out);
    }
    if open_inputs_invalid {
        out.decision = RiskDecision::Halt;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_INVALID_OPEN_POSITION_INPUTS,
            "an open position has invalid or stale inputs; its exposure is unknown (fail-closed HALT)".to_string(),
        );
        return Ok(out);
    }
    if open_cost_model_missing {
        out.decision = RiskDecision::Halt;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_COST_MODEL_UNAVAILABLE,
            "an open position has no matching cost model; its swap and exit cost are unknown (fail-closed HALT)".to_string(),
        );
        return Ok(out);
    }
    if open_fx_missing {
        out.decision = RiskDecision::Halt;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_FX_CONVERSION_UNAVAILABLE,
            "an open position cannot be converted to account currency; account state cannot be validated (fail-closed HALT)".to_string(),
        );
        return Ok(out);
    }
    if open_profile_missing {
        out.decision = RiskDecision::Halt;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_GAP_PROFILE_UNAVAILABLE_OPEN_POSITION,
            "gap profile unavailable or expired for an open position: new entries blocked on this account, open positions are not closed (OD-22b HALT)".to_string(),
        );
        return Ok(out);
    }
    if open_sl_missing {
        out.decision = RiskDecision::Halt;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_OPEN_POSITION_SL_MISSING,
            "an open position has no confirmed SL: account refuses new entries (OD-23c fail-closed)".to_string(),
        );
        return Ok(out);
    }
    if !daily_loss.reason_codes.is_empty() {
        // Normal status with owner-reopened soft stop keeps its audit trail.
        for (code, reason) in daily_loss
            .reason_codes
            .iter()
            .zip(daily_loss.reasons.iter())
        {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                code,
                reason.clone(),
            );
        }
    }
    let Some(cost_model) = proposal_cost_model else {
        out.decision = RiskDecision::Reject;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_COST_MODEL_UNAVAILABLE,
            format!(
                "no cost model with contract size {} for proposal {}",
                request.proposal.spec.contract_size, request.proposal.tier1.canonical_instrument
            ),
        );
        return Ok(out);
    };
    let Some(proposal_gap) = proposal_gap else {
        out.decision = RiskDecision::Reject;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_GAP_PROFILE_UNAVAILABLE,
            format!(
                "gap profile unavailable or expired for proposal {} at {decision_time} (OD-22b REJECT)",
                request.proposal.tier1.canonical_instrument
            ),
        );
        return Ok(out);
    };

    // 6. B-04a baseline with the effective conditional G (single-proposal regression anchor).
    let gap_v1 = GapProfileConfig {
        version: proposal_gap.profile_version.clone(),
        sha256: proposal_gap.profile_sha256.clone(),
        status: proposal_gap.profile_status.clone(),
        valid_from: decision_time,
        valid_to: decision_time + Duration::seconds(1),
        recorded_at: decision_time,
        instruments: vec![GapProfileEntry {
            canonical_instrument: request.proposal.tier1.canonical_instrument.clone(),
            gap_price: proposal_gap.gap_price,
            methodology: format!("effective_{}", proposal_gap.condition.as_str()),
        }],
    };
    let rules_v1 = rules.to_v1();
    let baseline = evaluate_tier1_risk_with_mode(
        &request.proposal.tier1,
        &request.proposal.spec,
        &b04a_account,
        &rules_v1,
        cost_model,
        Some(&gap_v1),
        fx_rates,
        mode,
    );
    if baseline.decision == RiskDecision::Reject {
        out.decision = RiskDecision::Reject;
        out.reason_codes = baseline.reason_codes.clone();
        out.reasons = baseline.reasons.clone();
        out.tier1_baseline = Some(baseline);
        return Ok(out);
    }

    // 7. Per-lot proposal costs with the effective G and swap stress (FR-RISK-19, OD-22a).
    let spec = &request.proposal.spec;
    let proposal = &request.proposal.tier1;
    let dir = proposal.direction;
    let Some((fx_q2a, _)) = resolve_fx_rate(
        &spec.quote_currency,
        &account.account_currency,
        decision_time,
        fx_rates,
    ) else {
        out.decision = RiskDecision::Reject;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_FX_CONVERSION_UNAVAILABLE,
            format!(
                "no valid/fresh FX conversion from {} to {} at {decision_time}",
                spec.quote_currency, account.account_currency
            ),
        );
        out.tier1_baseline = Some(baseline);
        return Ok(out);
    };
    let Some((fx_cm2a, _)) = resolve_fx_rate(
        &cost_model.account_currency,
        &account.account_currency,
        decision_time,
        fx_rates,
    ) else {
        out.decision = RiskDecision::Reject;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            REASON_FX_CONVERSION_UNAVAILABLE,
            format!(
                "no valid/fresh FX conversion from cost model currency {} to {} at {decision_time}",
                cost_model.account_currency, account.account_currency
            ),
        );
        out.tier1_baseline = Some(baseline);
        return Ok(out);
    };
    if proposal.take_profit.is_none() {
        out.decision = RiskDecision::Reject;
        out.reason_codes = baseline.reason_codes.clone();
        out.reasons = baseline.reasons.clone();
        out.tier1_baseline = Some(baseline);
        return Ok(out);
    }

    let per_lot = compute_proposal_per_lot(
        cost_model,
        spec,
        proposal,
        proposal_gap.gap_price,
        rules,
        request.proposal.max_holding_horizon_seconds,
        fx_q2a,
        fx_cm2a,
    )?;

    if per_lot.planned_risk_per_lot <= Decimal::ZERO
        || per_lot.stressed_risk_per_lot_total <= Decimal::ZERO
        || per_lot.notional_per_lot <= Decimal::ZERO
        || per_lot.margin_per_lot <= Decimal::ZERO
    {
        out.decision = RiskDecision::Reject;
        dedup_push(
            &mut out.reason_codes,
            &mut out.reasons,
            "invalid_sizing_inputs",
            "computed per-lot planned/stressed risk, notional, or margin is non-positive"
                .to_string(),
        );
        out.tier1_baseline = Some(baseline);
        return Ok(out);
    }

    // 8. Lot caps: B-04a lot, per-trade stressed with swap, aggregate risk (FR-RISK-16),
    //    aggregate stressed budget (FR-RISK-19), cluster limit (OD-23d).
    let lot_by_tier1 = baseline.lot_size;
    let lot_by_stressed_per_trade = floor_lot_to_step(
        stressed_risk_budget / per_lot.stressed_risk_per_lot_total,
        spec.lot_step,
    )
    .unwrap_or(Decimal::ZERO);

    let remaining_capacity =
        (daily_loss.hard_limit_amount - daily_loss.current_loss - forward_open_total)
            .max(Decimal::ZERO);
    let lot_by_aggregate_risk = floor_lot_to_step(
        if remaining_capacity > Decimal::ZERO {
            remaining_capacity / per_lot.planned_risk_per_lot
        } else {
            Decimal::ZERO
        },
        spec.lot_step,
    )
    .unwrap_or(Decimal::ZERO);

    let remaining_stress = (portfolio_stress_budget - stressed_open_total).max(Decimal::ZERO);
    let lot_by_stressed_aggregate = floor_lot_to_step(
        if remaining_stress > Decimal::ZERO {
            remaining_stress / per_lot.stressed_risk_per_lot_total
        } else {
            Decimal::ZERO
        },
        spec.lot_step,
    )
    .unwrap_or(Decimal::ZERO);

    let proposal_cluster_keys = cluster_keys_for(
        spec.asset_class,
        spec.base_currency.as_deref(),
        &spec.quote_currency,
    );
    let mut lot_by_cluster = lot_by_tier1;
    if proposal_cluster_keys.is_empty() {
        lot_by_cluster = Decimal::ZERO;
    }
    for key in &proposal_cluster_keys {
        let existing = out
            .cluster_exposures
            .get(key)
            .copied()
            .unwrap_or(Decimal::ZERO);
        let remaining = (cluster_limit_amount - existing).max(Decimal::ZERO);
        let lot_c = floor_lot_to_step(
            if remaining > Decimal::ZERO {
                remaining / per_lot.notional_per_lot
            } else {
                Decimal::ZERO
            },
            spec.lot_step,
        )
        .unwrap_or(Decimal::ZERO);
        if lot_c < lot_by_cluster {
            lot_by_cluster = lot_c;
        }
    }

    let lot_final = lot_by_tier1
        .min(lot_by_stressed_per_trade)
        .min(lot_by_aggregate_risk)
        .min(lot_by_stressed_aggregate)
        .min(lot_by_cluster);

    out.lot_by_tier1 = lot_by_tier1;
    out.lot_by_stressed_per_trade = lot_by_stressed_per_trade;
    out.lot_by_aggregate_risk = lot_by_aggregate_risk;
    out.lot_by_stressed_aggregate = lot_by_stressed_aggregate;
    out.lot_by_cluster = lot_by_cluster;
    out.tier1_baseline = Some(baseline.clone());

    if lot_final < spec.lot_min || lot_final <= Decimal::ZERO {
        out.decision = RiskDecision::Reject;
        if lot_by_stressed_per_trade < spec.lot_min {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_BELOW_LOT_MIN_STRESSED_RISK,
                format!(
                    "lot from per-trade stressed budget including swap ({lot_by_stressed_per_trade}) < lot_min ({})",
                    spec.lot_min
                ),
            );
        }
        if lot_by_aggregate_risk < spec.lot_min {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_AGGREGATE_RISK_CAPACITY_EXHAUSTED,
                format!(
                    "aggregate risk capacity exhausted: remaining hard capacity {} - forward exposure open {} = {} < planned risk of lot_min; lot from aggregate risk ({lot_by_aggregate_risk}) < lot_min ({})",
                    daily_loss.hard_limit_amount,
                    forward_open_total,
                    remaining_capacity,
                    spec.lot_min
                ),
            );
        }
        if lot_by_stressed_aggregate < spec.lot_min {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_STRESSED_AGGREGATE_BUDGET_EXHAUSTED,
                format!(
                    "portfolio stress budget {} - open stressed exposure {} = {}; lot from aggregate stress ({lot_by_stressed_aggregate}) < lot_min ({})",
                    portfolio_stress_budget,
                    stressed_open_total,
                    remaining_stress,
                    spec.lot_min
                ),
            );
        }
        if lot_by_cluster < spec.lot_min {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_CLUSTER_LIMIT_EXCEEDED,
                format!(
                    "cluster exposure limit {} leaves room for lot {lot_by_cluster} < lot_min ({}) on clusters {:?}",
                    cluster_limit_amount, spec.lot_min, proposal_cluster_keys
                ),
            );
        }
        if out.reason_codes.is_empty() {
            out.reason_codes = baseline.reason_codes.clone();
            out.reasons = baseline.reasons.clone();
        }
        return Ok(out);
    }

    // 9. Recompute exact totals at the final lot and re-verify every limit.
    let at_lot = compute_proposal_at_lot(
        &per_lot,
        lot_final,
        dir,
        spec,
        account,
        &b04a_account,
        forward_open_total,
        stressed_open_total,
        &out.cluster_exposures,
        &proposal_cluster_keys,
        fx_q2a,
    );

    let mut violations: Vec<(String, String)> = verify_all_limits_at_lot(
        lot_final,
        spec,
        &b04a_account,
        &rules_v1,
        at_lot.planned_risk,
        planned_risk_budget,
        at_lot.stressed_risk,
        stressed_risk_budget,
        at_lot.margin_required,
        &at_lot.exposure,
        at_lot.net_tp,
        at_lot.net_rr,
    );
    if at_lot.aggregate_risk_used > daily_loss.hard_limit_amount - daily_loss.current_loss {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            format!(
                "aggregate risk {} (forward open {} + planned risk {}) exceeds hard limit {} - current loss {}",
                at_lot.aggregate_risk_used,
                forward_open_total,
                at_lot.planned_risk,
                daily_loss.hard_limit_amount,
                daily_loss.current_loss
            ),
        ));
    }
    if at_lot.aggregate_stress_used > portfolio_stress_budget {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            format!(
                "aggregate stressed exposure {} (open {} + proposal {}) exceeds portfolio stress budget {}",
                at_lot.aggregate_stress_used, stressed_open_total, at_lot.stressed_risk, portfolio_stress_budget
            ),
        ));
    }
    for key in &proposal_cluster_keys {
        let value = at_lot
            .cluster_exposures
            .get(key)
            .copied()
            .unwrap_or(Decimal::ZERO);
        if value > cluster_limit_amount {
            violations.push((
                REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
                format!(
                    "cluster {key} exposure {value} exceeds cluster limit {cluster_limit_amount}"
                ),
            ));
        }
    }

    out.lot_size = lot_final;
    out.planned_risk = at_lot.planned_risk;
    out.stressed_risk = at_lot.stressed_risk;
    out.entry_cost_total = at_lot.entry_cost_total;
    out.exit_cost_at_sl_total = at_lot.exit_cost_at_sl_total;
    out.roundtrip_cost_at_tp_total = at_lot.roundtrip_cost_at_tp_total;
    out.net_tp = at_lot.net_tp;
    out.net_rr = at_lot.net_rr;
    out.breakeven_winrate = at_lot.breakeven_winrate;
    out.margin_required = at_lot.margin_required;
    out.margin_utilization_after_pct = at_lot.margin_utilization_after_pct;
    out.exposure = at_lot.exposure;
    out.cluster_exposures = at_lot.cluster_exposures;
    out.swap_stress_proposal = at_lot.swap_stress_proposal;
    out.aggregate_risk_used = at_lot.aggregate_risk_used;
    out.aggregate_stress_used = at_lot.aggregate_stress_used;

    if !violations.is_empty() {
        out.decision = RiskDecision::Reject;
        out.reason_codes.clear();
        out.reasons.clear();
        for (code, msg) in violations {
            if !out.reason_codes.contains(&code) {
                out.reason_codes.push(code);
            }
            out.reasons.push(msg);
        }
        return Ok(out);
    }

    // 10. Final decision: REDUCE when a portfolio cap shrank the B-04a lot; preserve B-04a
    //     reduction reasons when the B-04a lot itself was already reduced.
    let was_reduced = lot_final < lot_by_tier1;
    if was_reduced {
        out.decision = RiskDecision::Reduce;
        if baseline.decision == RiskDecision::Reduce {
            for (c, r) in baseline.reason_codes.iter().zip(baseline.reasons.iter()) {
                if c.starts_with("reduced_by_") {
                    dedup_push(&mut out.reason_codes, &mut out.reasons, c, r.clone());
                }
            }
        }
        if lot_by_stressed_per_trade == lot_final {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_REDUCED_BY_STRESSED_RISK,
                format!(
                    "reduced from {lot_by_tier1} to {lot_final} lots by per-trade stressed budget including swap"
                ),
            );
        }
        if lot_by_aggregate_risk == lot_final {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_REDUCED_BY_AGGREGATE_RISK,
                format!(
                    "reduced from {lot_by_tier1} to {lot_final} lots by combined risk capacity (FR-RISK-16)"
                ),
            );
        }
        if lot_by_stressed_aggregate == lot_final {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_REDUCED_BY_STRESSED_AGGREGATE,
                format!(
                    "reduced from {lot_by_tier1} to {lot_final} lots by portfolio stress budget (FR-RISK-19)"
                ),
            );
        }
        if lot_by_cluster == lot_final {
            dedup_push(
                &mut out.reason_codes,
                &mut out.reasons,
                REASON_REDUCED_BY_CLUSTER_LIMIT,
                format!(
                    "reduced from {lot_by_tier1} to {lot_final} lots by cluster exposure limit (OD-23d)"
                ),
            );
        }
    } else if baseline.decision == RiskDecision::Reduce {
        out.decision = RiskDecision::Reduce;
        out.reason_codes = baseline.reason_codes.clone();
        out.reasons = baseline.reasons.clone();
    } else {
        out.decision = RiskDecision::Allow;
        out.reason_codes
            .push(REASON_ALLOW_PASSED_ALL_PORTFOLIO_LIMITS.to_string());
        out.reasons.push(format!(
            "passed all Tier-1 and portfolio limits: lot={lot_final}, net_rr={:.4}, aggregate_risk={}, aggregate_stress={}",
            at_lot.net_rr.round_dp(4),
            at_lot.aggregate_risk_used,
            at_lot.aggregate_stress_used
        ));
    }

    Ok(out)
}

#[cfg(test)]
mod tests;
