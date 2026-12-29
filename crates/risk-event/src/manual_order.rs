//! Manual-order risk assessment (`FR-BOT-29`, K-21, K-23, ADR-039).
//!
//! One pure, deterministic function: it takes a manual-order ticket and the account/market
//! state and returns either a rejection with reasons or an allowed order with the complete
//! list of warnings the user must see. Violations of risk limits warn; unsafe states reject.
//! User volume is never rounded, reduced, or changed. Calculations reuse the existing Risk
//! Engine functions on the user's lot (no formula is copied). Costs and rules are the
//! exploratory configuration and the result carries their status.

use std::collections::BTreeMap;

use aiges_domain::config::{
    GapProfileAccessMode, GapProfileConfigV2, Tier1MasterRulesV2, CONFIG_STATUS_EXPLORATORY_OD03,
};
use aiges_domain::{
    CostModel, Decimal, Direction, EventDecision, ExitKind, FxRateQuote, MarketClass, VenueCalendar,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::portfolio::{
    cluster_keys_for, compute_proposal_at_lot, compute_proposal_per_lot, cost_model_for,
    evaluate_daily_loss, evaluate_open_position, is_fresh, margin_for_notional,
    proposal_notional_per_lot, select_effective_gap, AccountPortfolioSnapshot, CostModels,
    DailyLossStatus, DailyStopState, OpenPositionRisk, PositionRiskBreakdown,
    REASON_COST_MODEL_UNAVAILABLE, REASON_INVALID_OPEN_POSITION_INPUTS,
    REASON_OPEN_POSITION_SL_MISSING,
};
use crate::tier1::{
    floor_lot_to_step, resolve_fx_rate, AccountRiskSnapshot, ExposureBreakdown, InstrumentRiskSpec,
    OpenPositionExposure, Tier1Proposal, REASON_FX_CONVERSION_UNAVAILABLE,
};

const VERDICT_DOMAIN: &str = "aiges.manual_order.verdict.v1";
const WARNINGS_DOMAIN: &str = "aiges.manual_order.warnings.v1";

/// Explicit three-state condition. `Unknown` is treated as unhealthy (fail-closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionState {
    Healthy,
    Unhealthy,
    Unknown,
}

impl ConditionState {
    pub fn is_healthy(self) -> bool {
        matches!(self, Self::Healthy)
    }

    pub fn is_blocking(self) -> bool {
        !self.is_healthy()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Unhealthy => "unhealthy",
            Self::Unknown => "unknown",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Healthy => "sehat",
            Self::Unhealthy => "tidak sehat",
            Self::Unknown => "tidak diketahui (dianggap tidak sehat)",
        }
    }
}

/// Every `FR-BOT-29` b condition as an explicit three-state value. The two technical
/// blockers that also block closing/tightening are `provider_connected` and
/// `order_status_known`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderConditions {
    pub kill_switch: ConditionState,
    pub equity_valid: ConditionState,
    pub exposure_valid: ConditionState,
    pub price_fresh: ConditionState,
    pub provider_healthy: ConditionState,
    pub provider_connected: ConditionState,
    pub reconciliation_ok: ConditionState,
    pub bridge_heartbeat: ConditionState,
    pub license_allows_entry: ConditionState,
    pub order_status_known: ConditionState,
}

impl OrderConditions {
    pub fn all_healthy() -> Self {
        Self {
            kill_switch: ConditionState::Healthy,
            equity_valid: ConditionState::Healthy,
            exposure_valid: ConditionState::Healthy,
            price_fresh: ConditionState::Healthy,
            provider_healthy: ConditionState::Healthy,
            provider_connected: ConditionState::Healthy,
            reconciliation_ok: ConditionState::Healthy,
            bridge_heartbeat: ConditionState::Healthy,
            license_allows_entry: ConditionState::Healthy,
            order_status_known: ConditionState::Healthy,
        }
    }

