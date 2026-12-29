//! Universal Risk Tier-1 Engine (B-04a: FR-RISK-02, 03, 05, 06, 09, 15, 17, 19 per-proposal).
//!
//! Pure, deterministic, currency-agnostic screening function:
//! - Zero I/O and zero system clock reads (`decision_time` is passed explicitly).
//! - All arithmetic uses `rust_decimal::Decimal` (ADR-031); zero `f64` in money/sizing paths.
//! - All master rules thresholds and gap profiles come from versioned hashed TOML configs (ADR-032).
//! - Fail-closed on missing/expired gap profile (`gap_profile_unavailable`), missing/stale FX
//!   conversion (`fx_conversion_unavailable`), undecided signal-reversal exit
//!   (`od21_substitute_check_undecided`), invalid geometry, or `< lot_min`.
//! - Never auto-increases risk budget and never tightens SL to make a trade fit (FR-RISK-06).
//! - `REDUCE` is emitted ONLY when a smaller valid lot (`>= lot_min`, floored to `lot_step`)
//!   satisfies ALL limits simultaneously.

use std::collections::BTreeMap;

use aiges_domain::{
    config::{validate_gap_profile_mode, GapProfileAccessMode},
    round_down_to_increment, ComponentRate, CostModel, Decimal, Direction, EventDecision, ExitKind,
    FxRateQuote, GapProfileConfig, MarketClass, RecordedQuote, RiskDecision, SpreadCostModel,
    SwapCostInput, Tier1MasterRules, REASON_NON_SYNTHETIC_INPUT,
};
use chrono::{DateTime, Duration, Utc};
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};

pub const REASON_OD21_SUBSTITUTE_UNDECIDED: &str = "od21_substitute_check_undecided";
pub const REASON_SYNTHETIC_GAP_PROFILE_REJECTED: &str = "synthetic_gap_profile_rejected_f75";
pub const REASON_EVENT_LOCKOUT: &str = "event_gate_lockout";
pub const REASON_ACCOUNT_QUOTE_UNAVAILABLE: &str = "account_quote_unavailable";
pub const REASON_SWAP_UNIT_UNVERIFIED: &str = "swap_unit_unverified";
pub const REASON_COST_EXCEEDS_ATR_LIMIT: &str = "cost_exceeds_0_2_atr";
pub const EWMAC_MAX_COST_ATR_RATIO: Decimal = dec!(0.2);
pub const EWMAC_EXPECTED_SWAP_NIGHTS: Decimal = dec!(70);
pub const REASON_GAP_PROFILE_UNAVAILABLE: &str = "gap_profile_unavailable";
pub const REASON_FX_CONVERSION_UNAVAILABLE: &str = "fx_conversion_unavailable";
pub const REASON_INVALID_GEOMETRY: &str = "invalid_price_geometry";
pub const REASON_MISSING_TAKE_PROFIT: &str = "missing_take_profit";
pub const REASON_COST_MODEL_ERROR: &str = "cost_model_error";
pub const REASON_INVALID_INPUTS: &str = "invalid_sizing_inputs";
pub const REASON_BELOW_LOT_MIN_PLANNED_RISK: &str = "below_lot_min_planned_risk";
pub const REASON_BELOW_LOT_MIN_STRESSED_RISK: &str = "below_lot_min_stressed_risk";
pub const REASON_BELOW_LOT_MIN_MARGIN_CAP: &str = "below_lot_min_margin_cap";
pub const REASON_BELOW_LOT_MIN_EFFECTIVE_LEVERAGE: &str = "below_lot_min_effective_leverage";
pub const REASON_BELOW_LOT_MIN_EXPOSURE_CAP: &str = "below_lot_min_exposure_cap";
pub const REASON_NET_RR_BELOW_MINIMUM: &str = "net_rr_below_minimum";
pub const REASON_LIMIT_BREACHED_AT_FINAL_LOT: &str = "limit_breached_at_final_lot";
pub const REASON_REDUCED_BY_STRESSED_RISK: &str = "reduced_by_stressed_risk";
pub const REASON_REDUCED_BY_MARGIN_CAP: &str = "reduced_by_margin_cap";
pub const REASON_REDUCED_BY_EFFECTIVE_LEVERAGE: &str = "reduced_by_effective_leverage";
pub const REASON_REDUCED_BY_EXPOSURE_CAP: &str = "reduced_by_exposure_cap";
pub const REASON_ALLOW_PASSED_ALL_TIER1: &str = "passed_all_tier1_limits";

/// Trade proposal input for Risk Tier-1 screening (currency-agnostic).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier1Proposal {
    pub canonical_instrument: String,
    pub direction: Direction,
    /// Worst entry price in quote currency.
    pub entry_worst: Decimal,
    /// Structural stop-loss price in quote currency (never tightened by Risk Engine).
    pub stop_loss: Decimal,
    /// Optional structural take-profit price in quote currency.
    pub take_profit: Option<Decimal>,
    /// Strategy exit contract (`FixedTarget` or `SignalReversal`).
    pub exit_kind: ExitKind,
    /// Current bid quote (required when `cost_model.spread == SpreadCostModel::BidAsk`).
    pub bid: Option<Decimal>,
    /// Current ask quote (required when `cost_model.spread == SpreadCostModel::BidAsk`).
    pub ask: Option<Decimal>,
    /// Point-in-time decision timestamp (UTC).
    pub decision_time: DateTime<Utc>,
}

/// Market Profile contract/listing parameters needed for Risk Tier-1 sizing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstrumentRiskSpec {
    pub canonical_instrument: String,
    pub asset_class: MarketClass,
    /// Base currency for multi-currency instruments (e.g. `Some("EUR")` for EURUSD).
    pub base_currency: Option<String>,
    /// Quote/settlement currency of prices (e.g. `"USD"` for EURUSD, `"IDR"` for IDX).
    pub quote_currency: String,
    /// Contract units per 1.0 lot (e.g. `100_000` for standard FX lot, `100` for IDX).
    pub contract_size: Decimal,
    /// Minimum price increment.
    pub tick_size: Decimal,
    /// Minimum valid order volume in lots (e.g. `0.01` for FX, `1` for IDX).
    pub lot_min: Decimal,
    /// Lot step increment for deterministic floor rounding (e.g. `0.01` for FX, `1` for IDX).
    pub lot_step: Decimal,
    /// Margin requirement fraction of notional (e.g. `0.01` for 100:1 leverage, `1.0` for cash equity).
    pub margin_requirement_rate: Decimal,
}

/// Existing open position exposure in account currency (for FR-RISK-17 exposure & leverage checks).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenPositionExposure {
    pub canonical_instrument: String,
    pub asset_class: MarketClass,
    pub base_currency: Option<String>,
    pub quote_currency: String,
    pub direction: Direction,
    /// Gross notional value of the open position in account currency (`>= 0`).
    pub notional_account: Decimal,
}

/// Account state snapshot at `decision_time` (generic over any `account_currency`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountRiskSnapshot {
    pub account_id: String,
    pub account_currency: String,
    pub equity: Decimal,
    pub margin_used: Decimal,
    pub open_positions: Vec<OpenPositionExposure>,
}

/// Five separate exposure dimensions plus AIGES effective leverage (FR-RISK-17).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ExposureBreakdown {
    pub gross_exposure: Decimal,
    pub net_exposure: Decimal,
    pub instrument_exposure: Decimal,
    /// Gross exposure per currency in account currency (deterministic BTreeMap ordering).
    pub currency_exposures: BTreeMap<String, Decimal>,
    /// Maximum currency exposure among the currencies touched by this proposal.
    pub max_proposal_currency_exposure: Decimal,
    pub asset_class_exposure: Decimal,
    /// AIGES effective leverage = `gross_exposure / equity` (distinct from broker leverage).
    pub effective_leverage: Decimal,
}

/// Complete, auditable Risk Tier-1 assessment (B-04a).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier1RiskAssessment {
    pub decision: RiskDecision,
    pub account_id: String,
    pub account_currency: String,
    pub rules_version: String,
    pub rules_sha256: String,
    pub rules_status: String,
    pub cost_model_version: String,
    pub cost_model_sha256: String,
    pub gap_profile_version: Option<String>,
    pub gap_profile_sha256: Option<String>,
    pub gap_profile_status: Option<String>,
    pub fx_quote_to_account: Option<Decimal>,
    pub fx_source: Option<String>,
    pub lot_size: Decimal,
    pub lot_by_planned_risk: Decimal,
    pub lot_by_stressed_risk: Decimal,
    pub lot_by_margin_cap: Decimal,
    pub lot_by_effective_leverage: Decimal,
    pub lot_by_exposure_cap: Decimal,
    pub planned_risk_budget: Decimal,
    pub stressed_risk_budget: Decimal,
    pub planned_risk: Decimal,
    pub stressed_risk: Decimal,
    pub entry_cost_total: Decimal,
    pub exit_cost_at_sl_total: Decimal,
    pub roundtrip_cost_at_tp_total: Decimal,
    pub net_tp: Decimal,
    pub net_rr: Decimal,
    /// Minimum breakeven winrate `1 / (1 + net_rr)` (FR-RISK-15).
    pub breakeven_winrate: Option<Decimal>,
    pub margin_required: Decimal,
    pub margin_utilization_after_pct: Decimal,
    pub exposure: ExposureBreakdown,
    pub reason_codes: Vec<String>,
    pub reasons: Vec<String>,
}

/// Shared deterministic lot rounding helper (always floors down to `lot_step`, ADR-031).
pub fn floor_lot_to_step(raw_lots: Decimal, lot_step: Decimal) -> Option<Decimal> {
    if raw_lots <= Decimal::ZERO {
        return Some(Decimal::ZERO);
    }
    round_down_to_increment(raw_lots, lot_step).ok()
}

/// Shared pure net RR and breakeven winrate calculation (FR-RISK-15).
pub fn compute_net_rr_and_breakeven(
    net_tp: Decimal,
    planned_risk: Decimal,
) -> (Decimal, Option<Decimal>) {
    if planned_risk <= Decimal::ZERO {
        return (Decimal::ZERO, None);
    }
    let net_rr = net_tp / planned_risk;
    let breakeven = if net_rr > dec!(-1) {
        Some(Decimal::ONE / (Decimal::ONE + net_rr))
    } else {
        None
    };
    (net_rr, breakeven)
}

/// Resolves point-in-time FX conversion factor to convert 1 unit of `from_ccy` into `to_ccy`.
/// Fail-closed: returns `None` if missing, stale (`decision_time - as_of > max_age_seconds`),
/// future-dated (`as_of > decision_time`), non-positive, or missing source.
pub fn resolve_fx_rate(
    from_ccy: &str,
    to_ccy: &str,
    decision_time: DateTime<Utc>,
    fx_rates: &[FxRateQuote],
) -> Option<(Decimal, String)> {
    if from_ccy.eq_ignore_ascii_case(to_ccy) {
        return Some((Decimal::ONE, "same_currency_identity".to_string()));
    }
    // Pick the most recent valid quote (not merely the first in slice order), so a
    // still-fresh older quote never wins over a newer one (auditor, PR #58).
    let mut best: Option<(DateTime<Utc>, Decimal, String)> = None;
    for quote in fx_rates {
        if quote.rate <= Decimal::ZERO || quote.source.trim().is_empty() {
            continue;
        }
        if quote.as_of_utc > decision_time {
            continue;
        }
        let age_sec = (decision_time - quote.as_of_utc).num_seconds();
        if age_sec < 0 || age_sec > quote.max_age_seconds {
            continue;
        }
        let candidate = if quote.base_currency.eq_ignore_ascii_case(from_ccy)
            && quote.quote_currency.eq_ignore_ascii_case(to_ccy)
        {
            Some((quote.rate, quote.source.clone()))
        } else if quote.base_currency.eq_ignore_ascii_case(to_ccy)
            && quote.quote_currency.eq_ignore_ascii_case(from_ccy)
        {
            Some((
                Decimal::ONE / quote.rate,
                format!("inverse:{}", quote.source),
            ))
        } else {
            None
        };
        if let Some((rate, source)) = candidate {
            // Same timestamp: the larger rate (more risk in account currency) wins, so the
            // result never depends on slice order.
            if best
                .as_ref()
                .is_none_or(|(t, r, _)| (quote.as_of_utc, rate) > (*t, *r))
            {
                best = Some((quote.as_of_utc, rate, source));
            }
        }
    }
    best.map(|(_, rate, source)| (rate, source))
}

fn bps_or_zero(rate: ComponentRate) -> Decimal {
    match rate {
        ComponentRate::NotApplicable => Decimal::ZERO,
        ComponentRate::Rate(v) => v,
    }
}

/// Computes entry-side cost per 1.0 lot in account currency (half-spread + entry commission + entry slippage).
pub(crate) fn entry_cost_per_lot_account(
    cost_model: &CostModel,
    spec: &InstrumentRiskSpec,
    proposal: &Tier1Proposal,
    fx_quote_to_account: Decimal,
    fx_cm_to_account: Decimal,
) -> Result<Decimal, String> {
    let notional_quote = proposal.entry_worst * spec.contract_size;
    let side_bps = match proposal.direction {
        Direction::Long => bps_or_zero(cost_model.commission.buy_bps),
        Direction::Short => bps_or_zero(cost_model.commission.sell_bps),
    } + cost_model.slippage_bps_per_side;

    let mut cost = (notional_quote * side_bps / dec!(10_000)) * fx_quote_to_account;

    if let ComponentRate::Rate(per_lot) = cost_model.commission.per_lot_per_side {
        cost += per_lot * fx_cm_to_account;
    }

    if cost_model.spread == SpreadCostModel::BidAsk {
        let half_spread_quote = cost_model
            .spread_cost_per_side(spec.contract_size, proposal.bid, proposal.ask)
            .map_err(|e| e.to_string())?;
        cost += half_spread_quote * fx_quote_to_account;
    }

    Ok(cost)
}

/// Computes exit-side cost per 1.0 lot in account currency at `exit_price`
/// (half-spread + exit commission + exit slippage) for any contract size/direction/quote.
#[allow(clippy::too_many_arguments)]
pub(crate) fn exit_cost_per_lot_with_quotes(
    cost_model: &CostModel,
    contract_size: Decimal,
    direction: Direction,
    exit_price: Decimal,
    bid: Option<Decimal>,
    ask: Option<Decimal>,
    fx_quote_to_account: Decimal,
    fx_cm_to_account: Decimal,
) -> Result<Decimal, String> {
    let notional_quote = exit_price * contract_size;
    let side_bps = match direction {
        Direction::Long => bps_or_zero(cost_model.commission.sell_bps),
        Direction::Short => bps_or_zero(cost_model.commission.buy_bps),
    } + cost_model.slippage_bps_per_side;

    let mut cost = (notional_quote * side_bps / dec!(10_000)) * fx_quote_to_account;

    if let ComponentRate::Rate(per_lot) = cost_model.commission.per_lot_per_side {
        cost += per_lot * fx_cm_to_account;
    }

    if cost_model.spread == SpreadCostModel::BidAsk {
        let half_spread_quote = cost_model
            .spread_cost_per_side(contract_size, bid, ask)
            .map_err(|e| e.to_string())?;
        cost += half_spread_quote * fx_quote_to_account;
    }

    Ok(cost)
}

/// Computes exit-side cost per 1.0 lot in account currency at `exit_price`
/// (half-spread + exit commission + exit slippage).
pub(crate) fn exit_cost_per_lot_account(
    cost_model: &CostModel,
    spec: &InstrumentRiskSpec,
    proposal: &Tier1Proposal,
    exit_price: Decimal,
    fx_quote_to_account: Decimal,
    fx_cm_to_account: Decimal,
) -> Result<Decimal, String> {
    exit_cost_per_lot_with_quotes(
        cost_model,
        spec.contract_size,
        proposal.direction,
        exit_price,
        proposal.bid,
        proposal.ask,
        fx_quote_to_account,
        fx_cm_to_account,
    )
}

fn proposal_currencies(spec: &InstrumentRiskSpec) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(base) = &spec.base_currency {
        let b = base.trim().to_uppercase();
        if !b.is_empty() {
            out.push(b);
        }
    }
    let q = spec.quote_currency.trim().to_uppercase();
    if !q.is_empty() && !out.iter().any(|c| c == &q) {
        out.push(q);
    }
    out
}

pub(crate) fn compute_exposure_breakdown(
    account: &AccountRiskSnapshot,
    spec: &InstrumentRiskSpec,
    direction: Direction,
    new_notional_account: Decimal,
) -> ExposureBreakdown {
    let mut gross = Decimal::ZERO;
    let mut net = Decimal::ZERO;
    let mut instrument = Decimal::ZERO;
    let mut asset_class = Decimal::ZERO;
    let mut by_ccy: BTreeMap<String, Decimal> = BTreeMap::new();

    for pos in &account.open_positions {
        let n = pos.notional_account.abs();
        gross += n;
        net += pos.direction.sign() * n;
        if pos
            .canonical_instrument
            .eq_ignore_ascii_case(&spec.canonical_instrument)
        {
            instrument += n;
        }
        if pos.asset_class == spec.asset_class {
            asset_class += n;
        }
        let mut pos_ccys = Vec::new();
        if let Some(base) = &pos.base_currency {
            let b = base.trim().to_uppercase();
            if !b.is_empty() {
                pos_ccys.push(b);
            }
        }
        let q = pos.quote_currency.trim().to_uppercase();
        if !q.is_empty() && !pos_ccys.iter().any(|c| c == &q) {
            pos_ccys.push(q);
        }
        for c in pos_ccys {
            *by_ccy.entry(c).or_insert(Decimal::ZERO) += n;
        }
    }

    let add = new_notional_account.abs();
    gross += add;
    net += direction.sign() * add;
    instrument += add;
    asset_class += add;

    let prop_ccys = proposal_currencies(spec);
    let mut max_prop_ccy = Decimal::ZERO;
    for c in &prop_ccys {
        let entry = by_ccy.entry(c.clone()).or_insert(Decimal::ZERO);
        *entry += add;
        if *entry > max_prop_ccy {
            max_prop_ccy = *entry;
        }
    }

    let effective_leverage = if account.equity > Decimal::ZERO {
        gross / account.equity
    } else {
        Decimal::ZERO
    };

    ExposureBreakdown {
        gross_exposure: gross,
        net_exposure: net,
        instrument_exposure: instrument,
        currency_exposures: by_ccy,
        max_proposal_currency_exposure: max_prop_ccy,
        asset_class_exposure: asset_class,
        effective_leverage,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_reject(
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    cost_model: &CostModel,
    gap_profile: Option<&GapProfileConfig>,
    fx_quote_to_account: Option<Decimal>,
    fx_source: Option<String>,
    planned_risk_budget: Decimal,
    stressed_risk_budget: Decimal,
    exposure: ExposureBreakdown,
    reason_codes: Vec<String>,
    reasons: Vec<String>,
) -> Tier1RiskAssessment {
    let margin_utilization_after_pct = if account.equity > Decimal::ZERO {
        account.margin_used / account.equity
    } else {
        Decimal::ZERO
    };
    Tier1RiskAssessment {
        decision: RiskDecision::Reject,
        account_id: account.account_id.clone(),
        account_currency: account.account_currency.clone(),
        rules_version: rules.version.clone(),
        rules_sha256: rules.sha256.clone(),
        rules_status: rules.status.clone(),
        cost_model_version: cost_model.version.clone(),
        cost_model_sha256: cost_model.sha256.clone(),
        gap_profile_version: gap_profile.map(|g| g.version.clone()),
        gap_profile_sha256: gap_profile.map(|g| g.sha256.clone()),
        gap_profile_status: gap_profile.map(|g| g.status.clone()),
        fx_quote_to_account,
        fx_source,
        lot_size: Decimal::ZERO,
        lot_by_planned_risk: Decimal::ZERO,
        lot_by_stressed_risk: Decimal::ZERO,
        lot_by_margin_cap: Decimal::ZERO,
        lot_by_effective_leverage: Decimal::ZERO,
        lot_by_exposure_cap: Decimal::ZERO,
        planned_risk_budget,
        stressed_risk_budget,
        planned_risk: Decimal::ZERO,
        stressed_risk: Decimal::ZERO,
        entry_cost_total: Decimal::ZERO,
        exit_cost_at_sl_total: Decimal::ZERO,
        roundtrip_cost_at_tp_total: Decimal::ZERO,
        net_tp: Decimal::ZERO,
        net_rr: Decimal::ZERO,
        breakeven_winrate: None,
        margin_required: Decimal::ZERO,
        margin_utilization_after_pct,
        exposure,
        reason_codes,
        reasons,
    }
}

/// Verifies ALL Tier-1 limits simultaneously at `lot_final` (FR-RISK-06).
/// Used for both `Allow` and `Reduce` so a reduced lot can never bypass any constraint.
#[allow(clippy::too_many_arguments)]
pub(crate) fn verify_all_limits_at_lot(
    lot_final: Decimal,
    spec: &InstrumentRiskSpec,
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    planned_risk: Decimal,
    planned_risk_budget: Decimal,
    stressed_risk: Decimal,
    stressed_risk_budget: Decimal,
    margin_required: Decimal,
    exposure: &ExposureBreakdown,
    net_tp: Decimal,
    net_rr: Decimal,
) -> Vec<(String, String)> {
    verify_all_limits_at_lot_inner(
        lot_final,
        spec,
        account,
        rules,
        planned_risk,
        planned_risk_budget,
        stressed_risk,
        stressed_risk_budget,
        margin_required,
        exposure,
        net_tp,
        net_rr,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn verify_all_limits_at_lot_inner(
    lot_final: Decimal,
    spec: &InstrumentRiskSpec,
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    planned_risk: Decimal,
    planned_risk_budget: Decimal,
    stressed_risk: Decimal,
    stressed_risk_budget: Decimal,
    margin_required: Decimal,
    exposure: &ExposureBreakdown,
    net_tp: Decimal,
    net_rr: Decimal,
    enforce_min_net_rr: bool,
) -> Vec<(String, String)> {
    let mut violations = Vec::new();
    if lot_final < spec.lot_min || lot_final <= Decimal::ZERO {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            format!("final lot {lot_final} is below lot_min {}", spec.lot_min),
        ));
    }
    if planned_risk > planned_risk_budget {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            format!("planned_risk {planned_risk} exceeds budget {planned_risk_budget}"),
        ));
    }
    if stressed_risk > stressed_risk_budget {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            format!("stressed_risk {stressed_risk} exceeds stressed budget {stressed_risk_budget}"),
        ));
    }
    let margin_cap = account.equity * rules.max_margin_utilization_pct;
    if account.margin_used + margin_required > margin_cap {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            format!(
                "margin after entry ({}) exceeds account margin cap ({margin_cap})",
                account.margin_used + margin_required
            ),
        ));
    }
    if exposure.effective_leverage > rules.max_effective_leverage {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            format!(
                "effective_leverage ({}) exceeds max_effective_leverage ({})",
                exposure.effective_leverage, rules.max_effective_leverage
            ),
        ));
    }
    if exposure.gross_exposure > account.equity * rules.max_gross_exposure_pct {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            "gross exposure exceeds max_gross_exposure_pct".to_string(),
        ));
    }
    if exposure.instrument_exposure > account.equity * rules.max_instrument_exposure_pct {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            "instrument exposure exceeds max_instrument_exposure_pct".to_string(),
        ));
    }
    if exposure.max_proposal_currency_exposure > account.equity * rules.max_currency_exposure_pct {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            "currency exposure exceeds max_currency_exposure_pct".to_string(),
        ));
    }
    if exposure.asset_class_exposure > account.equity * rules.max_asset_class_exposure_pct {
        violations.push((
            REASON_LIMIT_BREACHED_AT_FINAL_LOT.to_string(),
            "asset class exposure exceeds max_asset_class_exposure_pct".to_string(),
        ));
    }
    if enforce_min_net_rr && (net_tp <= Decimal::ZERO || net_rr < rules.min_net_rr) {
        violations.push((
            REASON_NET_RR_BELOW_MINIMUM.to_string(),
            format!(
                "net RR after costs ({:.4}) below min_net_rr ({:.4}); net_tp={:.4}",
                net_rr.round_dp(4),
                rules.min_net_rr.round_dp(4),
                net_tp.round_dp(4)
            ),
        ));
    }
    violations
}