    fn entry_failures(&self) -> Vec<(RejectionCode, &'static str, ConditionState)> {
        let mut out = Vec::new();
        let mut check = |code: RejectionCode, name: &'static str, state: ConditionState| {
            if state.is_blocking() {
                out.push((code, name, state));
            }
        };
        check(RejectionCode::KillSwitch, "kill switch", self.kill_switch);
        check(RejectionCode::EquityInvalid, "equity", self.equity_valid);
        check(
            RejectionCode::ExposureInvalid,
            "exposure",
            self.exposure_valid,
        );
        check(RejectionCode::PriceStale, "data harga", self.price_fresh);
        check(
            RejectionCode::ProviderUnhealthy,
            "provider",
            self.provider_healthy,
        );
        check(
            RejectionCode::ProviderDisconnected,
            "koneksi provider",
            self.provider_connected,
        );
        check(
            RejectionCode::ReconciliationMismatch,
            "rekonsiliasi",
            self.reconciliation_ok,
        );
        check(
            RejectionCode::BridgeHeartbeatMissing,
            "heartbeat bridge",
            self.bridge_heartbeat,
        );
        check(
            RejectionCode::LicenseStopsEntry,
            "lisensi",
            self.license_allows_entry,
        );
        check(
            RejectionCode::OrderStatusUnknown,
            "status order sebelumnya",
            self.order_status_known,
        );
        out
    }

    fn technical_failures(&self) -> Vec<(RejectionCode, &'static str, ConditionState)> {
        let mut out = Vec::new();
        if self.provider_connected.is_blocking() {
            out.push((
                RejectionCode::ProviderDisconnected,
                "koneksi provider",
                self.provider_connected,
            ));
        }
        if self.order_status_known.is_blocking() {
            out.push((
                RejectionCode::OrderStatusUnknown,
                "status order sebelumnya",
                self.order_status_known,
            ));
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectionCode {
    KillSwitch,
    EquityInvalid,
    ExposureInvalid,
    PriceStale,
    ProviderUnhealthy,
    ProviderDisconnected,
    ReconciliationMismatch,
    BridgeHeartbeatMissing,
    LicenseStopsEntry,
    OrderStatusUnknown,
    InvalidParameter,
    MarginInsufficient,
    MarginUnknown,
    PositionNotFound,
}

impl RejectionCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KillSwitch => "kill_switch",
            Self::EquityInvalid => "equity_invalid",
            Self::ExposureInvalid => "exposure_invalid",
            Self::PriceStale => "price_stale",
            Self::ProviderUnhealthy => "provider_unhealthy",
            Self::ProviderDisconnected => "provider_disconnected",
            Self::ReconciliationMismatch => "reconciliation_mismatch",
            Self::BridgeHeartbeatMissing => "bridge_heartbeat_missing",
            Self::LicenseStopsEntry => "license_stops_entry",
            Self::OrderStatusUnknown => "order_status_unknown",
            Self::InvalidParameter => "invalid_parameter",
            Self::MarginInsufficient => "margin_insufficient",
            Self::MarginUnknown => "margin_unknown",
            Self::PositionNotFound => "position_not_found",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitCode {
    PositionRisk,
    AggregateRisk,
    StressedRisk,
    AggregateStress,
    ClusterExposure,
    Margin,
    Leverage,
    GrossExposure,
    InstrumentExposure,
    CurrencyExposure,
    AssetClassExposure,
    NetRr,
    DailySoftStop,
    DailyHardStop,
    EventLockout,
    SlWidened,
    SlRemoved,
    OpenPositionSlMissing,
}

impl LimitCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PositionRisk => "position_risk",
            Self::AggregateRisk => "aggregate_risk",
            Self::StressedRisk => "stressed_risk",
            Self::AggregateStress => "aggregate_stress",
            Self::ClusterExposure => "cluster_exposure",
            Self::Margin => "margin",
            Self::Leverage => "leverage",
            Self::GrossExposure => "gross_exposure",
            Self::InstrumentExposure => "instrument_exposure",
            Self::CurrencyExposure => "currency_exposure",
            Self::AssetClassExposure => "asset_class_exposure",
            Self::NetRr => "net_rr",
            Self::DailySoftStop => "daily_soft_stop",
            Self::DailyHardStop => "daily_hard_stop",
            Self::EventLockout => "event_lockout",
            Self::SlWidened => "sl_widened",
            Self::SlRemoved => "sl_removed",
            Self::OpenPositionSlMissing => "open_position_sl_missing",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::PositionRisk => "risiko per posisi",
            Self::AggregateRisk => "risiko gabungan",
            Self::StressedRisk => "stres per posisi",
            Self::AggregateStress => "stres gabungan",
            Self::ClusterExposure => "batas cluster",
            Self::Margin => "margin",
            Self::Leverage => "leverage",
            Self::GrossExposure => "exposure bruto",
            Self::InstrumentExposure => "exposure instrumen",
            Self::CurrencyExposure => "exposure mata uang",
            Self::AssetClassExposure => "exposure kelas aset",
            Self::NetRr => "net RR",
            Self::DailySoftStop => "soft stop harian",
            Self::DailyHardStop => "hard stop harian",
            Self::EventLockout => "LOCKOUT",
            Self::SlWidened => "melebarkan SL",
            Self::SlRemoved => "menghapus SL",
            Self::OpenPositionSlMissing => "SL posisi terbuka",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningKind {
    Breached,
    CannotCompute,
}

impl WarningKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Breached => "breached",
            Self::CannotCompute => "cannot_compute",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualOrderWarning {
    pub limit: LimitCode,
    pub kind: WarningKind,
    pub current_value: Option<Decimal>,
    pub limit_value: Option<Decimal>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualOrderRejection {
    pub code: RejectionCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ManualOrderKind {
    Open {
        canonical_instrument: String,
        direction: Direction,
        volume_lots: Decimal,
        entry_worst: Decimal,
        stop_loss: Decimal,
        take_profit: Option<Decimal>,
    },
    Add {
        position_id: String,
        canonical_instrument: String,
        direction: Direction,
        volume_lots: Decimal,
        entry_worst: Decimal,
        stop_loss: Decimal,
        take_profit: Option<Decimal>,
    },
    CloseFull {
        position_id: String,
    },
    ClosePartial {
        position_id: String,
        volume_lots: Decimal,
    },
    ChangeStopLoss {
        position_id: String,
        new_stop_loss: Option<Decimal>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualOrderTicket {
    pub kind: ManualOrderKind,
    pub decision_time: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualPosition {
    pub position_id: String,
    pub risk: OpenPositionRisk,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualAccountState {
    pub account_id: String,
    pub account_currency: String,
    pub equity_now: Decimal,
    pub equity_day_start: Decimal,
    pub margin_used: Decimal,
    pub open_positions: Vec<ManualPosition>,
    pub as_of_utc: DateTime<Utc>,
    pub max_age_seconds: i64,
    pub trading_day: NaiveDate,
    pub daily_stop: DailyStopState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualQuote {
    pub canonical_instrument: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub as_of_utc: DateTime<Utc>,
    pub max_age_seconds: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NearestEvent {
    pub label: String,
    pub at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventContext {
    pub decision: EventDecision,
    pub nearest_event: Option<NearestEvent>,
}

#[derive(Debug, Clone)]
pub struct ManualMarketContext {
    pub instrument_spec: InstrumentRiskSpec,
    pub quote: Option<ManualQuote>,
    pub rules: Tier1MasterRulesV2,
    pub cost_models: CostModels,
    pub gap_profiles: Vec<GapProfileConfigV2>,
    pub calendars: Vec<VenueCalendar>,
    pub fx_rates: Vec<FxRateQuote>,
    pub conditions: OrderConditions,
    pub event: EventContext,
    pub mode: GapProfileAccessMode,
    pub max_holding_horizon_seconds: i64,
    pub venue_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManualOrderDecision {
    Allowed,
    Rejected,
}

impl ManualOrderDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualOrderAssessment {
    pub decision: ManualOrderDecision,
    pub rejections: Vec<ManualOrderRejection>,
    pub warnings: Vec<ManualOrderWarning>,
    pub planned_risk: Option<Decimal>,
    pub stressed_risk: Option<Decimal>,
    pub margin_required: Option<Decimal>,
    pub margin_utilization_after_pct: Option<Decimal>,
    pub exposure: Option<ExposureBreakdown>,
    pub net_rr: Option<Decimal>,
    pub sl_loss_money: Option<Decimal>,
    pub sl_loss_pct_equity: Option<Decimal>,
    pub nearest_event: Option<NearestEvent>,
    pub rules_version: String,
    pub rules_sha256: String,
    pub rules_status: String,
    pub cost_model_version: Option<String>,
    pub cost_model_sha256: Option<String>,
    pub cost_model_status: String,
    pub verdict_hash_sha256: String,
    pub warnings_hash_sha256: String,
}

impl ManualOrderAssessment {
    pub fn is_allowed(&self) -> bool {
        self.decision == ManualOrderDecision::Allowed
    }

    pub fn warning(&self, limit: LimitCode, kind: WarningKind) -> Option<&ManualOrderWarning> {
        self.warnings
            .iter()
            .find(|w| w.limit == limit && w.kind == kind)
    }

    pub fn has_rejection(&self, code: RejectionCode) -> bool {
        self.rejections.iter().any(|r| r.code == code)
    }
}

fn dec_text(value: Decimal) -> String {
    value.normalize().to_string()
}

fn opt_dec_text(value: Option<Decimal>) -> String {
    value.map(dec_text).unwrap_or_else(|| "-".to_string())
}

fn warning_sort_key(w: &ManualOrderWarning) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        w.limit.as_str(),
        w.kind.as_str(),
        opt_dec_text(w.current_value),
        opt_dec_text(w.limit_value),
        w.message
    )
}

fn rejection_sort_key(r: &ManualOrderRejection) -> String {
    format!("{}|{}", r.code.as_str(), r.message)
}

fn push_rejection(
    rejections: &mut Vec<ManualOrderRejection>,
    code: RejectionCode,
    message: String,
) {
    if !rejections
        .iter()
        .any(|r| r.code == code && r.message == message)
    {
        rejections.push(ManualOrderRejection { code, message });
    }
}

fn push_condition_failures(
    rejections: &mut Vec<ManualOrderRejection>,
    failures: Vec<(RejectionCode, &'static str, ConditionState)>,
) {
    for (code, name, state) in failures {
        push_rejection(
            rejections,
            code,
            format!("ditolak: {name} {}", state.description()),
        );
    }
}

fn push_uncomputable(
    uncomputable: &mut Vec<(LimitCode, String)>,
    limit: LimitCode,
    detail: impl Into<String>,
) {
    let detail = detail.into();
    if !uncomputable.iter().any(|(l, _)| *l == limit) {
        uncomputable.push((limit, detail));
    }
}

fn is_uncomputable(uncomputable: &[(LimitCode, String)], limit: LimitCode) -> bool {
    uncomputable.iter().any(|(l, _)| *l == limit)
}

fn push_breach(
    warnings: &mut Vec<ManualOrderWarning>,
    uncomputable: &[(LimitCode, String)],
    limit: LimitCode,
    current: Decimal,
    threshold: Decimal,
) {
    if is_uncomputable(uncomputable, limit) {
        return;
    }
    if current > threshold {
        warnings.push(ManualOrderWarning {
            limit,
            kind: WarningKind::Breached,
            current_value: Some(current),
            limit_value: Some(threshold),
            message: format!(
                "{}: nilai sekarang {} melewati batas {}",
                limit.label(),
                dec_text(current),
                dec_text(threshold)
            ),
        });
    }
}

fn validate_spec(spec: &InstrumentRiskSpec, instrument: &str) -> Result<(), String> {
    if !spec.canonical_instrument.eq_ignore_ascii_case(instrument) {
        return Err(format!(
            "instrumen {} tidak cocok dengan spec {}",
            instrument, spec.canonical_instrument
        ));
    }
    if spec.contract_size <= Decimal::ZERO
        || spec.lot_min <= Decimal::ZERO
        || spec.lot_step <= Decimal::ZERO
        || spec.margin_requirement_rate <= Decimal::ZERO
        || spec.tick_size <= Decimal::ZERO
    {
        return Err("spec instrumen memiliki kontrak/lot/margin/tick tidak positif".to_string());
    }
    if spec.asset_class == MarketClass::Forex
        && spec
            .base_currency
            .as_deref()
            .is_none_or(|b| b.trim().is_empty())
    {
        return Err("spec forex tanpa base currency".to_string());
    }
    Ok(())
}

fn validate_lot_size(volume: Decimal, spec: &InstrumentRiskSpec) -> Result<(), String> {
    if volume <= Decimal::ZERO {
        return Err(format!("volume lot {volume} harus positif"));
    }
    if volume < spec.lot_min {
        return Err(format!(
            "volume lot {volume} di bawah lot_min {}",
            spec.lot_min
        ));
    }
    if floor_lot_to_step(volume, spec.lot_step) != Some(volume) {
        return Err(format!(
            "volume lot {volume} tidak sesuai lot_step {} (tidak dibulatkan)",
            spec.lot_step
        ));
    }
    Ok(())
}

fn validate_price_on_tick(price: Decimal, tick_size: Decimal, label: &str) -> Result<(), String> {
    if tick_size <= Decimal::ZERO {
        return Err("tick_size tidak positif".to_string());
    }
    if price % tick_size != Decimal::ZERO {
        return Err(format!(
            "harga {label} {price} bukan kelipatan tick {tick_size}"
        ));
    }
    Ok(())
}

fn quote_is_usable(quote: &ManualQuote, decision_time: DateTime<Utc>) -> bool {
    if quote.bid <= Decimal::ZERO || quote.ask < quote.bid {
        return false;
    }
    if quote.as_of_utc > decision_time {
        return false;
    }
    let age = (decision_time - quote.as_of_utc).num_seconds();
    age >= 0 && age <= quote.max_age_seconds
}

struct OpenAggregate {
    forward_total: Decimal,
    stressed_total: Decimal,
    cluster_open: BTreeMap<String, Decimal>,
    breakdowns: Vec<PositionRiskBreakdown>,
    invalid_inputs: bool,
    cost_model_missing: bool,
    fx_missing: bool,
    profile_missing: bool,
    sl_missing: bool,
    evaluation_error: Option<String>,
}

fn aggregate_open_positions(
    positions: &[&ManualPosition],
    account_currency: &str,
    decision_time: DateTime<Utc>,
    rules: &Tier1MasterRulesV2,
    market: &ManualMarketContext,
) -> OpenAggregate {
    let mut out = OpenAggregate {
        forward_total: Decimal::ZERO,
        stressed_total: Decimal::ZERO,
        cluster_open: BTreeMap::new(),
        breakdowns: Vec::new(),
        invalid_inputs: false,
        cost_model_missing: false,
        fx_missing: false,
        profile_missing: false,
        sl_missing: false,
        evaluation_error: None,
    };
    for position in positions {
        let bd = match evaluate_open_position(
            &position.risk,
            account_currency,
            decision_time,
            rules,
            &market.cost_models,
            &market.gap_profiles,
            &market.calendars,
            &market.fx_rates,
            market.mode,
        ) {
            Ok(bd) => bd,
            Err(err) => {
                out.evaluation_error = Some(err);
                continue;
            }
        };
        let has = |code: &str| bd.reason_codes.iter().any(|c| c == code);
        out.fx_missing |= has(REASON_FX_CONVERSION_UNAVAILABLE);
        out.cost_model_missing |= has(REASON_COST_MODEL_UNAVAILABLE);
        out.invalid_inputs |= has(REASON_INVALID_OPEN_POSITION_INPUTS);
        if (bd.effective_gap.is_none() && !bd.sl_missing)
            || (bd.sl_missing && bd.gap_profile_version.is_none())
        {
            out.profile_missing = true;
        }
        out.sl_missing |= has(REASON_OPEN_POSITION_SL_MISSING);
        out.forward_total += bd.forward_exposure;
        out.stressed_total += bd.stressed_exposure;
        if bd.notional_now > Decimal::ZERO {
            for key in cluster_keys_for(
                position.risk.asset_class,
                position.risk.base_currency.as_deref(),
                &position.risk.quote_currency,
            ) {
                *out.cluster_open.entry(key).or_insert(Decimal::ZERO) += bd.notional_now;
            }
        }
        out.breakdowns.push(bd);
    }
    out
}

fn push_open_aggregate_warnings(
    open_aggregate: &OpenAggregate,
    uncomputable: &mut Vec<(LimitCode, String)>,
    warnings: &mut Vec<ManualOrderWarning>,
) {
    if open_aggregate.evaluation_error.is_some() {
        let detail = open_aggregate.evaluation_error.clone().unwrap_or_default();
        for limit in [
            LimitCode::AggregateRisk,
            LimitCode::AggregateStress,
            LimitCode::GrossExposure,
            LimitCode::InstrumentExposure,
            LimitCode::CurrencyExposure,
            LimitCode::AssetClassExposure,
            LimitCode::Leverage,
        ] {
            push_uncomputable(
                uncomputable,
                limit,
                format!("posisi terbuka tidak dapat dinilai: {detail}"),
            );
        }
    }
    if open_aggregate.invalid_inputs
        || open_aggregate.cost_model_missing
        || open_aggregate.fx_missing
    {
        for limit in [
            LimitCode::AggregateRisk,
            LimitCode::AggregateStress,
            LimitCode::GrossExposure,
            LimitCode::InstrumentExposure,
            LimitCode::CurrencyExposure,
            LimitCode::AssetClassExposure,
            LimitCode::Leverage,
            LimitCode::ClusterExposure,
        ] {
            push_uncomputable(
                uncomputable,
                limit,
                "posisi terbuka memiliki input/biaya/kurs yang tidak valid",
            );
        }
    }
    if open_aggregate.profile_missing {
        push_uncomputable(
            uncomputable,
            LimitCode::AggregateStress,
            "profil gap posisi terbuka tidak tersedia atau kedaluwarsa",
        );
    }
    if open_aggregate.sl_missing {
        warnings.push(ManualOrderWarning {
            limit: LimitCode::OpenPositionSlMissing,
            kind: WarningKind::Breached,
            current_value: None,
            limit_value: None,
            message: "SL posisi terbuka tidak terkonfirmasi; exposure memakai faktor stres"
                .to_string(),
        });
    }
}

fn build_account_snapshot(
    account: &ManualAccountState,
    positions: &[&ManualPosition],
) -> AccountPortfolioSnapshot {
    AccountPortfolioSnapshot {
        account_id: account.account_id.clone(),
        account_currency: account.account_currency.clone(),
        equity_now: account.equity_now,
        equity_day_start: account.equity_day_start,
        margin_used: account.margin_used,
        open_positions: positions.iter().map(|p| p.risk.clone()).collect(),
        as_of_utc: account.as_of_utc,
        max_age_seconds: account.max_age_seconds,
    }
}

fn build_b04a_account(
    account: &ManualAccountState,
    positions: &[&ManualPosition],
    breakdowns: &[PositionRiskBreakdown],
) -> AccountRiskSnapshot {
    AccountRiskSnapshot {
        account_id: account.account_id.clone(),
        account_currency: account.account_currency.clone(),
        equity: account.equity_now,
        margin_used: account.margin_used,
        open_positions: positions
            .iter()
            .zip(breakdowns.iter())
            .map(|(pos, bd)| OpenPositionExposure {
                canonical_instrument: pos.risk.canonical_instrument.clone(),
                asset_class: pos.risk.asset_class,
                base_currency: pos.risk.base_currency.clone(),
                quote_currency: pos.risk.quote_currency.clone(),
                direction: pos.risk.direction,
                notional_account: bd.notional_now,
            })
            .collect(),
    }
}

fn sorted_positions(account: &ManualAccountState) -> Vec<&ManualPosition> {
    let mut positions: Vec<&ManualPosition> = account.open_positions.iter().collect();
    positions.sort_by(|a, b| {
        a.position_id.cmp(&b.position_id).then_with(|| {
            a.risk
                .canonical_instrument
                .cmp(&b.risk.canonical_instrument)
        })
    });
    positions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlChangeClass {
    Tighten,
    Widen,
    Remove,
    Unchanged,
}

fn classify_sl_change(
    position: &OpenPositionRisk,
    new_stop_loss: Option<Decimal>,
) -> Result<SlChangeClass, String> {
    let dir = position.direction;
    let current_exit = position.current_exit_price();
    if current_exit <= Decimal::ZERO {
        return Err("harga keluar posisi tidak valid".to_string());
    }
    let confirmed_old = position
        .stop_loss
        .filter(|sl| *sl > Decimal::ZERO && dir.risk_per_unit(current_exit, *sl) > Decimal::ZERO);
    match (confirmed_old, new_stop_loss) {
        (None, None) => Ok(SlChangeClass::Unchanged),
        (None, Some(new_sl)) => {
            if new_sl <= Decimal::ZERO || dir.risk_per_unit(current_exit, new_sl) <= Decimal::ZERO {
                return Err(format!(
                    "SL baru {new_sl} tidak berada di sisi rugi harga sekarang {current_exit}"
                ));
            }
            Ok(SlChangeClass::Tighten)
        }
        (Some(_), None) => Ok(SlChangeClass::Remove),
        (Some(old_sl), Some(new_sl)) => {
            if new_sl <= Decimal::ZERO || dir.risk_per_unit(current_exit, new_sl) <= Decimal::ZERO {
                return Err(format!(
                    "SL baru {new_sl} tidak berada di sisi rugi harga sekarang {current_exit}"
                ));
            }
            let old_dist = dir.risk_per_unit(current_exit, old_sl);
            let new_dist = dir.risk_per_unit(current_exit, new_sl);
            if new_dist < old_dist {
                Ok(SlChangeClass::Tighten)
            } else if new_dist > old_dist {
                Ok(SlChangeClass::Widen)
            } else {
                Ok(SlChangeClass::Unchanged)
            }
        }
    }
}

fn canonical_versions(market: &ManualMarketContext, cost_model: Option<&CostModel>) -> String {
    let mut out = String::new();
    out.push_str(&format!("rules_version={}\n", market.rules.version));
    out.push_str(&format!("rules_sha256={}\n", market.rules.sha256));
    out.push_str(&format!("rules_status={}\n", market.rules.status));
    out.push_str(&format!(
        "cost_model_version={}\n",
        cost_model.map_or("-", |m| m.version.as_str())
    ));
    out.push_str(&format!(
        "cost_model_sha256={}\n",
        cost_model.map_or("-", |m| m.sha256.as_str())
    ));
    let mut gaps: Vec<String> = market
        .gap_profiles
        .iter()
        .map(|p| format!("{}|{}|{}", p.version, p.sha256, p.status))
        .collect();
    gaps.sort();
    out.push_str(&format!("gap_profiles={}\n", gaps.join(",")));
    let mut calendars: Vec<String> = market
        .calendars
        .iter()
        .map(|c| {
            format!(
                "{}|{}|{}|{}|{}",
                c.calendar_id,
                c.venue_id.as_str(),
                c.calendar_version,
                c.source,
                c.source_status
            )
        })
        .collect();
    calendars.sort();
    out.push_str(&format!("calendars={}\n", calendars.join(",")));
    out
}

#[allow(clippy::too_many_arguments)]
fn compute_hashes(
    market: &ManualMarketContext,
    cost_model: Option<&CostModel>,
    decision: ManualOrderDecision,
    rejections: &[ManualOrderRejection],
    warnings: &[ManualOrderWarning],
    planned_risk: Option<Decimal>,
    stressed_risk: Option<Decimal>,
    margin_required: Option<Decimal>,
    net_rr: Option<Decimal>,
    sl_loss_money: Option<Decimal>,
    sl_loss_pct_equity: Option<Decimal>,
    nearest_event: Option<&NearestEvent>,
) -> (String, String) {
    let header = canonical_versions(market, cost_model);

    let mut warnings_text = String::new();
    warnings_text.push_str(WARNINGS_DOMAIN);
    warnings_text.push('\n');
    warnings_text.push_str(&header);
    warnings_text.push_str(&format!("warnings_count={}\n", warnings.len()));
    for warning in warnings {
        warnings_text.push_str(&format!(
            "warning={}|{}|{}|{}|{}\n",
            warning.limit.as_str(),
            warning.kind.as_str(),
            opt_dec_text(warning.current_value),
            opt_dec_text(warning.limit_value),
            warning.message.replace('\n', " ")
        ));
    }
    let warnings_hash = hex::encode(Sha256::digest(warnings_text.as_bytes()));

    let mut verdict_text = String::new();
    verdict_text.push_str(VERDICT_DOMAIN);
    verdict_text.push('\n');
    verdict_text.push_str(&header);
    verdict_text.push_str(&format!("decision={}\n", decision.as_str()));
    verdict_text.push_str(&format!("rejections_count={}\n", rejections.len()));
    for rejection in rejections {
        verdict_text.push_str(&format!(
            "rejection={}|{}\n",
            rejection.code.as_str(),
            rejection.message.replace('\n', " ")
        ));
    }
    verdict_text.push_str(&format!("warnings_hash_sha256={warnings_hash}\n"));
    verdict_text.push_str(&format!("planned_risk={}\n", opt_dec_text(planned_risk)));
    verdict_text.push_str(&format!("stressed_risk={}\n", opt_dec_text(stressed_risk)));
    verdict_text.push_str(&format!(
        "margin_required={}\n",
        opt_dec_text(margin_required)
    ));
    verdict_text.push_str(&format!("net_rr={}\n", opt_dec_text(net_rr)));
    verdict_text.push_str(&format!("sl_loss_money={}\n", opt_dec_text(sl_loss_money)));
    verdict_text.push_str(&format!(
        "sl_loss_pct_equity={}\n",
        opt_dec_text(sl_loss_pct_equity)
    ));
    if let Some(event) = nearest_event {
        verdict_text.push_str(&format!(
            "nearest_event={}|{}\n",
            event.label.replace('\n', " "),
            event.at_utc.to_rfc3339()
        ));
    } else {
        verdict_text.push_str("nearest_event=-\n");
    }
    let verdict_hash = hex::encode(Sha256::digest(verdict_text.as_bytes()));
    (verdict_hash, warnings_hash)
}

/// Assesses one manual-order ticket. Pure and deterministic: no I/O and no clock reads.
pub fn assess_manual_order(
    ticket: &ManualOrderTicket,
    account: &ManualAccountState,
    market: &ManualMarketContext,
) -> ManualOrderAssessment {
    let mut warnings: Vec<ManualOrderWarning> = Vec::new();
    let mut rejections: Vec<ManualOrderRejection> = Vec::new();
    let mut uncomputable: Vec<(LimitCode, String)> = Vec::new();

    let mut planned_risk: Option<Decimal> = None;
    let mut stressed_risk: Option<Decimal> = None;
    let mut margin_required: Option<Decimal> = None;
    let mut margin_utilization_after_pct: Option<Decimal> = None;
    let mut exposure: Option<ExposureBreakdown> = None;
    let mut net_rr: Option<Decimal> = None;
    let mut sl_loss_money: Option<Decimal> = None;
    let mut sl_loss_pct_equity: Option<Decimal> = None;
    let mut cost_model_used: Option<&CostModel> = None;

    match &ticket.kind {
        ManualOrderKind::CloseFull { position_id } => {
            push_condition_failures(&mut rejections, market.conditions.technical_failures());
            if !account
                .open_positions
                .iter()
                .any(|p| p.position_id == *position_id)
            {
                push_rejection(
                    &mut rejections,
                    RejectionCode::PositionNotFound,
                    format!("posisi {position_id} tidak ditemukan"),
                );
            }
        }
        ManualOrderKind::ClosePartial {
            position_id,
            volume_lots,
        } => {
            push_condition_failures(&mut rejections, market.conditions.technical_failures());
            match account
                .open_positions
                .iter()
                .find(|p| p.position_id == *position_id)
            {
                None => push_rejection(
                    &mut rejections,
                    RejectionCode::PositionNotFound,
                    format!("posisi {position_id} tidak ditemukan"),
                ),
                Some(pos) => {
                    if let Err(err) =
                        validate_spec(&market.instrument_spec, &pos.risk.canonical_instrument)
                    {
                        push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                    } else if let Err(err) =
                        validate_lot_size(*volume_lots, &market.instrument_spec)
                    {
                        push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                    } else if *volume_lots > pos.risk.lot_size {
                        push_rejection(
                            &mut rejections,
                            RejectionCode::InvalidParameter,
                            format!(
                                "volume tutup sebagian {} melebihi lot posisi {}",
                                volume_lots, pos.risk.lot_size
                            ),
                        );
                    }
                }
            }
        }
        ManualOrderKind::ChangeStopLoss {
            position_id,
            new_stop_loss,
        } => {
            push_condition_failures(&mut rejections, market.conditions.technical_failures());
            match account
                .open_positions
                .iter()
                .find(|p| p.position_id == *position_id)
            {
                None => push_rejection(
                    &mut rejections,
                    RejectionCode::PositionNotFound,
                    format!("posisi {position_id} tidak ditemukan"),
                ),
                Some(pos) => {
                    let mut sl_params_ok = true;
                    if let Some(new_sl) = new_stop_loss {
                        if let Err(err) = validate_price_on_tick(
                            *new_sl,
                            market.instrument_spec.tick_size,
                            "stop loss baru",
                        ) {
                            push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                            sl_params_ok = false;
                        }
                    }
                    if sl_params_ok {
                        match classify_sl_change(&pos.risk, *new_stop_loss) {
                            Err(err) => push_rejection(
                                &mut rejections,
                                RejectionCode::InvalidParameter,
                                err,
                            ),
                            Ok(SlChangeClass::Tighten | SlChangeClass::Unchanged) => {}
                            Ok(change @ (SlChangeClass::Widen | SlChangeClass::Remove)) => {
                                if market.conditions.kill_switch.is_blocking() {
                                    let action = if change == SlChangeClass::Widen {
                                        "melebarkan SL"
                                    } else {
                                        "menghapus SL"
                                    };
                                    push_rejection(
                                        &mut rejections,
                                        RejectionCode::KillSwitch,
                                        format!(
                                            "ditolak: {action} saat kill switch {}",
                                            market.conditions.kill_switch.description()
                                        ),
                                    );
                                } else {
                                    let old = pos.risk.stop_loss;
                                    if change == SlChangeClass::Widen {
                                        let new = *new_stop_loss;
                                        warnings.push(ManualOrderWarning {
                                            limit: LimitCode::SlWidened,
                                            kind: WarningKind::Breached,
                                            current_value: new,
                                            limit_value: old,
                                            message: format!(
                                                "melebarkan SL: nilai sekarang {} melewati batas SL sebelumnya {}",
                                                opt_dec_text(new),
                                                opt_dec_text(old)
                                            ),
                                        });
                                    } else {
                                        warnings.push(ManualOrderWarning {
                                            limit: LimitCode::SlRemoved,
                                            kind: WarningKind::Breached,
                                            current_value: None,
                                            limit_value: old,
                                            message: format!(
                                                "menghapus SL: SL sebelumnya {} dihapus; rugi tidak terbatas oleh SL",
                                                opt_dec_text(old)
                                            ),
                                        });
                                    }

                                    let mut modified_account = account.clone();
                                    if let Some(target) = modified_account
                                        .open_positions
                                        .iter_mut()
                                        .find(|p| p.position_id == *position_id)
                                    {
                                        target.risk.stop_loss = *new_stop_loss;
                                    }
                                    let target_risk = modified_account
                                        .open_positions
                                        .iter()
                                        .find(|p| p.position_id == *position_id)
                                        .expect("position was found above")
                                        .risk
                                        .clone();
                                    let positions = sorted_positions(&modified_account);
                                    let open_aggregate = aggregate_open_positions(
                                        &positions,
                                        &account.account_currency,
                                        ticket.decision_time,
                                        &market.rules,
                                        market,
                                    );
                                    push_open_aggregate_warnings(
                                        &open_aggregate,
                                        &mut uncomputable,
                                        &mut warnings,
                                    );

                                    let account_fresh = is_fresh(
                                        account.as_of_utc,
                                        account.max_age_seconds,
                                        ticket.decision_time,
                                    );
                                    let mut aggregate_risk_limit: Option<Decimal> = None;
                                    if account_fresh {
                                        let daily_loss = evaluate_daily_loss(
                                            account.trading_day,
                                            account.equity_day_start,
                                            ticket.decision_time,
                                            account.equity_now,
                                            &market.rules,
                                            account.daily_stop,
                                        );
                                        match daily_loss.status {
                                            DailyLossStatus::Unknown => {
                                                push_uncomputable(
                                                    &mut uncomputable,
                                                    LimitCode::DailySoftStop,
                                                    "anchor harian tidak cocok dengan hari perdagangan; status tidak diketahui",
                                                );
                                                push_uncomputable(
                                                    &mut uncomputable,
                                                    LimitCode::DailyHardStop,
                                                    "anchor harian tidak cocok dengan hari perdagangan; status tidak diketahui",
                                                );
                                                push_uncomputable(
                                                    &mut uncomputable,
                                                    LimitCode::AggregateRisk,
                                                    "batas rugi harian tidak diketahui",
                                                );
                                            }
                                            DailyLossStatus::SoftStop => {
                                                warnings.push(ManualOrderWarning {
                                                    limit: LimitCode::DailySoftStop,
                                                    kind: WarningKind::Breached,
                                                    current_value: Some(daily_loss.current_loss),
                                                    limit_value: Some(daily_loss.soft_limit_amount),
                                                    message: format!(
                                                        "soft stop harian: rugi sekarang {} melewati batas {}",
                                                        dec_text(daily_loss.current_loss),
                                                        dec_text(daily_loss.soft_limit_amount)
                                                    ),
                                                });
                                                aggregate_risk_limit = Some(
                                                    daily_loss.hard_limit_amount
                                                        - daily_loss.current_loss,
                                                );
                                            }
                                            DailyLossStatus::HardStop => {
                                                warnings.push(ManualOrderWarning {
                                                    limit: LimitCode::DailyHardStop,
                                                    kind: WarningKind::Breached,
                                                    current_value: Some(daily_loss.current_loss),
                                                    limit_value: Some(daily_loss.hard_limit_amount),
                                                    message: format!(
                                                        "hard stop harian: rugi sekarang {} melewati batas {}",
                                                        dec_text(daily_loss.current_loss),
                                                        dec_text(daily_loss.hard_limit_amount)
                                                    ),
                                                });
                                                aggregate_risk_limit = Some(
                                                    daily_loss.hard_limit_amount
                                                        - daily_loss.current_loss,
                                                );
                                            }
                                            DailyLossStatus::Normal => {
                                                aggregate_risk_limit = Some(
                                                    daily_loss.hard_limit_amount
                                                        - daily_loss.current_loss,
                                                );
                                            }
                                        }
                                    } else {
                                        for limit in [
                                            LimitCode::DailySoftStop,
                                            LimitCode::DailyHardStop,
                                            LimitCode::AggregateRisk,
                                        ] {
                                            push_uncomputable(
                                                &mut uncomputable,
                                                limit,
                                                "keadaan akun basi, dari masa depan, atau umur maksimum negatif",
                                            );
                                        }
                                    }

                                    if market.event.decision == EventDecision::Lockout {
                                        warnings.push(ManualOrderWarning {
                                            limit: LimitCode::EventLockout,
                                            kind: WarningKind::Breached,
                                            current_value: None,
                                            limit_value: None,
                                            message: "LOCKOUT: Event Gate sedang LOCKOUT"
                                                .to_string(),
                                        });
                                    }

                                    cost_model_used = cost_model_for(
                                        &market.cost_models,
                                        &target_risk.canonical_instrument,
                                        target_risk.contract_size,
                                    );

                                    let target_eval = evaluate_open_position(
                                        &target_risk,
                                        &account.account_currency,
                                        ticket.decision_time,
                                        &market.rules,
                                        &market.cost_models,
                                        &market.gap_profiles,
                                        &market.calendars,
                                        &market.fx_rates,
                                        market.mode,
                                    );
                                    let equity = account.equity_now;
                                    let planned_budget = if equity > Decimal::ZERO {
                                        equity * market.rules.max_trade_risk_pct
                                    } else {
                                        Decimal::ZERO
                                    };
                                    let stressed_budget =
                                        market.rules.stressed_budget_multiplier_m * planned_budget;
                                    let stress_portfolio_budget = if equity > Decimal::ZERO {
                                        equity * market.rules.portfolio_stress_budget_pct
                                    } else {
                                        Decimal::ZERO
                                    };

                                    match target_eval {
                                        Err(err) => {
                                            for limit in
                                                [LimitCode::PositionRisk, LimitCode::StressedRisk]
                                            {
                                                push_uncomputable(
                                                    &mut uncomputable,
                                                    limit,
                                                    format!(
                                                        "posisi target tidak dapat dinilai: {err}"
                                                    ),
                                                );
                                            }
                                        }
                                        Ok(bd) => {
                                            let has = |code: &str| {
                                                bd.reason_codes.iter().any(|c| c == code)
                                            };
                                            let target_computable =
                                                !(has(REASON_INVALID_OPEN_POSITION_INPUTS)
                                                    || has(REASON_COST_MODEL_UNAVAILABLE)
                                                    || has(REASON_FX_CONVERSION_UNAVAILABLE));
                                            let stressed_computable = target_computable
                                                && (bd.sl_missing || bd.effective_gap.is_some());
                                            if !target_computable {
                                                for limit in [
                                                    LimitCode::PositionRisk,
                                                    LimitCode::StressedRisk,
                                                ] {
                                                    push_uncomputable(
                                                        &mut uncomputable,
                                                        limit,
                                                        "posisi target memiliki input/biaya/kurs yang tidak valid",
                                                    );
                                                }
                                            } else {
                                                if new_stop_loss.is_some() {
                                                    sl_loss_money = Some(bd.forward_exposure);
                                                    planned_risk = Some(bd.forward_exposure);
                                                    if account_fresh && equity > Decimal::ZERO {
                                                        sl_loss_pct_equity =
                                                            Some(bd.forward_exposure / equity);
                                                    }
                                                }
                                                if stressed_computable {
                                                    stressed_risk = Some(bd.stressed_exposure);
                                                } else {
                                                    push_uncomputable(
                                                        &mut uncomputable,
                                                        LimitCode::StressedRisk,
                                                        "profil gap posisi target tidak tersedia atau kedaluwarsa",
                                                    );
                                                }
                                                if account_fresh {
                                                    push_breach(
                                                        &mut warnings,
                                                        &uncomputable,
                                                        LimitCode::PositionRisk,
                                                        bd.forward_exposure,
                                                        planned_budget,
                                                    );
                                                    if stressed_computable {
                                                        push_breach(
                                                            &mut warnings,
                                                            &uncomputable,
                                                            LimitCode::StressedRisk,
                                                            bd.stressed_exposure,
                                                            stressed_budget,
                                                        );
                                                    }
                                                    push_breach(
                                                        &mut warnings,
                                                        &uncomputable,
                                                        LimitCode::AggregateStress,
                                                        open_aggregate.stressed_total,
                                                        stress_portfolio_budget,
                                                    );
                                                    if let Some(limit) = aggregate_risk_limit {
                                                        push_breach(
                                                            &mut warnings,
                                                            &uncomputable,
                                                            LimitCode::AggregateRisk,
                                                            open_aggregate.forward_total,
                                                            limit,
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        ManualOrderKind::Open {
            canonical_instrument,
            direction,
            volume_lots,
            entry_worst,
            stop_loss,
            take_profit,
        }
        | ManualOrderKind::Add {
            position_id: _,
            canonical_instrument,
            direction,
            volume_lots,
            entry_worst,
            stop_loss,
            take_profit,
        } => {
            push_condition_failures(&mut rejections, market.conditions.entry_failures());
            if account.equity_now <= Decimal::ZERO || account.margin_used < Decimal::ZERO {
                push_rejection(
                    &mut rejections,
                    RejectionCode::EquityInvalid,
                    "ditolak: equity tidak positif atau margin used negatif".to_string(),
                );
            }
            if !is_fresh(
                account.as_of_utc,
                account.max_age_seconds,
                ticket.decision_time,
            ) {
                push_rejection(
                    &mut rejections,
                    RejectionCode::EquityInvalid,
                    "ditolak: keadaan akun basi, dari masa depan, atau umur maksimum negatif"
                        .to_string(),
                );
                push_rejection(
                    &mut rejections,
                    RejectionCode::ExposureInvalid,
                    "ditolak: exposure tidak valid karena keadaan akun basi, dari masa depan, atau umur maksimum negatif"
                        .to_string(),
                );
            }
            if let ManualOrderKind::Add { position_id, .. } = &ticket.kind {
                match account
                    .open_positions
                    .iter()
                    .find(|p| p.position_id == *position_id)
                {
                    None => push_rejection(
                        &mut rejections,
                        RejectionCode::PositionNotFound,
                        format!("posisi {position_id} tidak ditemukan"),
                    ),
                    Some(pos) => {
                        if pos.risk.direction != *direction
                            || !pos
                                .risk
                                .canonical_instrument
                                .eq_ignore_ascii_case(canonical_instrument)
                        {
                            push_rejection(
                                &mut rejections,
                                RejectionCode::InvalidParameter,
                                format!(
                                    "tambah posisi {position_id} harus searah dan se-instrumen"
                                ),
                            );
                        }
                    }
                }
            }

            let mut params_valid = true;
            if let Err(err) = validate_spec(&market.instrument_spec, canonical_instrument) {
                push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                params_valid = false;
            }
            if let Err(err) = validate_lot_size(*volume_lots, &market.instrument_spec) {
                push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                params_valid = false;
            }
            if *entry_worst <= Decimal::ZERO || *stop_loss <= Decimal::ZERO {
                push_rejection(
                    &mut rejections,
                    RejectionCode::InvalidParameter,
                    "harga entry dan stop loss harus positif".to_string(),
                );
                params_valid = false;
            } else {
                let tick = market.instrument_spec.tick_size;
                let mut tick_ok = true;
                if let Err(err) = validate_price_on_tick(*entry_worst, tick, "entry") {
                    push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                    tick_ok = false;
                }
                if let Err(err) = validate_price_on_tick(*stop_loss, tick, "stop loss") {
                    push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                    tick_ok = false;
                }
                if let Some(tp) = take_profit {
                    if let Err(err) = validate_price_on_tick(*tp, tick, "take profit") {
                        push_rejection(&mut rejections, RejectionCode::InvalidParameter, err);
                        tick_ok = false;
                    }
                }
                if !tick_ok {
                    params_valid = false;
                }
                let geometry_ok = match take_profit {
                    Some(tp) => {
                        *tp > Decimal::ZERO
                            && direction.geometry_is_valid(*entry_worst, *stop_loss, *tp)
                    }
                    None => direction.risk_per_unit(*entry_worst, *stop_loss) > Decimal::ZERO,
                };
                if !geometry_ok {
                    push_rejection(
                        &mut rejections,
                        RejectionCode::InvalidParameter,
                        format!(
                            "geometri harga tidak valid: arah {}, entry {}, SL {}, TP {:?}",
                            direction.as_str(),
                            entry_worst,
                            stop_loss,
                            take_profit
                        ),
                    );
                    params_valid = false;
                }
            }

            let quote = market.quote.as_ref().filter(|q| {
                q.canonical_instrument
                    .eq_ignore_ascii_case(canonical_instrument)
            });
            let quote_ok = match quote {
                Some(q) if quote_is_usable(q, ticket.decision_time) => true,
                Some(_) => {
                    push_rejection(
                        &mut rejections,
                        RejectionCode::PriceStale,
                        format!("ditolak: kutipan {canonical_instrument} basi atau tidak valid"),
                    );
                    false
                }
                None => {
                    push_rejection(
                        &mut rejections,
                        RejectionCode::PriceStale,
                        format!("ditolak: kutipan {canonical_instrument} tidak tersedia"),
                    );
                    false
                }
            };
            if quote_ok {
                let q = quote.expect("quote_ok implies quote");
                match direction {
                    Direction::Long => {
                        if *entry_worst < q.ask {
                            push_rejection(
                                &mut rejections,
                                RejectionCode::InvalidParameter,
                                format!("entry_worst {} long di bawah ask {}", entry_worst, q.ask),
                            );
                            params_valid = false;
                        }
                        if *stop_loss >= q.bid {
                            push_rejection(
                                &mut rejections,
                                RejectionCode::InvalidParameter,
                                format!(
                                    "stop loss {} long sudah terlewati harga keluar sekarang (bid {})",
                                    stop_loss, q.bid
                                ),
                            );
                            params_valid = false;
                        }
                    }
                    Direction::Short => {
                        if *entry_worst > q.bid {
                            push_rejection(
                                &mut rejections,
                                RejectionCode::InvalidParameter,
                                format!("entry_worst {} short di atas bid {}", entry_worst, q.bid),
                            );
                            params_valid = false;
                        }
                        if *stop_loss <= q.ask {
                            push_rejection(
                                &mut rejections,
                                RejectionCode::InvalidParameter,
                                format!(
                                    "stop loss {} short sudah terlewati harga keluar sekarang (ask {})",
                                    stop_loss, q.ask
                                ),
                            );
                            params_valid = false;
                        }
                    }
                }
            }

            let daily_loss = evaluate_daily_loss(
                account.trading_day,
                account.equity_day_start,
                ticket.decision_time,
                account.equity_now,
                &market.rules,
                account.daily_stop,
            );
            match daily_loss.status {
                DailyLossStatus::Unknown => {
                    push_uncomputable(
                        &mut uncomputable,
                        LimitCode::DailySoftStop,
                        "anchor harian tidak cocok dengan hari perdagangan; status tidak diketahui",
                    );
                    push_uncomputable(
                        &mut uncomputable,
                        LimitCode::DailyHardStop,
                        "anchor harian tidak cocok dengan hari perdagangan; status tidak diketahui",
                    );
                    push_uncomputable(
                        &mut uncomputable,
                        LimitCode::AggregateRisk,
                        "batas rugi harian tidak diketahui",
                    );
                }
                DailyLossStatus::SoftStop => warnings.push(ManualOrderWarning {
                    limit: LimitCode::DailySoftStop,
                    kind: WarningKind::Breached,
                    current_value: Some(daily_loss.current_loss),
                    limit_value: Some(daily_loss.soft_limit_amount),
                    message: format!(
                        "soft stop harian: rugi sekarang {} melewati batas {}",
                        dec_text(daily_loss.current_loss),
                        dec_text(daily_loss.soft_limit_amount)
                    ),
                }),
                DailyLossStatus::HardStop => warnings.push(ManualOrderWarning {
                    limit: LimitCode::DailyHardStop,
                    kind: WarningKind::Breached,
                    current_value: Some(daily_loss.current_loss),
                    limit_value: Some(daily_loss.hard_limit_amount),
                    message: format!(
                        "hard stop harian: rugi sekarang {} melewati batas {}",
                        dec_text(daily_loss.current_loss),
                        dec_text(daily_loss.hard_limit_amount)
                    ),
                }),
                DailyLossStatus::Normal => {}
            }

            if market.event.decision == EventDecision::Lockout {
                warnings.push(ManualOrderWarning {
                    limit: LimitCode::EventLockout,
                    kind: WarningKind::Breached,
                    current_value: None,
                    limit_value: None,
                    message: "LOCKOUT: Event Gate sedang LOCKOUT".to_string(),
                });
            }

            if params_valid && quote_ok {
                let quote = quote.expect("quote_ok implies quote");
                let positions = sorted_positions(account);
                let account_snapshot = build_account_snapshot(account, &positions);
                let open_aggregate = aggregate_open_positions(
                    &positions,
                    &account.account_currency,
                    ticket.decision_time,
                    &market.rules,
                    market,
                );
                push_open_aggregate_warnings(&open_aggregate, &mut uncomputable, &mut warnings);
                if open_aggregate.invalid_inputs {
                    push_rejection(
                        &mut rejections,
                        RejectionCode::ExposureInvalid,
                        "ditolak: exposure tidak valid karena posisi terbuka memiliki kutipan basi/tidak valid atau input tidak valid".to_string(),
                    );
                }

                let proposal = Tier1Proposal {
                    canonical_instrument: canonical_instrument.clone(),
                    direction: *direction,
                    entry_worst: *entry_worst,
                    stop_loss: *stop_loss,
                    take_profit: *take_profit,
                    exit_kind: ExitKind::TpSl,
                    bid: Some(quote.bid),
                    ask: Some(quote.ask),
                    decision_time: ticket.decision_time,
                };

                let gap = match select_effective_gap(
                    canonical_instrument,
                    ticket.decision_time,
                    market.max_holding_horizon_seconds,
                    market.venue_id.as_deref(),
                    &market.calendars,
                    &market.gap_profiles,
                    market.mode,
                ) {
                    Ok(Some(gap)) => Some(gap),
                    Ok(None) => {
                        push_uncomputable(
                            &mut uncomputable,
                            LimitCode::StressedRisk,
                            "profil gap tidak tersedia atau kedaluwarsa",
                        );
                        push_uncomputable(
                            &mut uncomputable,
                            LimitCode::AggregateStress,
                            "profil gap tidak tersedia atau kedaluwarsa",
                        );
                        None
                    }
                    Err(err) => {
                        push_uncomputable(
                            &mut uncomputable,
                            LimitCode::StressedRisk,
                            format!("profil gap tidak valid: {err}"),
                        );
                        push_uncomputable(
                            &mut uncomputable,
                            LimitCode::AggregateStress,
                            format!("profil gap tidak valid: {err}"),
                        );
                        None
                    }
                };

                let cost_model = cost_model_for(
                    &market.cost_models,
                    canonical_instrument,
                    market.instrument_spec.contract_size,
                );
                cost_model_used = cost_model;

                let fx_q2a = resolve_fx_rate(
                    &market.instrument_spec.quote_currency,
                    &account.account_currency,
                    ticket.decision_time,
                    &market.fx_rates,
                );
                let fx_cm2a = cost_model.and_then(|cm| {
                    resolve_fx_rate(
                        &cm.account_currency,
                        &account.account_currency,
                        ticket.decision_time,
                        &market.fx_rates,
                    )
                });

                match fx_q2a {
                    Some((fx_q, _)) => {
                        let notional_per_lot = proposal_notional_per_lot(
                            *entry_worst,
                            market.instrument_spec.contract_size,
                            fx_q,
                        );
                        let margin_per_lot = margin_for_notional(
                            notional_per_lot,
                            market.instrument_spec.margin_requirement_rate,
                        );
                        let margin_after = account.margin_used + margin_per_lot * *volume_lots;
                        if margin_after > account.equity_now {
                            push_rejection(
                                &mut rejections,
                                RejectionCode::MarginInsufficient,
                                format!(
                                    "ditolak: margin setelah order {} melebihi equity {}",
                                    dec_text(margin_after),
                                    dec_text(account.equity_now)
                                ),
                            );
                        }
                    }
                    None => {
                        push_rejection(
                            &mut rejections,
                            RejectionCode::MarginUnknown,
                            "ditolak: margin tidak diketahui karena kurs konversi quote ke mata uang akun tidak tersedia"
                                .to_string(),
                        );
                    }
                }

                if cost_model.is_none() {
                    for limit in [
                        LimitCode::PositionRisk,
                        LimitCode::StressedRisk,
                        LimitCode::AggregateRisk,
                        LimitCode::AggregateStress,
                        LimitCode::Margin,
                        LimitCode::Leverage,
                        LimitCode::GrossExposure,
                        LimitCode::InstrumentExposure,
                        LimitCode::CurrencyExposure,
                        LimitCode::AssetClassExposure,
                        LimitCode::NetRr,
                    ] {
                        push_uncomputable(
                            &mut uncomputable,
                            limit,
                            "model biaya tidak tersedia untuk instrumen",
                        );
                    }
                } else if fx_q2a.is_none() || fx_cm2a.is_none() {
                    for limit in [
                        LimitCode::PositionRisk,
                        LimitCode::StressedRisk,
                        LimitCode::AggregateRisk,
                        LimitCode::AggregateStress,
                        LimitCode::Margin,
                        LimitCode::Leverage,
                        LimitCode::GrossExposure,
                        LimitCode::InstrumentExposure,
                        LimitCode::CurrencyExposure,
                        LimitCode::AssetClassExposure,
                        LimitCode::NetRr,
                    ] {
                        push_uncomputable(
                            &mut uncomputable,
                            limit,
                            "kurs konversi tidak tersedia atau basi",
                        );
                    }
                }

                if take_profit.is_none() {
                    push_uncomputable(
                        &mut uncomputable,
                        LimitCode::NetRr,
                        "take profit tidak ada; net RR tidak bisa dihitung",
                    );
                }

                if let (Some(cost_model), Some((fx_q2a, _)), Some((fx_cm2a, _))) =
                    (cost_model, fx_q2a, fx_cm2a)
                {
                    let gap_price = gap.as_ref().map(|g| g.gap_price).unwrap_or(Decimal::ZERO);
                    match compute_proposal_per_lot(
                        cost_model,
                        &market.instrument_spec,
                        &proposal,
                        gap_price,
                        &market.rules,
                        market.max_holding_horizon_seconds,
                        fx_q2a,
                        fx_cm2a,
                    ) {
                        Err(err) => {
                            for limit in [
                                LimitCode::PositionRisk,
                                LimitCode::StressedRisk,
                                LimitCode::AggregateRisk,
                                LimitCode::AggregateStress,
                                LimitCode::Margin,
                                LimitCode::Leverage,
                                LimitCode::GrossExposure,
                                LimitCode::InstrumentExposure,
                                LimitCode::CurrencyExposure,
                                LimitCode::AssetClassExposure,
                                LimitCode::NetRr,
                            ] {
                                push_uncomputable(&mut uncomputable, limit, err.clone());
                            }
                        }
                        Ok(per_lot) => {
                            if per_lot.planned_risk_per_lot <= Decimal::ZERO
                                || per_lot.stressed_risk_per_lot_total <= Decimal::ZERO
                                || per_lot.notional_per_lot <= Decimal::ZERO
                                || per_lot.margin_per_lot <= Decimal::ZERO
                            {
                                for limit in [
                                    LimitCode::PositionRisk,
                                    LimitCode::StressedRisk,
                                    LimitCode::AggregateRisk,
                                    LimitCode::AggregateStress,
                                    LimitCode::Margin,
                                    LimitCode::Leverage,
                                    LimitCode::GrossExposure,
                                    LimitCode::InstrumentExposure,
                                    LimitCode::CurrencyExposure,
                                    LimitCode::AssetClassExposure,
                                    LimitCode::NetRr,
                                ] {
                                    push_uncomputable(
                                        &mut uncomputable,
                                        limit,
                                        "risiko/margin/notional per lot tidak positif",
                                    );
                                }
                            } else {
                                let b04a_account = build_b04a_account(
                                    account,
                                    &positions,
                                    &open_aggregate.breakdowns,
                                );
                                let proposal_cluster_keys = cluster_keys_for(
                                    market.instrument_spec.asset_class,
                                    market.instrument_spec.base_currency.as_deref(),
                                    &market.instrument_spec.quote_currency,
                                );
                                let at_lot = compute_proposal_at_lot(
                                    &per_lot,
                                    *volume_lots,
                                    *direction,
                                    &market.instrument_spec,
                                    &account_snapshot,
                                    &b04a_account,
                                    open_aggregate.forward_total,
                                    open_aggregate.stressed_total,
                                    &open_aggregate.cluster_open,
                                    &proposal_cluster_keys,
                                    fx_q2a,
                                );

                                let equity = account.equity_now;
                                let planned_budget = if equity > Decimal::ZERO {
                                    equity * market.rules.max_trade_risk_pct
                                } else {
                                    Decimal::ZERO
                                };
                                let stressed_budget =
                                    market.rules.stressed_budget_multiplier_m * planned_budget;
                                let stress_portfolio_budget = if equity > Decimal::ZERO {
                                    equity * market.rules.portfolio_stress_budget_pct
                                } else {
                                    Decimal::ZERO
                                };
                                let cluster_limit = if equity > Decimal::ZERO {
                                    equity * market.rules.max_cluster_exposure_pct
                                } else {
                                    Decimal::ZERO
                                };

                                planned_risk = Some(at_lot.planned_risk);
                                stressed_risk =
                                    if is_uncomputable(&uncomputable, LimitCode::StressedRisk) {
                                        None
                                    } else {
                                        Some(at_lot.stressed_risk)
                                    };
                                margin_required = Some(at_lot.margin_required);
                                margin_utilization_after_pct =
                                    Some(at_lot.margin_utilization_after_pct);
                                exposure = Some(at_lot.exposure.clone());
                                net_rr = Some(at_lot.net_rr);
                                sl_loss_money = Some(at_lot.planned_risk);
                                sl_loss_pct_equity = if equity > Decimal::ZERO {
                                    Some(at_lot.planned_risk / equity)
                                } else {
                                    None
                                };

                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::PositionRisk,
                                    at_lot.planned_risk,
                                    planned_budget,
                                );
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::StressedRisk,
                                    at_lot.stressed_risk,
                                    stressed_budget,
                                );
                                let aggregate_risk_limit =
                                    daily_loss.hard_limit_amount - daily_loss.current_loss;
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::AggregateRisk,
                                    at_lot.aggregate_risk_used,
                                    aggregate_risk_limit,
                                );
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::AggregateStress,
                                    at_lot.aggregate_stress_used,
                                    stress_portfolio_budget,
                                );
                                if !is_uncomputable(&uncomputable, LimitCode::ClusterExposure) {
                                    let mut worst: Option<(String, Decimal)> = None;
                                    let mut keys = proposal_cluster_keys.clone();
                                    keys.sort();
                                    for key in keys {
                                        let value = at_lot
                                            .cluster_exposures
                                            .get(&key)
                                            .copied()
                                            .unwrap_or(Decimal::ZERO);
                                        if worst.as_ref().is_none_or(|(_, v)| value > *v) {
                                            worst = Some((key, value));
                                        }
                                    }
                                    if let Some((key, value)) = worst {
                                        if value > cluster_limit {
                                            warnings.push(ManualOrderWarning {
                                                limit: LimitCode::ClusterExposure,
                                                kind: WarningKind::Breached,
                                                current_value: Some(value),
                                                limit_value: Some(cluster_limit),
                                                message: format!(
                                                    "batas cluster {key}: nilai sekarang {} melewati batas {}",
                                                    dec_text(value),
                                                    dec_text(cluster_limit)
                                                ),
                                            });
                                        }
                                    }
                                }
                                let margin_after = account.margin_used + at_lot.margin_required;
                                let margin_cap = equity * market.rules.max_margin_utilization_pct;
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::Margin,
                                    margin_after,
                                    margin_cap,
                                );
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::Leverage,
                                    at_lot.exposure.effective_leverage,
                                    market.rules.max_effective_leverage,
                                );
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::GrossExposure,
                                    at_lot.exposure.gross_exposure,
                                    equity * market.rules.max_gross_exposure_pct,
                                );
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::InstrumentExposure,
                                    at_lot.exposure.instrument_exposure,
                                    equity * market.rules.max_instrument_exposure_pct,
                                );
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::CurrencyExposure,
                                    at_lot.exposure.max_proposal_currency_exposure,
                                    equity * market.rules.max_currency_exposure_pct,
                                );
                                push_breach(
                                    &mut warnings,
                                    &uncomputable,
                                    LimitCode::AssetClassExposure,
                                    at_lot.exposure.asset_class_exposure,
                                    equity * market.rules.max_asset_class_exposure_pct,
                                );
                                if !is_uncomputable(&uncomputable, LimitCode::NetRr)
                                    && take_profit.is_some()
                                    && (at_lot.net_tp <= Decimal::ZERO
                                        || at_lot.net_rr < market.rules.min_net_rr)
                                {
                                    warnings.push(ManualOrderWarning {
                                        limit: LimitCode::NetRr,
                                        kind: WarningKind::Breached,
                                        current_value: Some(at_lot.net_rr),
                                        limit_value: Some(market.rules.min_net_rr),
                                        message: format!(
                                            "net RR: nilai sekarang {} di bawah batas {}",
                                            dec_text(at_lot.net_rr),
                                            dec_text(market.rules.min_net_rr)
                                        ),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    for (limit, detail) in &uncomputable {
        warnings.push(ManualOrderWarning {
            limit: *limit,
            kind: WarningKind::CannotCompute,
            current_value: None,
            limit_value: None,
            message: format!("{} tidak bisa dihitung: {detail}", limit.label()),
        });
    }

    warnings.sort_by_key(warning_sort_key);
    warnings.dedup();
    rejections.sort_by_key(rejection_sort_key);

    let decision = if rejections.is_empty() {
        ManualOrderDecision::Allowed
    } else {
        ManualOrderDecision::Rejected
    };

    let (verdict_hash_sha256, warnings_hash_sha256) = compute_hashes(
        market,
        cost_model_used,
        decision,
        &rejections,
        &warnings,
        planned_risk,
        stressed_risk,
        margin_required,
        net_rr,
        sl_loss_money,
        sl_loss_pct_equity,
        market.event.nearest_event.as_ref(),
    );

    ManualOrderAssessment {
        decision,
        rejections,
        warnings,
        planned_risk,
        stressed_risk,
        margin_required,
        margin_utilization_after_pct,
        exposure,
        net_rr,
        sl_loss_money,
        sl_loss_pct_equity,
        nearest_event: market.event.nearest_event.clone(),
        rules_version: market.rules.version.clone(),
        rules_sha256: market.rules.sha256.clone(),
        rules_status: market.rules.status.clone(),
        cost_model_version: cost_model_used.map(|m| m.version.clone()),
        cost_model_sha256: cost_model_used.map(|m| m.sha256.clone()),
        cost_model_status: CONFIG_STATUS_EXPLORATORY_OD03.to_string(),
        verdict_hash_sha256,
        warnings_hash_sha256,
    }
}

#[cfg(test)]
mod tests;