/// Orientation of an FX quote converting commission currency `A` into quote currency `B`
/// (`SAKSI-C08`, `Bab 4.7`, `M17`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommissionFxOrientation {
    /// Quote pair is `A/B` (buying `A` pays `ask`).
    BaseIsCommission,
    /// Quote pair is `B/A` (buying `A` pays `1 / bid`).
    QuoteIsCommission,
}

/// Breakdown returned by [`evaluate_ewmac_cost_gate`] (`ewmac-16-64-v1.md` Bab 4.4 & 5.2, `P-10`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacCostGateOutcome {
    pub accepted: bool,
    pub reason_code: Option<String>,
    pub reason: String,
    pub spread_cost: Option<Decimal>,
    pub slippage_cost: Option<Decimal>,
    pub commission_cost: Option<Decimal>,
    pub swap_cost: Option<Decimal>,
    pub total_cost: Option<Decimal>,
    pub cost_atr_ratio: Option<Decimal>,
    pub fx_conversion_used: Option<Decimal>,
}

/// Quote age counts from `eval_time` (`K-51 A8/A11/T1`), not from the time the quote was selected.
fn quote_is_valid(q: &RecordedQuote, eval_time: DateTime<Utc>) -> bool {
    let age = eval_time - q.quote_time;
    age >= Duration::zero()
        && age <= Duration::hours(1)
        && q.bid > Decimal::ZERO
        && q.ask > Decimal::ZERO
        && q.bid < q.ask
}

/// Pure OD-21 cost-gate check for EWMAC `signal_reversal` (`Bab 4.4`, `Bab 5.2`, `P-10`,
/// `M14`–`M18`). Evaluates spread, FX commission conversion, and swap as of `account_eval_time`,
/// while keeping slippage anchored to `mid_signal`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_ewmac_cost_gate(
    account_eval_time: DateTime<Utc>,
    mid_signal: Decimal,
    atr_unrounded: Decimal,
    account_quote: Option<&RecordedQuote>,
    fx_conversion_quote: Option<&RecordedQuote>,
    fx_orientation: CommissionFxOrientation,
    commission_currency: &str,
    quote_currency: &str,
    contract_size: Decimal,
    cost_model: &CostModel,
    swap_input: &SwapCostInput,
) -> EwmacCostGateOutcome {
    if mid_signal <= Decimal::ZERO
        || atr_unrounded <= Decimal::ZERO
        || contract_size <= Decimal::ZERO
    {
        return EwmacCostGateOutcome {
            accepted: false,
            reason_code: Some(REASON_INVALID_INPUTS.to_string()),
            reason: "mid_signal, atr_unrounded, and contract_size must be positive".to_string(),
            spread_cost: None,
            slippage_cost: None,
            commission_cost: None,
            swap_cost: None,
            total_cost: None,
            cost_atr_ratio: None,
            fx_conversion_used: None,
        };
    }

    let Some(acct_q) = account_quote.filter(|q| quote_is_valid(q, account_eval_time)) else {
        return EwmacCostGateOutcome {
            accepted: false,
            reason_code: Some(REASON_ACCOUNT_QUOTE_UNAVAILABLE.to_string()),
            reason: "account quote missing, expired (>1h), or invalid (bid >= ask)".to_string(),
            spread_cost: None,
            slippage_cost: None,
            commission_cost: None,
            swap_cost: None,
            total_cost: None,
            cost_atr_ratio: None,
            fx_conversion_used: None,
        };
    };

    // Spread counted ONCE (M16).
    let spread_cost = acct_q.ask - acct_q.bid;
    // Slippage counted for BOTH sides on `mid_signal` (M16).
    let slippage_cost = dec!(2) * cost_model.slippage_bps_per_side / dec!(10_000) * mid_signal;

    // Commission converted from commission currency A to quote currency B (`SAKSI-C08`, M17).
    let per_lot_side = match cost_model.commission.per_lot_per_side {
        ComponentRate::Rate(v) => v,
        ComponentRate::NotApplicable => Decimal::ZERO,
    };
    let (commission_cost, fx_conversion_used) = if per_lot_side.is_zero()
        || commission_currency.eq_ignore_ascii_case(quote_currency)
    {
        (dec!(2) * per_lot_side / contract_size, Some(Decimal::ONE))
    } else {
        let Some(fx_q) = fx_conversion_quote.filter(|q| quote_is_valid(q, account_eval_time))
        else {
            return EwmacCostGateOutcome {
                    accepted: false,
                    reason_code: Some(REASON_FX_CONVERSION_UNAVAILABLE.to_string()),
                    reason: format!(
                        "commission FX quote from {commission_currency} to {quote_currency} missing, expired (>1h), or invalid"
                    ),
                    spread_cost: Some(spread_cost),
                    slippage_cost: Some(slippage_cost),
                    commission_cost: None,
                    swap_cost: None,
                    total_cost: None,
                    cost_atr_ratio: None,
                    fx_conversion_used: None,
                };
        };
        let rate = match fx_orientation {
            CommissionFxOrientation::BaseIsCommission => fx_q.ask,
            CommissionFxOrientation::QuoteIsCommission => Decimal::ONE / fx_q.bid,
        };
        (dec!(2) * per_lot_side / contract_size * rate, Some(rate))
    };

    // Swap: ZeroMode -> 0; VerifiedPricePerNight -> paid side * 70, received = 0 (M15);
    // UnverifiedUnit -> REJECT (M14, even when rate is positive/received).
    let swap_cost = match swap_input {
        SwapCostInput::ZeroMode => Decimal::ZERO,
        SwapCostInput::VerifiedPricePerNight {
            price_per_night, ..
        } => {
            if *price_per_night < Decimal::ZERO {
                (-*price_per_night) * EWMAC_EXPECTED_SWAP_NIGHTS
            } else {
                Decimal::ZERO
            }
        }
        SwapCostInput::UnverifiedUnit {
            declared_unit,
            reason,
        } => {
            return EwmacCostGateOutcome {
                accepted: false,
                reason_code: Some(REASON_SWAP_UNIT_UNVERIFIED.to_string()),
                reason: format!("swap unit '{declared_unit}' is unverified: {reason}"),
                spread_cost: Some(spread_cost),
                slippage_cost: Some(slippage_cost),
                commission_cost: Some(commission_cost),
                swap_cost: None,
                total_cost: None,
                cost_atr_ratio: None,
                fx_conversion_used,
            };
        }
    };

    let total_cost = spread_cost + slippage_cost + commission_cost + swap_cost;
    let ratio = total_cost / atr_unrounded;
    let max_allowed = EWMAC_MAX_COST_ATR_RATIO * atr_unrounded;
    let accepted = total_cost <= max_allowed;
    EwmacCostGateOutcome {
        accepted,
        reason_code: if accepted {
            None
        } else {
            Some(REASON_COST_EXCEEDS_ATR_LIMIT.to_string())
        },
        reason: if accepted {
            format!("cost {total_cost} <= 0.2 * ATR ({max_allowed})")
        } else {
            format!("cost {total_cost} > 0.2 * ATR ({max_allowed})")
        },
        spread_cost: Some(spread_cost),
        slippage_cost: Some(slippage_cost),
        commission_cost: Some(commission_cost),
        swap_cost: Some(swap_cost),
        total_cost: Some(total_cost),
        cost_atr_ratio: Some(ratio),
        fx_conversion_used,
    }
}

/// Output of [`evaluate_tier1_signal_reversal_ewmac`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EwmacTier1Outcome {
    pub assessment: Tier1RiskAssessment,
    pub cost_gate: Option<EwmacCostGateOutcome>,
    /// Always set when this signal replaces a prior signal, even if exit event failed (`K-55`, `M34`).
    pub requires_closed_signal_id: Option<String>,
}

/// Pure Risk Tier-1 screening for EWMAC `signal_reversal` (`Bab 4.7`, `K-55`, `K-56`).
///
/// Unconditionally requires either `GapProfileAccessMode::SyntheticFixtureVerified(_)` or
/// `GapProfileAccessMode::PreregisteredRealForward(_)` on EVERY call (`M37`, `P0B-05`).
/// Real-data forward calls evaluate the gap profile in normal `GapProfileAccessMode::Production`
/// mode so `synthetic_test_only` gap profiles are always rejected (`F-75`).
/// Reuses the exact same sizing core as [`evaluate_tier1_risk_with_mode`], skipping only `min_net_rr`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_tier1_signal_reversal_ewmac(
    proposal: &Tier1Proposal,
    mid_signal: Decimal,
    atr_unrounded: Decimal,
    account_quote: Option<&RecordedQuote>,
    fx_conversion_quote: Option<&RecordedQuote>,
    fx_orientation: CommissionFxOrientation,
    swap_input: &SwapCostInput,
    event_decision: EventDecision,
    requires_closed_signal_id: Option<String>,
    spec: &InstrumentRiskSpec,
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    cost_model: &CostModel,
    gap_profile: Option<&GapProfileConfig>,
    fx_rates: &[FxRateQuote],
    mode: GapProfileAccessMode,
) -> EwmacTier1Outcome {
    let base_exposure =
        compute_exposure_breakdown(account, spec, proposal.direction, Decimal::ZERO);
    let planned_risk_budget = if account.equity > Decimal::ZERO {
        account.equity * rules.max_trade_risk_pct
    } else {
        Decimal::ZERO
    };
    let stressed_risk_budget = rules.stressed_budget_multiplier_m * planned_risk_budget;

    // Boundary 3 / M37 / P0B-05: EWMAC Tier 1 ALWAYS requires verified synthetic DB provenance
    // or a locked preregistered real-forward proof on every call.
    if !matches!(
        mode,
        GapProfileAccessMode::SyntheticFixtureVerified(_)
            | GapProfileAccessMode::PreregisteredRealForward(_)
    ) {
        return EwmacTier1Outcome {
            assessment: build_reject(
                account,
                rules,
                cost_model,
                gap_profile,
                None,
                None,
                planned_risk_budget,
                stressed_risk_budget,
                base_exposure,
                vec![REASON_NON_SYNTHETIC_INPUT.to_string()],
                vec![
                    "EWMAC Tier 1 path requires verified SyntheticOriginProof or PreregisteredForwardOriginProof on every call (K-56, M37, P0B-05)"
                        .to_string(),
                ],
            ),
            cost_gate: None,
            requires_closed_signal_id,
        };
    }

    // Event gate LOCKOUT blocks account evaluation while keeping ResearchSignal intact (M24).
    if event_decision == EventDecision::Lockout {
        return EwmacTier1Outcome {
            assessment: build_reject(
                account,
                rules,
                cost_model,
                gap_profile,
                None,
                None,
                planned_risk_budget,
                stressed_risk_budget,
                base_exposure,
                vec![REASON_EVENT_LOCKOUT.to_string()],
                vec!["event_decision=LOCKOUT blocks account order evaluation".to_string()],
            ),
            cost_gate: None,
            requires_closed_signal_id,
        };
    }

    let cost_gate = evaluate_ewmac_cost_gate(
        proposal.decision_time,
        mid_signal,
        atr_unrounded,
        account_quote,
        fx_conversion_quote,
        fx_orientation,
        &cost_model.account_currency,
        &spec.quote_currency,
        spec.contract_size,
        cost_model,
        swap_input,
    );
    if !cost_gate.accepted {
        let code = cost_gate
            .reason_code
            .clone()
            .unwrap_or_else(|| REASON_COST_EXCEEDS_ATR_LIMIT.to_string());
        return EwmacTier1Outcome {
            assessment: build_reject(
                account,
                rules,
                cost_model,
                gap_profile,
                None,
                None,
                planned_risk_budget,
                stressed_risk_budget,
                base_exposure,
                vec![code],
                vec![cost_gate.reason.clone()],
            ),
            cost_gate: Some(cost_gate),
            requires_closed_signal_id,
        };
    }

    // Real-data forward path ALWAYS runs gap profile validation under normal Production mode (F-75).
    let gap_mode = match mode {
        GapProfileAccessMode::PreregisteredRealForward(_) => GapProfileAccessMode::Production,
        other => other,
    };
    let assessment = evaluate_tier1_risk_core(
        proposal,
        spec,
        account,
        rules,
        cost_model,
        gap_profile,
        fx_rates,
        gap_mode,
        false,
        true,
        false,
    );
    EwmacTier1Outcome {
        assessment,
        cost_gate: Some(cost_gate),
        requires_closed_signal_id,
    }
}

/// Pure, currency-agnostic Risk Tier-1 screening function enforcing `F-75` in production mode
/// (`AUD-P0-RISK-17`). Rejects `synthetic_test_only` gap profiles.
pub fn evaluate_tier1_risk(
    proposal: &Tier1Proposal,
    spec: &InstrumentRiskSpec,
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    cost_model: &CostModel,
    gap_profile: Option<&GapProfileConfig>,
    fx_rates: &[FxRateQuote],
) -> Tier1RiskAssessment {
    evaluate_tier1_risk_with_mode(
        proposal,
        spec,
        account,
        rules,
        cost_model,
        gap_profile,
        fx_rates,
        GapProfileAccessMode::Production,
    )
}

/// Mode-aware Tier-1 screening function enforcing `F-75` (`validate_gap_profile_mode`, `M32`).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_tier1_risk_with_mode(
    proposal: &Tier1Proposal,
    spec: &InstrumentRiskSpec,
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    cost_model: &CostModel,
    gap_profile: Option<&GapProfileConfig>,
    fx_rates: &[FxRateQuote],
    mode: GapProfileAccessMode,
) -> Tier1RiskAssessment {
    evaluate_tier1_risk_core(
        proposal,
        spec,
        account,
        rules,
        cost_model,
        gap_profile,
        fx_rates,
        mode,
        true,
        false,
        false,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_tier1_risk_for_unit_test(
    proposal: &Tier1Proposal,
    spec: &InstrumentRiskSpec,
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    cost_model: &CostModel,
    gap_profile: Option<&GapProfileConfig>,
    fx_rates: &[FxRateQuote],
) -> Tier1RiskAssessment {
    evaluate_tier1_risk_core(
        proposal,
        spec,
        account,
        rules,
        cost_model,
        gap_profile,
        fx_rates,
        GapProfileAccessMode::Production,
        true,
        false,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn evaluate_tier1_risk_core(
    proposal: &Tier1Proposal,
    spec: &InstrumentRiskSpec,
    account: &AccountRiskSnapshot,
    rules: &Tier1MasterRules,
    cost_model: &CostModel,
    gap_profile: Option<&GapProfileConfig>,
    fx_rates: &[FxRateQuote],
    mode: GapProfileAccessMode,
    enforce_min_net_rr: bool,
    allow_signal_reversal_checked: bool,
    skip_f75_unit_test: bool,
) -> Tier1RiskAssessment {
    let base_exposure =
        compute_exposure_breakdown(account, spec, proposal.direction, Decimal::ZERO);
    let planned_risk_budget = if account.equity > Decimal::ZERO {
        account.equity * rules.max_trade_risk_pct
    } else {
        Decimal::ZERO
    };
    let stressed_risk_budget = rules.stressed_budget_multiplier_m * planned_risk_budget;

    // 1. Validate basic numeric inputs fail-closed.
    if account.equity <= Decimal::ZERO
        || account.margin_used < Decimal::ZERO
        || spec.contract_size <= Decimal::ZERO
        || spec.lot_min <= Decimal::ZERO
        || spec.lot_step <= Decimal::ZERO
        || spec.margin_requirement_rate <= Decimal::ZERO
        || proposal.entry_worst <= Decimal::ZERO
        || !proposal
            .canonical_instrument
            .eq_ignore_ascii_case(&spec.canonical_instrument)
        || (spec.asset_class == MarketClass::Forex
            && spec
                .base_currency
                .as_deref()
                .is_none_or(|b| b.trim().is_empty()))
    {
        return build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            None,
            None,
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            vec![REASON_INVALID_INPUTS.to_string()],
            vec![
                "invalid non-positive equity, contract/lot spec, margin rate, or entry price; proposal and spec of different instruments; or forex spec without base currency"
                    .to_string(),
            ],
        );
    }

    // 2. Exit kind check (FR-RISK-15, OD-21): signal reversal without TP fails closed unless
    // evaluated through the dedicated EWMAC cost-gate path.
    if proposal.exit_kind == ExitKind::SignalReversal && !allow_signal_reversal_checked {
        return build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            None,
            None,
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            vec![REASON_OD21_SUBSTITUTE_UNDECIDED.to_string()],
            vec![
                "exit_kind=signal_reversal without fixed TP rejected fail-closed: OD-21 substitute check undecided"
                    .to_string(),
            ],
        );
    }

    let take_profit = if allow_signal_reversal_checked {
        proposal.take_profit
    } else {
        let Some(tp) = proposal.take_profit else {
            return build_reject(
                account,
                rules,
                cost_model,
                gap_profile,
                None,
                None,
                planned_risk_budget,
                stressed_risk_budget,
                base_exposure,
                vec![REASON_MISSING_TAKE_PROFIT.to_string()],
                vec!["tp_sl proposal is missing take_profit".to_string()],
            );
        };
        Some(tp)
    };

    // 2b. F-75 (AUD-P0-RISK-17): reject synthetic_test_only gap profiles on production path (M32).
    if let Some(cfg) = gap_profile {
        if !skip_f75_unit_test {
            if let Err(err) = validate_gap_profile_mode(&cfg.status, mode) {
                return build_reject(
                    account,
                    rules,
                    cost_model,
                    gap_profile,
                    None,
                    None,
                    planned_risk_budget,
                    stressed_risk_budget,
                    base_exposure,
                    vec![REASON_SYNTHETIC_GAP_PROFILE_REJECTED.to_string()],
                    vec![err.to_string()],
                );
            }
        }
    }

    // 3. Gap profile check (FR-RISK-19): missing or expired profile fails closed; never default G = 0.
    let Some(gap_entry) = gap_profile
        .and_then(|cfg| cfg.gap_for(&proposal.canonical_instrument, proposal.decision_time))
    else {
        return build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            None,
            None,
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            vec![REASON_GAP_PROFILE_UNAVAILABLE.to_string()],
            vec![format!(
                "gap profile unavailable or expired for {} at {}",
                proposal.canonical_instrument, proposal.decision_time
            )],
        );
    };

    // 4. FX conversion check (B-04a decision 2.4): quote_currency -> account_currency.
    let Some((fx_q2a, fx_q2a_source)) = resolve_fx_rate(
        &spec.quote_currency,
        &account.account_currency,
        proposal.decision_time,
        fx_rates,
    ) else {
        return build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            None,
            None,
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            vec![REASON_FX_CONVERSION_UNAVAILABLE.to_string()],
            vec![format!(
                "no valid/fresh FX conversion rate from {} to {} at {}",
                spec.quote_currency, account.account_currency, proposal.decision_time
            )],
        );
    };

    // Convert per-lot commission currency if cost_model.account_currency differs from account.account_currency.
    let Some((fx_cm2a, _)) = resolve_fx_rate(
        &cost_model.account_currency,
        &account.account_currency,
        proposal.decision_time,
        fx_rates,
    ) else {
        return build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            Some(fx_q2a),
            Some(fx_q2a_source),
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            vec![REASON_FX_CONVERSION_UNAVAILABLE.to_string()],
            vec![format!(
                "no valid/fresh FX conversion rate from cost model currency {} to {} at {}",
                cost_model.account_currency, account.account_currency, proposal.decision_time
            )],
        );
    };

    // 5. Price geometry check (FR-RISK-06: never tighten SL).
    let dir = proposal.direction;
    let geometry_ok = match take_profit {
        Some(tp) => dir.geometry_is_valid(proposal.entry_worst, proposal.stop_loss, tp),
        None => match dir {
            Direction::Long => proposal.stop_loss < proposal.entry_worst,
            Direction::Short => proposal.stop_loss > proposal.entry_worst,
        },
    };
    if !geometry_ok {
        return build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            Some(fx_q2a),
            Some(fx_q2a_source),
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            vec![REASON_INVALID_GEOMETRY.to_string()],
            vec![format!(
                "invalid price geometry for {}: entry={}, sl={}, tp={:?}",
                dir.as_str(),
                proposal.entry_worst,
                proposal.stop_loss,
                take_profit
            )],
        );
    }

    // 6. Per-lot costs and risk calculation (ADR-031 Decimal).
    let sl_dist_price = dir.risk_per_unit(proposal.entry_worst, proposal.stop_loss);
    let tp_dist_price = take_profit
        .map(|tp| dir.pnl_per_unit(proposal.entry_worst, tp))
        .unwrap_or(Decimal::ZERO);

    let entry_cost_per_lot =
        match entry_cost_per_lot_account(cost_model, spec, proposal, fx_q2a, fx_cm2a) {
            Ok(c) => c,
            Err(e) => {
                return build_reject(
                    account,
                    rules,
                    cost_model,
                    gap_profile,
                    Some(fx_q2a),
                    Some(fx_q2a_source),
                    planned_risk_budget,
                    stressed_risk_budget,
                    base_exposure,
                    vec![REASON_COST_MODEL_ERROR.to_string()],
                    vec![format!("entry cost model error (fail-closed): {e}")],
                );
            }
        };
    let exit_cost_sl_per_lot = match exit_cost_per_lot_account(
        cost_model,
        spec,
        proposal,
        proposal.stop_loss,
        fx_q2a,
        fx_cm2a,
    ) {
        Ok(c) => c,
        Err(e) => {
            return build_reject(
                account,
                rules,
                cost_model,
                gap_profile,
                Some(fx_q2a),
                Some(fx_q2a_source),
                planned_risk_budget,
                stressed_risk_budget,
                base_exposure,
                vec![REASON_COST_MODEL_ERROR.to_string()],
                vec![format!("exit SL cost model error (fail-closed): {e}")],
            );
        }
    };
    let exit_cost_tp_per_lot = match take_profit {
        Some(tp) => {
            match exit_cost_per_lot_account(cost_model, spec, proposal, tp, fx_q2a, fx_cm2a) {
                Ok(c) => c,
                Err(e) => {
                    return build_reject(
                        account,
                        rules,
                        cost_model,
                        gap_profile,
                        Some(fx_q2a),
                        Some(fx_q2a_source),
                        planned_risk_budget,
                        stressed_risk_budget,
                        base_exposure,
                        vec![REASON_COST_MODEL_ERROR.to_string()],
                        vec![format!("exit TP cost model error (fail-closed): {e}")],
                    );
                }
            }
        }
        None => Decimal::ZERO,
    };

    // Stressed exit price: SL - G (Long) or SL + G (Short), plus exit slippage/commission at stressed exit.
    let stressed_exit_price = match dir {
        Direction::Long => (proposal.stop_loss - gap_entry.gap_price).max(Decimal::ZERO),
        Direction::Short => proposal.stop_loss + gap_entry.gap_price,
    };
    let exit_cost_stressed_per_lot = match exit_cost_per_lot_account(
        cost_model,
        spec,
        proposal,
        stressed_exit_price,
        fx_q2a,
        fx_cm2a,
    ) {
        Ok(c) => c,
        Err(e) => {
            return build_reject(
                account,
                rules,
                cost_model,
                gap_profile,
                Some(fx_q2a),
                Some(fx_q2a_source),
                planned_risk_budget,
                stressed_risk_budget,
                base_exposure,
                vec![REASON_COST_MODEL_ERROR.to_string()],
                vec![format!("stressed exit cost model error (fail-closed): {e}")],
            );
        }
    };

    let sl_price_loss_per_lot = sl_dist_price * spec.contract_size * fx_q2a;
    let planned_risk_per_lot = sl_price_loss_per_lot + entry_cost_per_lot + exit_cost_sl_per_lot;

    let stressed_price_loss_per_lot =
        (sl_dist_price + gap_entry.gap_price) * spec.contract_size * fx_q2a;
    let stressed_risk_per_lot =
        stressed_price_loss_per_lot + entry_cost_per_lot + exit_cost_stressed_per_lot;

    let notional_per_lot = proposal.entry_worst * spec.contract_size * fx_q2a;
    let margin_per_lot = notional_per_lot * spec.margin_requirement_rate;

    if planned_risk_per_lot <= Decimal::ZERO
        || stressed_risk_per_lot <= Decimal::ZERO
        || notional_per_lot <= Decimal::ZERO
        || margin_per_lot <= Decimal::ZERO
    {
        return build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            Some(fx_q2a),
            Some(fx_q2a_source),
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            vec![REASON_INVALID_INPUTS.to_string()],
            vec!["computed risk, notional, or margin per lot is non-positive".to_string()],
        );
    }

    // 7. Compute max lot independently per constraint (FR-RISK-02, 03, 17, 19).
    let lot_planned_raw = planned_risk_budget / planned_risk_per_lot;
    let lot_stressed_raw = stressed_risk_budget / stressed_risk_per_lot;

    let remaining_margin = (account.equity * rules.max_margin_utilization_pct
        - account.margin_used)
        .max(Decimal::ZERO);
    let lot_margin_raw = remaining_margin / margin_per_lot;

    let remaining_leverage_notional = (account.equity * rules.max_effective_leverage
        - base_exposure.gross_exposure)
        .max(Decimal::ZERO);
    let lot_leverage_raw = remaining_leverage_notional / notional_per_lot;

    let remaining_gross = (account.equity * rules.max_gross_exposure_pct
        - base_exposure.gross_exposure)
        .max(Decimal::ZERO);
    let remaining_inst = (account.equity * rules.max_instrument_exposure_pct
        - base_exposure.instrument_exposure)
        .max(Decimal::ZERO);
    let remaining_asset = (account.equity * rules.max_asset_class_exposure_pct
        - base_exposure.asset_class_exposure)
        .max(Decimal::ZERO);

    let prop_ccys = proposal_currencies(spec);
    let mut remaining_ccy = account.equity * rules.max_currency_exposure_pct;
    for c in &prop_ccys {
        let existing = base_exposure
            .currency_exposures
            .get(c)
            .copied()
            .unwrap_or(Decimal::ZERO);
        let rem = (account.equity * rules.max_currency_exposure_pct - existing).max(Decimal::ZERO);
        if rem < remaining_ccy {
            remaining_ccy = rem;
        }
    }
    let min_exposure_notional = remaining_gross
        .min(remaining_inst)
        .min(remaining_ccy)
        .min(remaining_asset);
    let lot_exposure_raw = min_exposure_notional / notional_per_lot;

    let lot_by_planned = floor_lot_to_step(lot_planned_raw, spec.lot_step).unwrap_or(Decimal::ZERO);
    let lot_by_stressed =
        floor_lot_to_step(lot_stressed_raw, spec.lot_step).unwrap_or(Decimal::ZERO);
    let lot_by_margin = floor_lot_to_step(lot_margin_raw, spec.lot_step).unwrap_or(Decimal::ZERO);
    let lot_by_leverage =
        floor_lot_to_step(lot_leverage_raw, spec.lot_step).unwrap_or(Decimal::ZERO);
    let lot_by_exposure =
        floor_lot_to_step(lot_exposure_raw, spec.lot_step).unwrap_or(Decimal::ZERO);

    let lot_min_raw = lot_planned_raw
        .min(lot_stressed_raw)
        .min(lot_margin_raw)
        .min(lot_leverage_raw)
        .min(lot_exposure_raw);
    let lot_final = floor_lot_to_step(lot_min_raw, spec.lot_step).unwrap_or(Decimal::ZERO);

    // 8. Below lot_min -> REJECT (never bump risk budget, never narrow SL).
    if lot_final < spec.lot_min || lot_final <= Decimal::ZERO {
        let mut reason_codes = Vec::new();
        let mut reasons = Vec::new();
        if lot_by_planned < spec.lot_min {
            reason_codes.push(REASON_BELOW_LOT_MIN_PLANNED_RISK.to_string());
            reasons.push(format!(
                "lot from planned risk budget ({lot_by_planned}) < lot_min ({}); SL is NOT tightened",
                spec.lot_min
            ));
        }
        if lot_by_stressed < spec.lot_min {
            reason_codes.push(REASON_BELOW_LOT_MIN_STRESSED_RISK.to_string());
            reasons.push(format!(
                "lot from stressed risk budget ({lot_by_stressed}) < lot_min ({})",
                spec.lot_min
            ));
        }
        if lot_by_margin < spec.lot_min {
            reason_codes.push(REASON_BELOW_LOT_MIN_MARGIN_CAP.to_string());
            reasons.push(format!(
                "lot from account margin cap ({lot_by_margin}) < lot_min ({})",
                spec.lot_min
            ));
        }
        if lot_by_leverage < spec.lot_min {
            reason_codes.push(REASON_BELOW_LOT_MIN_EFFECTIVE_LEVERAGE.to_string());
            reasons.push(format!(
                "lot from effective leverage cap ({lot_by_leverage}) < lot_min ({})",
                spec.lot_min
            ));
        }
        if lot_by_exposure < spec.lot_min {
            reason_codes.push(REASON_BELOW_LOT_MIN_EXPOSURE_CAP.to_string());
            reasons.push(format!(
                "lot from exposure caps ({lot_by_exposure}) < lot_min ({})",
                spec.lot_min
            ));
        }
        let mut rej = build_reject(
            account,
            rules,
            cost_model,
            gap_profile,
            Some(fx_q2a),
            Some(fx_q2a_source),
            planned_risk_budget,
            stressed_risk_budget,
            base_exposure,
            reason_codes,
            reasons,
        );
        rej.lot_by_planned_risk = lot_by_planned;
        rej.lot_by_stressed_risk = lot_by_stressed;
        rej.lot_by_margin_cap = lot_by_margin;
        rej.lot_by_effective_leverage = lot_by_leverage;
        rej.lot_by_exposure_cap = lot_by_exposure;
        return rej;
    }

    // 9. Compute exact totals at lot_final.
    let entry_cost_total = entry_cost_per_lot * lot_final;
    let exit_cost_at_sl_total = exit_cost_sl_per_lot * lot_final;
    let roundtrip_cost_at_tp_total = (entry_cost_per_lot + exit_cost_tp_per_lot) * lot_final;
    let planned_risk = planned_risk_per_lot * lot_final;
    let stressed_risk = stressed_risk_per_lot * lot_final;
    let (net_tp, net_rr, breakeven_winrate) = if take_profit.is_some() {
        let ntp =
            tp_dist_price * spec.contract_size * fx_q2a * lot_final - roundtrip_cost_at_tp_total;
        let (nrr, be) = compute_net_rr_and_breakeven(ntp, planned_risk);
        (ntp, nrr, be)
    } else {
        (Decimal::ZERO, Decimal::ZERO, None)
    };

    let new_notional = notional_per_lot * lot_final;
    let margin_required = margin_per_lot * lot_final;
    let margin_utilization_after_pct = (account.margin_used + margin_required) / account.equity;
    let exposure_after = compute_exposure_breakdown(account, spec, dir, new_notional);

    // 10. Re-check ALL limits at lot_final (mandatory for both ALLOW and REDUCE, FR-RISK-06).
    let violations = verify_all_limits_at_lot_inner(
        lot_final,
        spec,
        account,
        rules,
        planned_risk,
        planned_risk_budget,
        stressed_risk,
        stressed_risk_budget,
        margin_required,
        &exposure_after,
        net_tp,
        net_rr,
        enforce_min_net_rr,
    );

    if !violations.is_empty() {
        let mut reason_codes = Vec::with_capacity(violations.len());
        let mut reasons = Vec::with_capacity(violations.len());
        for (code, msg) in violations {
            if !reason_codes.contains(&code) {
                reason_codes.push(code);
            }
            reasons.push(msg);
        }
        return Tier1RiskAssessment {
            decision: RiskDecision::Reject,
            account_id: account.account_id.clone(),
            account_currency: account.account_currency.clone(),
            rules_version: rules.version.clone(),
            rules_sha256: rules.sha256.clone(),
            rules_status: rules.status.clone(),
            cost_model_version: cost_model.version.clone(),
            cost_model_sha256: cost_model.sha256.clone(),
            gap_profile_version: gap_profile.map(|g| g.version.clone()),
            gap_profile_sha256: gap_profile.map(|g| g.sha256.clone()),
            gap_profile_status: gap_profile.map(|g| g.status.clone()),
            fx_quote_to_account: Some(fx_q2a),
            fx_source: Some(fx_q2a_source),
            lot_size: Decimal::ZERO,
            lot_by_planned_risk: lot_by_planned,
            lot_by_stressed_risk: lot_by_stressed,
            lot_by_margin_cap: lot_by_margin,
            lot_by_effective_leverage: lot_by_leverage,
            lot_by_exposure_cap: lot_by_exposure,
            planned_risk_budget,
            stressed_risk_budget,
            planned_risk,
            stressed_risk,
            entry_cost_total,
            exit_cost_at_sl_total,
            roundtrip_cost_at_tp_total,
            net_tp,
            net_rr,
            breakeven_winrate,
            margin_required,
            margin_utilization_after_pct,
            exposure: exposure_after,
            reason_codes,
            reasons,
        };
    }

    // 11. Determine ALLOW vs REDUCE.
    let was_reduced = lot_final < lot_by_planned;
    let mut reason_codes = Vec::new();
    let mut reasons = Vec::new();
    let decision = if was_reduced {
        if lot_by_stressed == lot_final && lot_by_stressed < lot_by_planned {
            reason_codes.push(REASON_REDUCED_BY_STRESSED_RISK.to_string());
            reasons.push(format!(
                "reduced from {lot_by_planned} to {lot_final} lots by stressed_risk budget"
            ));
        }
        if lot_by_margin == lot_final && lot_by_margin < lot_by_planned {
            reason_codes.push(REASON_REDUCED_BY_MARGIN_CAP.to_string());
            reasons.push(format!(
                "reduced from {lot_by_planned} to {lot_final} lots by account margin cap"
            ));
        }
        if lot_by_leverage == lot_final && lot_by_leverage < lot_by_planned {
            reason_codes.push(REASON_REDUCED_BY_EFFECTIVE_LEVERAGE.to_string());
            reasons.push(format!(
                "reduced from {lot_by_planned} to {lot_final} lots by effective leverage cap"
            ));
        }
        if lot_by_exposure == lot_final && lot_by_exposure < lot_by_planned {
            reason_codes.push(REASON_REDUCED_BY_EXPOSURE_CAP.to_string());
            reasons.push(format!(
                "reduced from {lot_by_planned} to {lot_final} lots by exposure cap"
            ));
        }
        RiskDecision::Reduce
    } else {
        reason_codes.push(REASON_ALLOW_PASSED_ALL_TIER1.to_string());
        reasons.push(format!(
            "passed all Tier-1 limits: lot={lot_final}, net_rr={:.4}",
            net_rr.round_dp(4)
        ));
        RiskDecision::Allow
    };

    Tier1RiskAssessment {
        decision,
        account_id: account.account_id.clone(),
        account_currency: account.account_currency.clone(),
        rules_version: rules.version.clone(),
        rules_sha256: rules.sha256.clone(),
        rules_status: rules.status.clone(),
        cost_model_version: cost_model.version.clone(),
        cost_model_sha256: cost_model.sha256.clone(),
        gap_profile_version: gap_profile.map(|g| g.version.clone()),
        gap_profile_sha256: gap_profile.map(|g| g.sha256.clone()),
        gap_profile_status: gap_profile.map(|g| g.status.clone()),
        fx_quote_to_account: Some(fx_q2a),
        fx_source: Some(fx_q2a_source),
        lot_size: lot_final,
        lot_by_planned_risk: lot_by_planned,
        lot_by_stressed_risk: lot_by_stressed,
        lot_by_margin_cap: lot_by_margin,
        lot_by_effective_leverage: lot_by_leverage,
        lot_by_exposure_cap: lot_by_exposure,
        planned_risk_budget,
        stressed_risk_budget,
        planned_risk,
        stressed_risk,
        entry_cost_total,
        exit_cost_at_sl_total,
        roundtrip_cost_at_tp_total,
        net_tp,
        net_rr,
        breakeven_winrate,
        margin_required,
        margin_utilization_after_pct,
        exposure: exposure_after,
        reason_codes,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{
        load_cost_model_from_str, load_gap_profile_config_from_str,
        load_tier1_master_rules_from_str, utc_from_text, EntryMode, GapProfileEntry, ListingId,
        MarketContextSnapshot, MarketRegimeState, ResearchCandidate, ResearchDecision,
        ResearchOutput, Symbol, VenueSegment,
    };
    use chrono::NaiveDate;

    const TIER1_RULES_TOML: &str =
        include_str!("../../../config/master_rules.tier1_exploratory_v0_1.toml");
    const FX_COST_TOML: &str = include_str!("../../../config/cost_model.fx_exploratory_v0_1.toml");
    const GAP_PROFILE_TOML: &str =
        include_str!("../../../config/gap_profile.synthetic_test_v0_1.toml");

    fn rules() -> Tier1MasterRules {
        load_tier1_master_rules_from_str(TIER1_RULES_TOML).expect("tier1 rules config must load")
    }

    fn fx_cost_model() -> CostModel {
        load_cost_model_from_str(FX_COST_TOML).expect("fx cost config must load")
    }

    fn gap_profile() -> GapProfileConfig {
        load_gap_profile_config_from_str(GAP_PROFILE_TOML).expect("gap profile config must load")
    }

    fn decision_time() -> DateTime<Utc> {
        utc_from_text("2026-12-20T12:00:00Z").unwrap()
    }

    fn eurusd_spec() -> InstrumentRiskSpec {
        InstrumentRiskSpec {
            canonical_instrument: "EURUSD".to_string(),
            asset_class: MarketClass::Forex,
            base_currency: Some("EUR".to_string()),
            quote_currency: "USD".to_string(),
            contract_size: dec!(100_000),
            tick_size: dec!(0.00001),
            lot_min: dec!(0.01),
            lot_step: dec!(0.01),
            margin_requirement_rate: dec!(0.01),
        }
    }

    fn usd_account(equity: Decimal) -> AccountRiskSnapshot {
        AccountRiskSnapshot {
            account_id: "demo-usd-01".to_string(),
            account_currency: "USD".to_string(),
            equity,
            margin_used: Decimal::ZERO,
            open_positions: vec![],
        }
    }

    fn idr_account(equity_idr: Decimal) -> AccountRiskSnapshot {
        AccountRiskSnapshot {
            account_id: "demo-idr-01".to_string(),
            account_currency: "IDR".to_string(),
            equity: equity_idr,
            margin_used: Decimal::ZERO,
            open_positions: vec![],
        }
    }

    fn usd_idr_quote() -> FxRateQuote {
        FxRateQuote {
            base_currency: "USD".to_string(),
            quote_currency: "IDR".to_string(),
            rate: dec!(16_000),
            as_of_utc: utc_from_text("2026-12-20T11:55:00Z").unwrap(),
            max_age_seconds: 600,
            source: "synthetic_fx_test".to_string(),
        }
    }

    fn eurusd_long_proposal() -> Tier1Proposal {
        Tier1Proposal {
            canonical_instrument: "EURUSD".to_string(),
            direction: Direction::Long,
            entry_worst: dec!(1.1000),
            stop_loss: dec!(1.0970),
            take_profit: Some(dec!(1.1060)),
            exit_kind: ExitKind::TpSl,
            bid: Some(dec!(1.0999)),
            ask: Some(dec!(1.1001)),
            decision_time: decision_time(),
        }
    }

    #[test]
    fn fx_resolution_prefers_most_recent_valid_quote() {
        let older = FxRateQuote {
            rate: dec!(15_000),
            as_of_utc: utc_from_text("2026-12-20T11:51:00Z").unwrap(),
            source: "older_quote".to_string(),
            ..usd_idr_quote()
        };
        let newer = FxRateQuote {
            rate: dec!(16_000),
            as_of_utc: utc_from_text("2026-12-20T11:59:00Z").unwrap(),
            source: "newer_quote".to_string(),
            ..usd_idr_quote()
        };
        let oldest = FxRateQuote {
            rate: dec!(14_000),
            as_of_utc: utc_from_text("2026-12-20T11:50:00Z").unwrap(),
            source: "oldest_quote".to_string(),
            ..usd_idr_quote()
        };
        // Neither "first match wins" nor "last match wins" may pass this ordering.
        let (rate, src) =
            resolve_fx_rate("USD", "IDR", decision_time(), &[older, newer, oldest]).unwrap();
        assert_eq!(rate, dec!(16_000));
        assert_eq!(src, "newer_quote");
    }

    #[test]
    fn quote_currency_exposure_cap_also_limits_size() {
        // USD exposure from an open USDJPY position must limit a new EURUSD trade via its
        // quote currency (USD), not only via its base currency (EUR). Auditor, PR #58.
        let r = rules();
        let cm = fx_cost_model();
        let gp = gap_profile();
        let spec = eurusd_spec();
        let mut acct = usd_account(dec!(10_000));
        acct.open_positions.push(OpenPositionExposure {
            canonical_instrument: "USDJPY".to_string(),
            asset_class: MarketClass::Forex,
            base_currency: Some("USD".to_string()),
            quote_currency: "JPY".to_string(),
            direction: Direction::Long,
            notional_account: dec!(50_000),
        });
        let res = evaluate_tier1_risk_for_unit_test(
            &eurusd_long_proposal(),
            &spec,
            &acct,
            &r,
            &cm,
            Some(&gp),
            &[],
        );
        // USD cap 6.0 x 10,000 = 60,000; remaining 10,000 / 110,000 per lot -> 0.09 lot.
        assert_eq!(res.decision, RiskDecision::Reduce, "{:?}", res.reason_codes);
        assert_eq!(res.lot_size, dec!(0.09));
        assert!(res
            .reason_codes
            .contains(&REASON_REDUCED_BY_EXPOSURE_CAP.to_string()));
    }

    #[test]
    fn eurusd_long_and_short_usd_account_match_hand_calculations() {
        let r = rules();
        let cm = fx_cost_model();
        let gp = gap_profile();
        let spec = eurusd_spec();
        let acct = usd_account(dec!(10_000));

        // Case 1: EURUSD Long, USD $10,000
        let long_prop = eurusd_long_proposal();
        let long_res =
            evaluate_tier1_risk_for_unit_test(&long_prop, &spec, &acct, &r, &cm, Some(&gp), &[]);
        assert_eq!(long_res.decision, RiskDecision::Allow);
        assert_eq!(long_res.rules_version, r.version);
        assert_eq!(long_res.rules_sha256, r.sha256);
        assert_eq!(long_res.rules_status, "exploratory_assumption_od03_open");
        assert_eq!(
            long_res.gap_profile_version.as_deref(),
            Some(gp.version.as_str())
        );
        assert_eq!(
            long_res.gap_profile_sha256.as_deref(),
            Some(gp.sha256.as_str())
        );
        assert_eq!(long_res.lot_size, dec!(0.29));
        assert_eq!(long_res.planned_risk_budget, dec!(100));
        assert_eq!(long_res.stressed_risk_budget, dec!(200));
        assert_eq!(long_res.entry_cost_total, dec!(5.51)); // 19.00 * 0.29
        assert_eq!(long_res.exit_cost_at_sl_total, dec!(5.50565)); // 18.985 * 0.29
        assert_eq!(long_res.planned_risk, dec!(98.01565)); // 337.985 * 0.29
        assert_eq!(long_res.stressed_risk, dec!(156.01275)); // 537.975 * 0.29
        assert_eq!(long_res.net_tp, dec!(162.9713)); // 561.97 * 0.29
        assert_eq!(long_res.net_rr.round_dp(4), dec!(1.6627));
        assert_eq!(
            long_res.breakeven_winrate.unwrap().round_dp(4),
            dec!(0.3756)
        );
        assert_eq!(long_res.margin_required, dec!(319));
        assert_eq!(long_res.margin_utilization_after_pct, dec!(0.0319));
        assert_eq!(long_res.exposure.gross_exposure, dec!(31_900));
        assert_eq!(long_res.exposure.net_exposure, dec!(31_900));
        assert_eq!(long_res.exposure.instrument_exposure, dec!(31_900));
        assert_eq!(long_res.exposure.asset_class_exposure, dec!(31_900));
        assert_eq!(
            long_res.exposure.currency_exposures.get("EUR"),
            Some(&dec!(31_900))
        );
        assert_eq!(
            long_res.exposure.currency_exposures.get("USD"),
            Some(&dec!(31_900))
        );
        assert_eq!(long_res.exposure.effective_leverage, dec!(3.19));

        // Case 2: EURUSD Short, USD $10,000
        let short_prop = Tier1Proposal {
            direction: Direction::Short,
            entry_worst: dec!(1.1000),
            stop_loss: dec!(1.1030),
            take_profit: Some(dec!(1.0940)),
            ..long_prop
        };
        let short_res =
            evaluate_tier1_risk_for_unit_test(&short_prop, &spec, &acct, &r, &cm, Some(&gp), &[]);
        assert_eq!(short_res.decision, RiskDecision::Allow);
        assert_eq!(short_res.lot_size, dec!(0.29));
        assert_eq!(short_res.planned_risk, dec!(98.02435)); // 338.015 * 0.29
        assert_eq!(short_res.stressed_risk, dec!(156.02725)); // 538.025 * 0.29
        assert_eq!(short_res.net_tp, dec!(162.9887)); // 562.03 * 0.29
        assert_eq!(short_res.exposure.gross_exposure, dec!(31_900));
        assert_eq!(short_res.exposure.net_exposure, dec!(-31_900));
    }

    #[test]
    fn eurusd_idr_account_converts_currency_and_matches_usd_sizing() {
        let r = rules();
        let cm = fx_cost_model();
        let gp = gap_profile();
        let spec = eurusd_spec();
        let acct = idr_account(dec!(160_000_000));
        let prop = eurusd_long_proposal();
        let fx = [usd_idr_quote()];

        let res = evaluate_tier1_risk_for_unit_test(&prop, &spec, &acct, &r, &cm, Some(&gp), &fx);
        assert_eq!(res.decision, RiskDecision::Allow);
        assert_eq!(res.fx_quote_to_account, Some(dec!(16_000)));
        assert_eq!(res.fx_source.as_deref(), Some("synthetic_fx_test"));
        assert_eq!(res.lot_size, dec!(0.29));
        assert_eq!(res.planned_risk_budget, dec!(1_600_000));
        assert_eq!(res.planned_risk, dec!(1_568_250.4)); // 98.01565 * 16_000
        assert_eq!(res.stressed_risk, dec!(2_496_204)); // 156.01275 * 16_000
        assert_eq!(res.net_tp, dec!(2_607_540.8)); // 162.9713 * 16_000
        assert_eq!(res.net_rr.round_dp(4), dec!(1.6627));
        assert_eq!(res.margin_required, dec!(5_104_000));
        assert_eq!(res.exposure.gross_exposure, dec!(510_400_000));
        assert_eq!(res.exposure.effective_leverage, dec!(3.19));
    }

    #[test]
    fn reduce_by_margin_cap_and_effective_leverage_and_reject_below_lot_min() {
        let r = rules();
        let cm = fx_cost_model();
        let gp = gap_profile();
        let spec = eurusd_spec();
        let prop = eurusd_long_proposal();

        // REDUCE by margin cap (30% of $10,000 = $3,000; used = $2,890 -> remaining $110 -> 0.10 lot)
        let mut margin_acct = usd_account(dec!(10_000));
        margin_acct.margin_used = dec!(2_890);
        let margin_res =
            evaluate_tier1_risk_for_unit_test(&prop, &spec, &margin_acct, &r, &cm, Some(&gp), &[]);
        assert_eq!(margin_res.decision, RiskDecision::Reduce);
        assert_eq!(margin_res.lot_size, dec!(0.10));
        assert_eq!(margin_res.margin_required, dec!(110));
        assert_eq!(margin_res.margin_utilization_after_pct, dec!(0.30));
        assert!(margin_res
            .reason_codes
            .contains(&REASON_REDUCED_BY_MARGIN_CAP.to_string()));

        // REDUCE by effective leverage cap (10x of $10,000 = $100,000; open $89,000 -> remaining $11,000 -> 0.10 lot)
        let mut lev_acct = usd_account(dec!(10_000));
        lev_acct.open_positions.push(OpenPositionExposure {
            canonical_instrument: "GBPUSD".to_string(),
            asset_class: MarketClass::Forex,
            base_currency: Some("GBP".to_string()),
            quote_currency: "USD".to_string(),
            direction: Direction::Long,
            notional_account: dec!(89_000),
        });
        // Raise currency cap locally to isolate effective leverage cap (open USD = 89k > 60k currency cap otherwise)
        let mut lev_rules = r.clone();
        lev_rules.max_currency_exposure_pct = dec!(10.0);
        let lev_res = evaluate_tier1_risk_for_unit_test(
            &prop,
            &spec,
            &lev_acct,
            &lev_rules,
            &cm,
            Some(&gp),
            &[],
        );
        assert_eq!(lev_res.decision, RiskDecision::Reduce);
        assert_eq!(lev_res.lot_size, dec!(0.10));
        assert_eq!(lev_res.exposure.gross_exposure, dec!(100_000));
        assert_eq!(lev_res.exposure.effective_leverage, dec!(10));
        assert!(lev_res
            .reason_codes
            .contains(&REASON_REDUCED_BY_EFFECTIVE_LEVERAGE.to_string()));

        // REJECT due to < lot_min ($100 account -> budget $1.00 < 0.01 lot risk $3.38)
        let tiny_acct = usd_account(dec!(100));
        let tiny_res =
            evaluate_tier1_risk_for_unit_test(&prop, &spec, &tiny_acct, &r, &cm, Some(&gp), &[]);
        assert_eq!(tiny_res.decision, RiskDecision::Reject);
        assert_eq!(tiny_res.lot_size, Decimal::ZERO);
        assert!(tiny_res
            .reason_codes
            .contains(&REASON_BELOW_LOT_MIN_PLANNED_RISK.to_string()));
    }

    #[test]
    fn net_rr_below_minimum_rejects_even_when_reduced_and_preserves_research_signal() {
        let r = rules();
        let cm = fx_cost_model();
        let gp = gap_profile();
        let spec = eurusd_spec();
        let mut acct = usd_account(dec!(10_000));
        acct.margin_used = dec!(2_890); // Would reduce lot from 0.29 to 0.10

        // TP 45 pips -> net RR ~1.2189 < 1.50
        let mut prop = eurusd_long_proposal();
        prop.take_profit = Some(dec!(1.1045));

        let research = ResearchOutput {
            signal_id: "sig-eurusd-01".to_string(),
            decision_time: decision_time(),
            listing_id: ListingId::new("exness:FX:EURUSD:STD").unwrap(),
            symbol: Symbol::new("EURUSD").unwrap(),
            isin: None,
            segment: VenueSegment::new("STD").unwrap(),
            decision_date: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            engine_version: "test".to_string(),
            pattern_id: "TEST".to_string(),
            pattern_version: "1".to_string(),
            profile_version: "fx-v0.1".to_string(),
            research_decision: ResearchDecision::SignalCandidate,
            abstain_reason: None,
            candidate: Some(ResearchCandidate {
                direction: Direction::Long,
                entry_mode: EntryMode::WaitLimitLevel,
                entry_price: prop.entry_worst,
                entry_zone_low: prop.entry_worst,
                entry_zone_high: prop.entry_worst,
                stop_loss: prop.stop_loss,
                take_profit_gross: dec!(1.1045),
                invalidation_condition: "close < SL".to_string(),
                expiry_bars: 5,
                valid_until: NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(),
            }),
            supporting_evidence: vec![],
            opposing_evidence: vec![],
            market_context: MarketContextSnapshot {
                trade_date: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
                decision_time: decision_time(),
                ihsg_close: None,
                ihsg_sma: None,
                ihsg_regime: MarketRegimeState::InsufficientData,
                top_movers_derived: vec![],
                context_note: "test".to_string(),
            },
        };

        let res = evaluate_tier1_risk_for_unit_test(&prop, &spec, &acct, &r, &cm, Some(&gp), &[]);
        assert_eq!(res.decision, RiskDecision::Reject);
        assert_eq!(res.lot_size, Decimal::ZERO);
        assert!(res.net_rr < r.min_net_rr);
        assert!(res
            .reason_codes
            .contains(&REASON_NET_RR_BELOW_MINIMUM.to_string()));
        // Research signal remains untouched (FR-RISK-05).
        assert_eq!(
            research.research_decision,
            ResearchDecision::SignalCandidate
        );
        assert_eq!(research.candidate.as_ref().unwrap().stop_loss, dec!(1.0970));
    }

    #[test]
    fn wide_sl_rejects_without_tightening_sl() {
        let r = rules();
        let cm = fx_cost_model();
        let gp = gap_profile();
        let spec = eurusd_spec();
        let acct = usd_account(dec!(10_000));
        let mut prop = eurusd_long_proposal();
        prop.stop_loss = dec!(0.9900); // 1100 pips -> 0.01 lot risk > $100 budget
        prop.take_profit = Some(dec!(1.3200));

        let original_sl = prop.stop_loss;
        let res = evaluate_tier1_risk_for_unit_test(&prop, &spec, &acct, &r, &cm, Some(&gp), &[]);
        assert_eq!(res.decision, RiskDecision::Reject);
        assert_eq!(res.lot_size, Decimal::ZERO);
        assert_eq!(prop.stop_loss, original_sl);
        assert!(res
            .reason_codes
            .contains(&REASON_BELOW_LOT_MIN_PLANNED_RISK.to_string()));
    }

    #[test]
    fn fail_closed_on_missing_or_expired_gap_profile_missing_fx_and_signal_reversal() {
        let r = rules();
        let cm = fx_cost_model();
        let gp = gap_profile();
        let spec = eurusd_spec();
        let usd = usd_account(dec!(10_000));
        let prop = eurusd_long_proposal();

        // Missing gap profile -> REJECT gap_profile_unavailable
        let no_gap = evaluate_tier1_risk_for_unit_test(&prop, &spec, &usd, &r, &cm, None, &[]);
        assert_eq!(no_gap.decision, RiskDecision::Reject);
        assert_eq!(no_gap.reason_codes, vec![REASON_GAP_PROFILE_UNAVAILABLE]);

        // Expired gap profile -> REJECT gap_profile_unavailable
        let mut future_prop = prop.clone();
        future_prop.decision_time = utc_from_text("2027-06-01T00:00:00Z").unwrap();
        let exp_gap =
            evaluate_tier1_risk_for_unit_test(&future_prop, &spec, &usd, &r, &cm, Some(&gp), &[]);
        assert_eq!(exp_gap.decision, RiskDecision::Reject);
        assert_eq!(exp_gap.reason_codes, vec![REASON_GAP_PROFILE_UNAVAILABLE]);

        // Missing FX rate for IDR account -> REJECT fx_conversion_unavailable
        let idr = idr_account(dec!(160_000_000));
        let no_fx = evaluate_tier1_risk_for_unit_test(&prop, &spec, &idr, &r, &cm, Some(&gp), &[]);
        assert_eq!(no_fx.decision, RiskDecision::Reject);
        assert_eq!(no_fx.reason_codes, vec![REASON_FX_CONVERSION_UNAVAILABLE]);

        // Stale FX rate for IDR account -> REJECT fx_conversion_unavailable
        let mut stale_fx = usd_idr_quote();
        stale_fx.as_of_utc = utc_from_text("2026-12-20T10:00:00Z").unwrap(); // 2h old > 600s
        let stale_res =
            evaluate_tier1_risk_for_unit_test(&prop, &spec, &idr, &r, &cm, Some(&gp), &[stale_fx]);
        assert_eq!(stale_res.decision, RiskDecision::Reject);
        assert_eq!(
            stale_res.reason_codes,
            vec![REASON_FX_CONVERSION_UNAVAILABLE]
        );

        // Signal reversal without TP -> REJECT od21_substitute_check_undecided
        let mut rev_prop = prop.clone();
        rev_prop.exit_kind = ExitKind::SignalReversal;
        rev_prop.take_profit = None;
        let rev_res =
            evaluate_tier1_risk_for_unit_test(&rev_prop, &spec, &usd, &r, &cm, Some(&gp), &[]);
        assert_eq!(rev_res.decision, RiskDecision::Reject);
        assert_eq!(rev_res.reason_codes, vec![REASON_OD21_SUBSTITUTE_UNDECIDED]);
    }

    #[test]
    fn stressed_risk_tighter_than_planned_reduces_lot_size() {
        let r = rules();
        let cm = fx_cost_model();
        let spec = eurusd_spec();
        let acct = usd_account(dec!(10_000));

        // Synthetic gap G = 0.0040 (40 pips) with tight SL = 10 pips (1.0990), TP = 30 pips (1.1030)
        // planned_risk_per_lot = 137.995 -> lot_planned = 0.72
        // stressed_risk_per_lot = 537.975 -> lot_stressed = floor(200 / 537.975, 0.01) = 0.37 (< 0.45 inst cap & < 0.72 planned)
        let mut gp = gap_profile();
        gp.instruments = vec![GapProfileEntry {
            canonical_instrument: "EURUSD".to_string(),
            gap_price: dec!(0.0040),
            methodology: "synthetic_test_only".to_string(),
        }];

        let prop = Tier1Proposal {
            canonical_instrument: "EURUSD".to_string(),
            direction: Direction::Long,
            entry_worst: dec!(1.1000),
            stop_loss: dec!(1.0990),
            take_profit: Some(dec!(1.1030)),
            exit_kind: ExitKind::TpSl,
            bid: Some(dec!(1.0999)),
            ask: Some(dec!(1.1001)),
            decision_time: decision_time(),
        };

        let res = evaluate_tier1_risk_for_unit_test(&prop, &spec, &acct, &r, &cm, Some(&gp), &[]);
        assert_eq!(res.decision, RiskDecision::Reduce);
        assert_eq!(res.lot_by_planned_risk, dec!(0.72));
        assert_eq!(res.lot_by_stressed_risk, dec!(0.37));
        assert_eq!(res.lot_size, dec!(0.37));
        assert!(res.stressed_risk <= res.stressed_risk_budget);
        assert!(res.planned_risk <= res.planned_risk_budget);
        assert!(res
            .reason_codes
            .contains(&REASON_REDUCED_BY_STRESSED_RISK.to_string()));
    }

    #[test]
    fn property_lot_times_planned_and_stressed_risk_never_exceeds_budget() {
        let r = rules();
        let cm = fx_cost_model();
        let spec = eurusd_spec();
        let mut state: u64 = 0xA16E_5B04_A000_0001;
        let mut next_u64 = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        let mut accepted_count = 0usize;
        for _ in 0..500 {
            let equity = Decimal::from(1_000 + (next_u64() % 99_000));
            let sl_pips = Decimal::from(5 + (next_u64() % 120));
            let tp_pips = sl_pips * Decimal::from(2 + (next_u64() % 4));
            let gap_pips = Decimal::from(5 + (next_u64() % 80));
            let dir = if next_u64() % 2 == 0 {
                Direction::Long
            } else {
                Direction::Short
            };
            let entry = dec!(1.1000);
            let pip = dec!(0.0001);
            let (sl, tp) = match dir {
                Direction::Long => (entry - sl_pips * pip, entry + tp_pips * pip),
                Direction::Short => (entry + sl_pips * pip, entry - tp_pips * pip),
            };
            let margin_used = equity * Decimal::from(next_u64() % 35) / dec!(100);
            let mut acct = usd_account(equity);
            acct.margin_used = margin_used;

            let mut gp = gap_profile();
            gp.instruments = vec![GapProfileEntry {
                canonical_instrument: "EURUSD".to_string(),
                gap_price: gap_pips * pip,
                methodology: "synthetic_test_only".to_string(),
            }];

            let prop = Tier1Proposal {
                canonical_instrument: "EURUSD".to_string(),
                direction: dir,
                entry_worst: entry,
                stop_loss: sl,
                take_profit: Some(tp),
                exit_kind: ExitKind::TpSl,
                bid: Some(dec!(1.0999)),
                ask: Some(dec!(1.1001)),
                decision_time: decision_time(),
            };

            let res =
                evaluate_tier1_risk_for_unit_test(&prop, &spec, &acct, &r, &cm, Some(&gp), &[]);
            if matches!(res.decision, RiskDecision::Allow | RiskDecision::Reduce) {
                accepted_count += 1;
                assert!(res.lot_size >= spec.lot_min);
                assert_eq!((res.lot_size / spec.lot_step).fract(), Decimal::ZERO);
                assert!(
                    res.planned_risk <= res.planned_risk_budget,
                    "planned_risk {} > budget {}",
                    res.planned_risk,
                    res.planned_risk_budget
                );
                assert!(
                    res.stressed_risk <= res.stressed_risk_budget,
                    "stressed_risk {} > stressed_budget {}",
                    res.stressed_risk,
                    res.stressed_risk_budget
                );
                assert!(
                    acct.margin_used + res.margin_required
                        <= acct.equity * r.max_margin_utilization_pct
                );
                assert!(res.exposure.effective_leverage <= r.max_effective_leverage);
                assert!(res.net_rr >= r.min_net_rr);
                if res.decision == RiskDecision::Allow {
                    assert_eq!(res.lot_size, res.lot_by_planned_risk);
                } else {
                    assert!(res.lot_size < res.lot_by_planned_risk);
                }
            }
        }
        assert!(
            accepted_count > 100,
            "property test must cover substantial Allow/Reduce space, got {accepted_count}"
        );
    }
}
