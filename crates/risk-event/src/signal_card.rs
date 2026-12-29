//! Hypothetical Trade Proposal and per-account Signal Card (B-06: PRD Bab 7.10, FR-UX-01).
//!
//! Pure, deterministic builder:
//! - Zero I/O and zero system clock reads.
//! - All money, price, lot, risk, and ratio values use `rust_decimal::Decimal` (ADR-031).
//! - Never recomputes risk: sizing, margin, risk, net TP, net RR, breakeven winrate, and
//!   daily budget are copied verbatim from `Tier1RiskAssessment` and `PortfolioRiskAssessment`.
//! - Every optional or inapplicable field uses `CardField<T>` with an explicit non-empty
//!   reason, never a fabricated `0` or empty string.
//! - Rejected/halted/locked-out signals still produce a complete `SignalCard` with full
//!   verdicts and reasons.
//! - Strictly hypothetical (`ProposalMode::Hypothetical`): no execution order path in P0.

use std::collections::BTreeSet;
use std::fmt;

use aiges_domain::{
    Decimal, Direction, EntryMode, EventAssessment, EventDecision, EvidenceItem, ExitKind,
    MarketClass, ResearchDecision, RiskDecision,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::portfolio::{DailyLossStatus, PortfolioRiskAssessment};
use crate::tier1::{InstrumentRiskSpec, Tier1RiskAssessment};

pub const SIGNAL_CARD_SCHEMA_VERSION: &str = "signal-card-v1";
pub const TRADE_PROPOSAL_SCHEMA_VERSION: &str = "trade-proposal-v1";

pub const REASON_PORTFOLIO_ASSESSMENT_NOT_PROVIDED: &str = "portfolio_risk_assessment_not_provided";
pub const REASON_DAILY_LOSS_STATUS_UNKNOWN: &str = "daily_loss_status_unknown_anchor_stale";
pub const REASON_SAKSI_TRACK_RECORD_UNAVAILABLE: &str = "saksi_track_record_unavailable_until_c05";
pub const REASON_NO_TRAILING_OR_PARTIAL_ACTIVE: &str = "no_trailing_or_partial_variant_active";
pub const REASON_OD21_SUBSTITUTE_UNAVAILABLE: &str = "od21_substitute_check_undecided";
pub const REASON_SIGNAL_REVERSAL_NO_FIXED_TP: &str = "exit_kind_signal_reversal_has_no_fixed_tp";
pub const REASON_SIGNAL_REVERSAL_NO_NET_RR: &str =
    "exit_kind_signal_reversal_replaces_net_rr_with_od21_substitute";
pub const REASON_FIXED_TARGET_USES_NET_RR: &str = "exit_kind_fixed_target_uses_net_rr";
pub const REASON_PROPOSAL_NOT_REJECTED: &str = "proposal_not_rejected";

/// Explicit representation of a Signal Card field: either a concrete value, unavailable with
/// a reason, or not applicable with a reason. Never uses `0` or empty text as a placeholder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CardField<T> {
    Available { value: T },
    Unavailable { reason: String },
    NotApplicable { reason: String },
}

impl<T> CardField<T> {
    pub fn available(value: T) -> Self {
        Self::Available { value }
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
        }
    }

    pub fn not_applicable(reason: impl Into<String>) -> Self {
        Self::NotApplicable {
            reason: reason.into(),
        }
    }

    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available { .. })
    }

    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable { .. })
    }

    pub fn is_not_applicable(&self) -> bool {
        matches!(self, Self::NotApplicable { .. })
    }

    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Available { value } => Some(value),
            Self::Unavailable { .. } | Self::NotApplicable { .. } => None,
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Available { .. } => None,
            Self::Unavailable { reason } | Self::NotApplicable { reason } => Some(reason.as_str()),
        }
    }
}

/// Strategy promotion lifecycle status shown on every Signal Card (PRD Bab 7.10, FR-UX-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrategyPromotionStatus {
    Research,
    Shadow,
    Demo,
    Live,
}

/// Origin of the instrument for this signal (PRD Bab 7.10, FR-RESEARCH-07, FR-UX-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentOrigin {
    Discovery,
    UserSelected,
}

/// Account automation level (PRD Bab 7.10, FR-UX-02). New accounts default to `L1`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutomationLevel {
    L0,
    #[default]
    L1,
    L2,
    L3,
}

/// Proposal mode in P0: strictly hypothetical (no execution order path in P0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalMode {
    Hypothetical,
}

/// Inclusive price zone for limit or immediate entry (PRD Bab 7.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceZone {
    pub low: Decimal,
    pub high: Decimal,
}

/// Explicit per-account cost components passed alongside the risk assessment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountCostBreakdown {
    pub spread: CardField<Decimal>,
    pub commission: CardField<Decimal>,
    pub swap: CardField<Decimal>,
}

impl AccountCostBreakdown {
    pub fn unavailable_all(reason: impl Into<String>) -> Self {
        let r = reason.into();
        Self {
            spread: CardField::unavailable(r.clone()),
            commission: CardField::unavailable(r.clone()),
            swap: CardField::unavailable(r),
        }
    }
}

/// Signal-level inputs (instrument-level research output, independent of any account).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignalCardSignal {
    pub signal_id: String,
    pub signal_time: DateTime<Utc>,
    pub strategy_id: String,
    pub strategy_version: String,
    pub engine_version: String,
    pub promotion_status: StrategyPromotionStatus,
    pub instrument_origin: InstrumentOrigin,
    pub valid_until: Option<DateTime<Utc>>,
    pub research_decision: ResearchDecision,
    pub abstain_reason: Option<String>,
    pub direction: Option<Direction>,
    pub entry_mode: Option<EntryMode>,
    pub entry_zone_low: Option<Decimal>,
    pub entry_zone_high: Option<Decimal>,
    pub entry_worst: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub take_profit: Option<Decimal>,
    pub exit_kind: Option<ExitKind>,
    pub timeout_seconds: Option<i64>,
    pub trailing_or_partial: Option<String>,
    pub supporting_evidence: Vec<EvidenceItem>,
    pub opposing_evidence: Vec<EvidenceItem>,
    pub market_condition: Option<String>,
    pub nearest_event: Option<String>,
    pub signal_reversal_substitute: Option<String>,
}

/// Per-account risk evaluation outputs and metadata.
/// The card builder copies risk numbers verbatim and never recomputes risk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountRiskInput {
    pub provider: String,
    /// Logical account alias (never a raw broker account number).
    pub account_id: String,
    pub automation_level: AutomationLevel,
    /// Account equity in `account_currency` (used for percentage display and margin cap).
    pub equity: Decimal,
    /// Account margin utilization cap fraction from master rules (e.g. `0.30` for 30%, G-10).
    pub max_margin_utilization_pct: Decimal,
    /// Tier-1 risk assessment for this account.
    pub tier1: Tier1RiskAssessment,
    /// Optional portfolio-level (Tier-2) risk assessment for this account.
    pub portfolio: Option<PortfolioRiskAssessment>,
    /// Cost breakdown (spread, commission, swap) with explicit reasons when unavailable/N/A.
    pub cost_breakdown: AccountCostBreakdown,
    /// Event Gate assessment for this signal.
    pub event: EventAssessment,
}

/// Validation errors returned when required builder inputs are missing, empty, or inconsistent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalCardError {
    EmptyField(&'static str),
    EmptyAccountList,
    DuplicateAccountId(String),
    AccountMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
    InvalidEntryZone {
        low: Decimal,
        high: Decimal,
    },
    InvalidTimeout(i64),
    EmptyReason(&'static str),
}

impl fmt::Display for SignalCardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField(name) => write!(f, "required field `{name}` must not be empty"),
            Self::EmptyAccountList => {
                write!(
                    f,
                    "at least one account risk input is required to build signal cards"
                )
            }
            Self::DuplicateAccountId(id) => {
                write!(f, "duplicate account_id `{id}` in account risk inputs")
            }
            Self::AccountMismatch {
                field,
                expected,
                actual,
            } => write!(
                f,
                "account mismatch on `{field}`: expected `{expected}`, got `{actual}`"
            ),
            Self::InvalidEntryZone { low, high } => {
                write!(f, "invalid entry zone: low ({low}) exceeds high ({high})")
            }
            Self::InvalidTimeout(secs) => {
                write!(f, "invalid timeout_seconds ({secs}): must be positive")
            }
            Self::EmptyReason(field) => {
                write!(
                    f,
                    "unavailable/not_applicable field `{field}` has an empty reason"
                )
            }
        }
    }
}

impl std::error::Error for SignalCardError {}

// --- Signal Card sections matching PRD Bab 7.10 table verbatim ---

/// PRD 7.10 — Identitas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardIdentity {
    pub signal_id: String,
    pub signal_time: DateTime<Utc>,
    pub strategy_id: String,
    pub strategy_version: String,
    pub engine_version: String,
    pub promotion_status: StrategyPromotionStatus,
    pub instrument_origin: InstrumentOrigin,
    pub valid_until: CardField<DateTime<Utc>>,
}

/// PRD 7.10 — Instrumen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardInstrument {
    pub canonical_instrument: String,
    pub market_class: MarketClass,
    pub venue: String,
}

/// PRD 7.10 — Provider dan akun.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardAccount {
    pub provider: String,
    pub account_id: String,
    pub account_currency: String,
    pub automation_level: AutomationLevel,
}

/// PRD 7.10 — Entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardEntry {
    pub direction: CardField<Direction>,
    pub entry_mode: CardField<EntryMode>,
    pub entry_zone: CardField<PriceZone>,
    pub worst_entry_price: CardField<Decimal>,
}

/// PRD 7.10 — Exit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardExit {
    pub exit_kind: CardField<ExitKind>,
    pub stop_loss: CardField<Decimal>,
    pub take_profit: CardField<Decimal>,
    pub timeout_seconds: CardField<i64>,
    pub trailing_or_partial: CardField<String>,
}

/// PRD 7.10 — Ukuran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardSizing {
    pub lot_size: CardField<Decimal>,
    pub margin_required: CardField<Decimal>,
    pub margin_utilization_after_pct: CardField<Decimal>,
    pub margin_limit_used_pct: CardField<Decimal>,
}

/// PRD 7.10 — Risiko dan biaya.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardRiskAndCost {
    pub planned_risk_amount: CardField<Decimal>,
    pub planned_risk_pct: CardField<Decimal>,
    pub stressed_risk_amount: CardField<Decimal>,
    pub stressed_risk_pct: CardField<Decimal>,
    pub spread_cost: CardField<Decimal>,
    pub commission_cost: CardField<Decimal>,
    pub swap_cost: CardField<Decimal>,
    pub entry_cost_total: CardField<Decimal>,
    pub exit_cost_at_sl_total: CardField<Decimal>,
    pub roundtrip_cost_at_tp_total: CardField<Decimal>,
    pub net_tp: CardField<Decimal>,
    pub net_rr: CardField<Decimal>,
    pub breakeven_winrate: CardField<Decimal>,
    pub signal_reversal_substitute: CardField<String>,
}

/// PRD 7.10 — Budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardBudget {
    pub remaining_daily_risk_budget: CardField<Decimal>,
    pub remaining_margin_limit: CardField<Decimal>,
}

/// PRD 7.10 — Alasan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignalCardRationale {
    pub supporting_evidence: CardField<Vec<EvidenceItem>>,
    pub opposing_evidence: CardField<Vec<EvidenceItem>>,
    pub market_condition: CardField<String>,
    pub nearest_event: CardField<String>,
}

/// PRD 7.10 — Rekam jejak (always unavailable with reason until C-05).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardTrackRecord {
    pub sample_count: CardField<u64>,
    pub expectancy: CardField<Decimal>,
    pub period: CardField<String>,
}

/// PRD 7.10 — Keputusan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCardDecision {
    pub research_decision: ResearchDecision,
    pub event_decision: EventDecision,
    pub risk_decision: RiskDecision,
    pub overall_eligible: bool,
    pub rejection_reasons: CardField<Vec<String>>,
    pub event_reasons: Vec<String>,
    pub risk_reason_codes: Vec<String>,
    pub risk_reasons: Vec<String>,
}

/// Complete, versioned per-account Signal Card (PRD Bab 7.10, FR-UX-01).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignalCard {
    pub schema_version: String,
    pub mode: ProposalMode,
    pub identity: SignalCardIdentity,
    pub instrument: SignalCardInstrument,
    pub account: SignalCardAccount,
    pub entry: SignalCardEntry,
    pub exit: SignalCardExit,
    pub sizing: SignalCardSizing,
    pub risk_and_cost: SignalCardRiskAndCost,
    pub budget: SignalCardBudget,
    pub rationale: SignalCardRationale,
    pub track_record: SignalCardTrackRecord,
    pub decision: SignalCardDecision,
}

/// Hypothetical Trade Proposal wrapper per account (ARCHITECTURE Bab 3, B-06).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HypotheticalTradeProposal {
    pub schema_version: String,
    pub mode: ProposalMode,
    pub signal_id: String,
    pub account_id: String,
    pub account_currency: String,
    pub rules_version: String,
    pub rules_sha256: String,
    pub cost_model_version: String,
    pub cost_model_sha256: String,
    pub card: SignalCard,
}

/// Internal read-only view unifying `PortfolioRiskAssessment` (when present) and
/// `Tier1RiskAssessment` without recomputing any numbers.
struct EffectiveRiskView<'a> {
    decision: RiskDecision,
    account_currency: &'a str,
    rules_version: &'a str,
    rules_sha256: &'a str,
    cost_model_version: &'a str,
    cost_model_sha256: &'a str,
    lot_size: Decimal,
    margin_required: Decimal,
    margin_utilization_after_pct: Decimal,
    planned_risk: Decimal,
    stressed_risk: Decimal,
    entry_cost_total: Decimal,
    exit_cost_at_sl_total: Decimal,
    roundtrip_cost_at_tp_total: Decimal,
    net_tp: Decimal,
    net_rr: Decimal,
    breakeven_winrate: Option<Decimal>,
    reason_codes: &'a [String],
    reasons: &'a [String],
}

impl<'a> EffectiveRiskView<'a> {
    fn from_input(input: &'a AccountRiskInput) -> Self {
        if let Some(port) = &input.portfolio {
            Self {
                decision: port.decision,
                account_currency: &port.account_currency,
                rules_version: &port.rules_version,
                rules_sha256: &port.rules_sha256,
                cost_model_version: &port.cost_model_version,
                cost_model_sha256: &port.cost_model_sha256,
                lot_size: port.lot_size,
                margin_required: port.margin_required,
                margin_utilization_after_pct: port.margin_utilization_after_pct,
                planned_risk: port.planned_risk,
                stressed_risk: port.stressed_risk,
                entry_cost_total: port.entry_cost_total,
                exit_cost_at_sl_total: port.exit_cost_at_sl_total,
                roundtrip_cost_at_tp_total: port.roundtrip_cost_at_tp_total,
                net_tp: port.net_tp,
                net_rr: port.net_rr,
                breakeven_winrate: port.breakeven_winrate,
                reason_codes: &port.reason_codes,
                reasons: &port.reasons,
            }
        } else {
            let t1 = &input.tier1;
            Self {
                decision: t1.decision,
                account_currency: &t1.account_currency,
                rules_version: &t1.rules_version,
                rules_sha256: &t1.rules_sha256,
                cost_model_version: &t1.cost_model_version,
                cost_model_sha256: &t1.cost_model_sha256,
                lot_size: t1.lot_size,
                margin_required: t1.margin_required,
                margin_utilization_after_pct: t1.margin_utilization_after_pct,
                planned_risk: t1.planned_risk,
                stressed_risk: t1.stressed_risk,
                entry_cost_total: t1.entry_cost_total,
                exit_cost_at_sl_total: t1.exit_cost_at_sl_total,
                roundtrip_cost_at_tp_total: t1.roundtrip_cost_at_tp_total,
                net_tp: t1.net_tp,
                net_rr: t1.net_rr,
                breakeven_winrate: t1.breakeven_winrate,
                reason_codes: &t1.reason_codes,
                reasons: &t1.reasons,
            }
        }
    }
}

fn require_non_empty(value: &str, field: &'static str) -> Result<(), SignalCardError> {
    if value.trim().is_empty() {
        Err(SignalCardError::EmptyField(field))
    } else {
        Ok(())
    }
}

fn validate_card_field_reason<T>(
    field: &CardField<T>,
    name: &'static str,
) -> Result<(), SignalCardError> {
    if let Some(reason) = field.reason() {
        if reason.trim().is_empty() {
            return Err(SignalCardError::EmptyReason(name));
        }
    }
    Ok(())
}

fn validate_inputs(
    signal: &SignalCardSignal,
    spec: &InstrumentRiskSpec,
    venue: &str,
    accounts: &[AccountRiskInput],
) -> Result<(), SignalCardError> {
    require_non_empty(&signal.signal_id, "signal_id")?;
    require_non_empty(&signal.strategy_id, "strategy_id")?;
    require_non_empty(&signal.strategy_version, "strategy_version")?;
    require_non_empty(&signal.engine_version, "engine_version")?;
    require_non_empty(&spec.canonical_instrument, "canonical_instrument")?;
    require_non_empty(venue, "venue")?;

    if let (Some(low), Some(high)) = (signal.entry_zone_low, signal.entry_zone_high) {
        if low > high {
            return Err(SignalCardError::InvalidEntryZone { low, high });
        }
    }
    if let Some(secs) = signal.timeout_seconds {
        if secs <= 0 {
            return Err(SignalCardError::InvalidTimeout(secs));
        }
    }
    if accounts.is_empty() {
        return Err(SignalCardError::EmptyAccountList);
    }

    let mut seen_accounts = BTreeSet::new();
    for acct in accounts {
        require_non_empty(&acct.provider, "provider")?;
        require_non_empty(&acct.account_id, "account_id")?;
        require_non_empty(&acct.tier1.account_currency, "account_currency")?;

        if !seen_accounts.insert(acct.account_id.clone()) {
            return Err(SignalCardError::DuplicateAccountId(acct.account_id.clone()));
        }
        if acct.tier1.account_id != acct.account_id {
            return Err(SignalCardError::AccountMismatch {
                field: "tier1.account_id",
                expected: acct.account_id.clone(),
                actual: acct.tier1.account_id.clone(),
            });
        }
        if let Some(port) = &acct.portfolio {
            if port.account_id != acct.account_id {
                return Err(SignalCardError::AccountMismatch {
                    field: "portfolio.account_id",
                    expected: acct.account_id.clone(),
                    actual: port.account_id.clone(),
                });
            }
            if !port
                .account_currency
                .eq_ignore_ascii_case(&acct.tier1.account_currency)
            {
                return Err(SignalCardError::AccountMismatch {
                    field: "portfolio.account_currency",
                    expected: acct.tier1.account_currency.clone(),
                    actual: port.account_currency.clone(),
                });
            }
        }
        validate_card_field_reason(&acct.cost_breakdown.spread, "cost_breakdown.spread")?;
        validate_card_field_reason(&acct.cost_breakdown.commission, "cost_breakdown.commission")?;
        validate_card_field_reason(&acct.cost_breakdown.swap, "cost_breakdown.swap")?;
    }

    Ok(())
}

/// Builds one hypothetical Trade Proposal (containing its `SignalCard`) per account from one
/// research signal, instrument risk spec, and per-account risk/event assessments.
pub fn build_trade_proposals(
    signal: &SignalCardSignal,
    spec: &InstrumentRiskSpec,
    venue: &str,
    accounts: &[AccountRiskInput],
) -> Result<Vec<HypotheticalTradeProposal>, SignalCardError> {
    validate_inputs(signal, spec, venue, accounts)?;

    let mut out = Vec::with_capacity(accounts.len());
    for acct in accounts {
        let view = EffectiveRiskView::from_input(acct);
        let card = build_single_card(signal, spec, venue, acct, &view);
        out.push(HypotheticalTradeProposal {
            schema_version: TRADE_PROPOSAL_SCHEMA_VERSION.to_string(),
            mode: ProposalMode::Hypothetical,
            signal_id: signal.signal_id.clone(),
            account_id: acct.account_id.clone(),
            account_currency: view.account_currency.to_string(),
            rules_version: view.rules_version.to_string(),
            rules_sha256: view.rules_sha256.to_string(),
            cost_model_version: view.cost_model_version.to_string(),
            cost_model_sha256: view.cost_model_sha256.to_string(),
            card,
        });
    }
    Ok(out)
}

/// Convenience helper returning just the per-account `SignalCard` list.
pub fn build_signal_cards(
    signal: &SignalCardSignal,
    spec: &InstrumentRiskSpec,
    venue: &str,
    accounts: &[AccountRiskInput],
) -> Result<Vec<SignalCard>, SignalCardError> {
    Ok(build_trade_proposals(signal, spec, venue, accounts)?
        .into_iter()
        .map(|p| p.card)
        .collect())
}

fn build_single_card(
    signal: &SignalCardSignal,
    spec: &InstrumentRiskSpec,
    venue: &str,
    acct: &AccountRiskInput,
    view: &EffectiveRiskView<'_>,
) -> SignalCard {
    let is_candidate = signal.research_decision == ResearchDecision::SignalCandidate;
    let is_signal_reversal = signal.exit_kind == Some(ExitKind::SignalReversal);
    let risk_sized =
        is_candidate && matches!(view.decision, RiskDecision::Allow | RiskDecision::Reduce);
    let event_ok = matches!(
        acct.event.event_decision,
        EventDecision::Clear | EventDecision::Warning
    );
    let overall_eligible = risk_sized && event_ok;

    let not_sized_reason = if !is_candidate {
        format!(
            "research_abstained_no_position_sized ({})",
            signal.research_decision.as_str()
        )
    } else {
        format!(
            "risk_not_approved_no_position_sized ({})",
            view.decision.as_str()
        )
    };

    // 1. Identitas
    let valid_until = match signal.valid_until {
        Some(ts) => CardField::available(ts),
        None if !is_candidate => CardField::not_applicable(format!(
            "research_abstained ({})",
            signal.research_decision.as_str()
        )),
        None => CardField::unavailable("signal_valid_until_not_provided"),
    };
    let identity = SignalCardIdentity {
        signal_id: signal.signal_id.clone(),
        signal_time: signal.signal_time,
        strategy_id: signal.strategy_id.clone(),
        strategy_version: signal.strategy_version.clone(),
        engine_version: signal.engine_version.clone(),
        promotion_status: signal.promotion_status,
        instrument_origin: signal.instrument_origin,
        valid_until,
    };

    // 2. Instrumen
    let instrument = SignalCardInstrument {
        canonical_instrument: spec.canonical_instrument.clone(),
        market_class: spec.asset_class,
        venue: venue.to_string(),
    };

    // 3. Provider dan akun
    let account = SignalCardAccount {
        provider: acct.provider.clone(),
        account_id: acct.account_id.clone(),
        account_currency: view.account_currency.to_string(),
        automation_level: acct.automation_level,
    };

    // 4. Entry
    let entry_zone = match (signal.entry_zone_low, signal.entry_zone_high) {
        (Some(low), Some(high)) => CardField::available(PriceZone { low, high }),
        _ if !is_candidate => CardField::not_applicable(format!(
            "research_abstained ({})",
            signal.research_decision.as_str()
        )),
        _ => CardField::unavailable("entry_zone_not_provided"),
    };
    let entry = SignalCardEntry {
        direction: option_to_card_field(
            signal.direction,
            is_candidate,
            signal.research_decision,
            "direction_not_provided",
        ),
        entry_mode: option_to_card_field(
            signal.entry_mode,
            is_candidate,
            signal.research_decision,
            "entry_mode_not_provided",
        ),
        entry_zone,
        worst_entry_price: option_to_card_field(
            signal.entry_worst,
            is_candidate,
            signal.research_decision,
            "worst_entry_price_not_provided",
        ),
    };

    // 5. Exit
    let take_profit = if !is_candidate {
        CardField::not_applicable(format!(
            "research_abstained ({})",
            signal.research_decision.as_str()
        ))
    } else if is_signal_reversal {
        CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_FIXED_TP)
    } else {
        match signal.take_profit {
            Some(tp) => CardField::available(tp),
            None => CardField::unavailable("take_profit_not_provided"),
        }
    };
    let timeout_seconds = match signal.timeout_seconds {
        Some(t) => CardField::available(t),
        None if !is_candidate => CardField::not_applicable(format!(
            "research_abstained ({})",
            signal.research_decision.as_str()
        )),
        None => CardField::unavailable("timeout_seconds_not_provided"),
    };
    let trailing_or_partial = match signal
        .trailing_or_partial
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(desc) => CardField::available(desc.to_string()),
        None => CardField::not_applicable(REASON_NO_TRAILING_OR_PARTIAL_ACTIVE),
    };
    let exit = SignalCardExit {
        exit_kind: option_to_card_field(
            signal.exit_kind,
            is_candidate,
            signal.research_decision,
            "exit_kind_not_provided",
        ),
        stop_loss: option_to_card_field(
            signal.stop_loss,
            is_candidate,
            signal.research_decision,
            "stop_loss_not_provided",
        ),
        take_profit,
        timeout_seconds,
        trailing_or_partial,
    };

    // 6. Ukuran
    let lot_size = if risk_sized {
        CardField::available(view.lot_size)
    } else {
        CardField::not_applicable(not_sized_reason.clone())
    };
    let margin_required = if risk_sized {
        CardField::available(view.margin_required)
    } else {
        CardField::not_applicable(not_sized_reason.clone())
    };
    let margin_utilization_after_pct = if acct.equity > Decimal::ZERO {
        CardField::available(view.margin_utilization_after_pct)
    } else {
        CardField::unavailable("account_equity_non_positive")
    };
    let margin_limit_used_pct = if acct.equity > Decimal::ZERO
        && acct.max_margin_utilization_pct > Decimal::ZERO
    {
        CardField::available(view.margin_utilization_after_pct / acct.max_margin_utilization_pct)
    } else {
        CardField::unavailable("account_equity_or_margin_cap_non_positive")
    };
    let sizing = SignalCardSizing {
        lot_size,
        margin_required,
        margin_utilization_after_pct,
        margin_limit_used_pct,
    };

    // 7. Risiko dan biaya
    let planned_risk_amount = if risk_sized {
        CardField::available(view.planned_risk)
    } else {
        CardField::not_applicable(not_sized_reason.clone())
    };
    let planned_risk_pct = if !risk_sized {
        CardField::not_applicable(not_sized_reason.clone())
    } else if acct.equity > Decimal::ZERO {
        CardField::available(view.planned_risk / acct.equity)
    } else {
        CardField::unavailable("account_equity_non_positive")
    };
    let stressed_risk_amount = if risk_sized {
        CardField::available(view.stressed_risk)
    } else {
        CardField::not_applicable(not_sized_reason.clone())
    };
    let stressed_risk_pct = if !risk_sized {
        CardField::not_applicable(not_sized_reason.clone())
    } else if acct.equity > Decimal::ZERO {
        CardField::available(view.stressed_risk / acct.equity)
    } else {
        CardField::unavailable("account_equity_non_positive")
    };
    let entry_cost_total = if risk_sized {
        CardField::available(view.entry_cost_total)
    } else {
        CardField::not_applicable(not_sized_reason.clone())
    };
    let exit_cost_at_sl_total = if risk_sized {
        CardField::available(view.exit_cost_at_sl_total)
    } else {
        CardField::not_applicable(not_sized_reason.clone())
    };

    let (roundtrip_cost_at_tp_total, net_tp, net_rr, breakeven_winrate, signal_reversal_substitute) =
        if is_signal_reversal {
            let sub = match signal
                .signal_reversal_substitute
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(v) => CardField::available(v.to_string()),
                None => CardField::unavailable(REASON_OD21_SUBSTITUTE_UNAVAILABLE),
            };
            (
                CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_FIXED_TP),
                CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_FIXED_TP),
                CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_NET_RR),
                CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_NET_RR),
                sub,
            )
        } else if !risk_sized {
            (
                CardField::not_applicable(not_sized_reason.clone()),
                CardField::not_applicable(not_sized_reason.clone()),
                CardField::not_applicable(not_sized_reason.clone()),
                CardField::not_applicable(not_sized_reason.clone()),
                CardField::not_applicable(REASON_FIXED_TARGET_USES_NET_RR),
            )
        } else {
            let breakeven = match view.breakeven_winrate {
                Some(bw) => CardField::available(bw),
                None => CardField::unavailable("breakeven_winrate_unavailable_from_assessment"),
            };
            (
                CardField::available(view.roundtrip_cost_at_tp_total),
                CardField::available(view.net_tp),
                CardField::available(view.net_rr),
                breakeven,
                CardField::not_applicable(REASON_FIXED_TARGET_USES_NET_RR),
            )
        };

    let risk_and_cost = SignalCardRiskAndCost {
        planned_risk_amount,
        planned_risk_pct,
        stressed_risk_amount,
        stressed_risk_pct,
        spread_cost: acct.cost_breakdown.spread.clone(),
        commission_cost: acct.cost_breakdown.commission.clone(),
        swap_cost: acct.cost_breakdown.swap.clone(),
        entry_cost_total,
        exit_cost_at_sl_total,
        roundtrip_cost_at_tp_total,
        net_tp,
        net_rr,
        breakeven_winrate,
        signal_reversal_substitute,
    };

    // 8. Budget
    let remaining_daily_risk_budget = match &acct.portfolio {
        Some(port) if port.daily_loss.status == DailyLossStatus::Unknown => {
            CardField::unavailable(REASON_DAILY_LOSS_STATUS_UNKNOWN)
        }
        Some(port) => CardField::available(port.daily_loss.remaining_hard_capacity),
        None => CardField::unavailable(REASON_PORTFOLIO_ASSESSMENT_NOT_PROVIDED),
    };
    let remaining_margin_limit = if acct.equity > Decimal::ZERO
        && acct.max_margin_utilization_pct > Decimal::ZERO
    {
        let remaining_pct = (acct.max_margin_utilization_pct - view.margin_utilization_after_pct)
            .max(Decimal::ZERO);
        CardField::available(acct.equity * remaining_pct)
    } else {
        CardField::unavailable("account_equity_or_margin_cap_non_positive")
    };
    let budget = SignalCardBudget {
        remaining_daily_risk_budget,
        remaining_margin_limit,
    };

    // 9. Alasan
    let supporting_evidence = if signal.supporting_evidence.is_empty() {
        CardField::unavailable("no_supporting_evidence_recorded")
    } else {
        CardField::available(signal.supporting_evidence.clone())
    };
    let opposing_evidence = if signal.opposing_evidence.is_empty() {
        CardField::unavailable("no_opposing_evidence_recorded")
    } else {
        CardField::available(signal.opposing_evidence.clone())
    };
    let market_condition = match signal
        .market_condition
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(cond) => CardField::available(cond.to_string()),
        None => CardField::unavailable("market_condition_not_provided"),
    };
    let nearest_event = match signal
        .nearest_event
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(ev) => CardField::available(ev.to_string()),
        None => CardField::unavailable(format!(
            "nearest_event_unavailable (macro_calendar={})",
            acct.event.macro_calendar_status
        )),
    };
    let rationale = SignalCardRationale {
        supporting_evidence,
        opposing_evidence,
        market_condition,
        nearest_event,
    };

    // 10. Rekam jejak (always unavailable until C-05)
    let track_record = SignalCardTrackRecord {
        sample_count: CardField::unavailable(REASON_SAKSI_TRACK_RECORD_UNAVAILABLE),
        expectancy: CardField::unavailable(REASON_SAKSI_TRACK_RECORD_UNAVAILABLE),
        period: CardField::unavailable(REASON_SAKSI_TRACK_RECORD_UNAVAILABLE),
    };

    // 11. Keputusan
    let rejection_reasons = if overall_eligible {
        CardField::not_applicable(REASON_PROPOSAL_NOT_REJECTED)
    } else {
        let mut combined = Vec::new();
        if !is_candidate {
            if let Some(reason) = signal
                .abstain_reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                combined.push(format!("research: {reason}"));
            } else {
                combined.push(format!("research: {}", signal.research_decision.as_str()));
            }
        }
        if !event_ok {
            if acct.event.reasons.is_empty() {
                combined.push(format!("event: {}", acct.event.event_decision.as_str()));
            } else {
                for r in &acct.event.reasons {
                    combined.push(format!("event: {r}"));
                }
            }
        }
        if matches!(view.decision, RiskDecision::Reject | RiskDecision::Halt) {
            if view.reasons.is_empty() {
                combined.push(format!("risk: {}", view.decision.as_str()));
            } else {
                for r in view.reasons {
                    combined.push(format!("risk: {r}"));
                }
            }
        }
        CardField::available(combined)
    };
    let decision = SignalCardDecision {
        research_decision: signal.research_decision,
        event_decision: acct.event.event_decision,
        risk_decision: view.decision,
        overall_eligible,
        rejection_reasons,
        event_reasons: acct.event.reasons.clone(),
        risk_reason_codes: view.reason_codes.to_vec(),
        risk_reasons: view.reasons.to_vec(),
    };

    SignalCard {
        schema_version: SIGNAL_CARD_SCHEMA_VERSION.to_string(),
        mode: ProposalMode::Hypothetical,
        identity,
        instrument,
        account,
        entry,
        exit,
        sizing,
        risk_and_cost,
        budget,
        rationale,
        track_record,
        decision,
    }
}

fn option_to_card_field<T>(
    value: Option<T>,
    is_candidate: bool,
    research_decision: ResearchDecision,
    missing_reason: &'static str,
) -> CardField<T> {
    match value {
        Some(v) => CardField::available(v),
        None if !is_candidate => CardField::not_applicable(format!(
            "research_abstained ({})",
            research_decision.as_str()
        )),
        None => CardField::unavailable(missing_reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portfolio::{
        evaluate_portfolio_risk, AccountPortfolioSnapshot, CostModels, DailyStopState,
        PortfolioProposal, PortfolioRiskRequest,
    };
    use crate::tier1::{evaluate_tier1_risk_for_unit_test, AccountRiskSnapshot, Tier1Proposal};
    use aiges_domain::config::{
        load_cost_model_from_str, load_gap_profile_config_from_str, load_gap_profile_v2_from_str,
        load_tier1_master_rules_from_str, load_tier1_master_rules_v2_from_str,
        GapProfileAccessMode,
    };
    use aiges_domain::{FxRateQuote, MarketClass};
    use chrono::NaiveDate;
    use rust_decimal_macros::dec;
    use serde_json::Value;
    use std::collections::BTreeMap;

    const RULES_V1_TOML: &str =
        include_str!("../../../config/master_rules.tier1_exploratory_v0_1.toml");
    const RULES_V2_TOML: &str =
        include_str!("../../../config/master_rules.tier1_exploratory_v0_2.toml");
    const FX_COST_TOML: &str = include_str!("../../../config/cost_model.fx_exploratory_v0_1.toml");
    const GAP_V1_TOML: &str = include_str!("../../../config/gap_profile.synthetic_test_v0_1.toml");
    const GAP_V2_TOML: &str = include_str!("../../../config/gap_profile.exness_fx_h1_v0_2.toml");

    fn dt(s: &str) -> DateTime<Utc> {
        aiges_domain::utc_from_text(s).expect("valid UTC timestamp")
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

    fn fx_usd_idr_quote(as_of: DateTime<Utc>) -> FxRateQuote {
        FxRateQuote {
            base_currency: "USD".to_string(),
            quote_currency: "IDR".to_string(),
            rate: dec!(16_000),
            as_of_utc: as_of,
            max_age_seconds: 300,
            source: "synthetic_fx_feed".to_string(),
        }
    }

    fn clear_event() -> EventAssessment {
        EventAssessment {
            event_decision: EventDecision::Clear,
            trading_calendar_status: "venue_calendar_open".to_string(),
            macro_calendar_status: "deferred_no_provider".to_string(),
            news_metadata_status: "optional_not_loaded".to_string(),
            reasons: vec!["venue calendar open, no shock detected".to_string()],
        }
    }

    fn lockout_event() -> EventAssessment {
        EventAssessment {
            event_decision: EventDecision::Lockout,
            trading_calendar_status: "venue_calendar_holiday".to_string(),
            macro_calendar_status: "deferred_no_provider".to_string(),
            news_metadata_status: "optional_not_loaded".to_string(),
            reasons: vec!["2026-12-25 venue holiday lockout".to_string()],
        }
    }

    fn sample_long_signal(t: DateTime<Utc>) -> SignalCardSignal {
        SignalCardSignal {
            signal_id: "sig-eurusd-20261222-01".to_string(),
            signal_time: t,
            strategy_id: "ewmac_16_64".to_string(),
            strategy_version: "0.1.0-exploratory".to_string(),
            engine_version: "aiges-worker-0.1.0".to_string(),
            promotion_status: StrategyPromotionStatus::Research,
            instrument_origin: InstrumentOrigin::Discovery,
            valid_until: Some(dt("2026-12-23T12:00:00Z")),
            research_decision: ResearchDecision::SignalCandidate,
            abstain_reason: None,
            direction: Some(Direction::Long),
            entry_mode: Some(EntryMode::WaitLimitLevel),
            entry_zone_low: Some(dec!(1.0995)),
            entry_zone_high: Some(dec!(1.1000)),
            entry_worst: Some(dec!(1.1000)),
            stop_loss: Some(dec!(1.0950)),
            take_profit: Some(dec!(1.1150)),
            exit_kind: Some(ExitKind::TpSl),
            timeout_seconds: Some(86_400),
            trailing_or_partial: None,
            supporting_evidence: vec![EvidenceItem {
                layer: "trend".to_string(),
                summary: "EWMAC 16/64 positive slope".to_string(),
                observed_value: "+1.42".to_string(),
            }],
            opposing_evidence: vec![EvidenceItem {
                layer: "volatility".to_string(),
                summary: "Elevated London open spread".to_string(),
                observed_value: "1.2 pips".to_string(),
            }],
            market_condition: Some("uptrend_normal_vol".to_string()),
            nearest_event: None,
            signal_reversal_substitute: None,
        }
    }

    fn eval_two_accounts_real_risk(
        t: DateTime<Utc>,
    ) -> (
        SignalCardSignal,
        InstrumentRiskSpec,
        Vec<AccountRiskInput>,
        PortfolioRiskAssessment,
        PortfolioRiskAssessment,
    ) {
        let rules_v1 = load_tier1_master_rules_from_str(RULES_V1_TOML).unwrap();
        let rules_v2 = load_tier1_master_rules_v2_from_str(RULES_V2_TOML).unwrap();
        let cm = load_cost_model_from_str(FX_COST_TOML).unwrap();
        let gp_v1 = load_gap_profile_config_from_str(GAP_V1_TOML).unwrap();
        let gp_v2 = load_gap_profile_v2_from_str(GAP_V2_TOML).unwrap();
        let spec = eurusd_spec();
        let cost_models: CostModels = BTreeMap::from([("EURUSD".to_string(), cm.clone())]);
        let fx_rates = vec![fx_usd_idr_quote(t)];
        let day = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();

        let prop = Tier1Proposal {
            canonical_instrument: "EURUSD".to_string(),
            direction: Direction::Long,
            entry_worst: dec!(1.1000),
            stop_loss: dec!(1.0950),
            take_profit: Some(dec!(1.1150)),
            exit_kind: ExitKind::TpSl,
            bid: Some(dec!(1.0999)),
            ask: Some(dec!(1.1001)),
            decision_time: t,
        };

        // Account A: demo USD account with $10,000 equity (no raw broker account number)
        let snap_usd = AccountRiskSnapshot {
            account_id: "acct_demo_usd_alpha".to_string(),
            account_currency: "USD".to_string(),
            equity: dec!(10_000),
            margin_used: dec!(500),
            open_positions: vec![],
        };
        let t1_usd = evaluate_tier1_risk_for_unit_test(
            &prop,
            &spec,
            &snap_usd,
            &rules_v1,
            &cm,
            Some(&gp_v1),
            &fx_rates,
        );
        let req_usd = PortfolioRiskRequest {
            proposal: PortfolioProposal {
                tier1: prop.clone(),
                spec: spec.clone(),
                max_holding_horizon_seconds: 14_400,
                venue_id: None,
            },
            account: AccountPortfolioSnapshot {
                account_id: "acct_demo_usd_alpha".to_string(),
                account_currency: "USD".to_string(),
                equity_now: dec!(9_950),
                equity_day_start: dec!(10_000),
                margin_used: dec!(500),
                open_positions: vec![],
                as_of_utc: t,
                max_age_seconds: 60,
            },
            trading_day: day,
            daily_stop: DailyStopState::new(day),
        };
        let port_usd = evaluate_portfolio_risk(
            &req_usd,
            &rules_v2,
            &cost_models,
            std::slice::from_ref(&gp_v2),
            &[],
            &fx_rates,
            GapProfileAccessMode::Production,
        )
        .expect("portfolio risk USD must succeed");

        // Account B: demo IDR account with 250,000,000 IDR equity (different currency & equity)
        let snap_idr = AccountRiskSnapshot {
            account_id: "acct_demo_idr_beta".to_string(),
            account_currency: "IDR".to_string(),
            equity: dec!(250_000_000),
            margin_used: dec!(10_000_000),
            open_positions: vec![],
        };
        let t1_idr = evaluate_tier1_risk_for_unit_test(
            &prop,
            &spec,
            &snap_idr,
            &rules_v1,
            &cm,
            Some(&gp_v1),
            &fx_rates,
        );
        let req_idr = PortfolioRiskRequest {
            proposal: PortfolioProposal {
                tier1: prop,
                spec: spec.clone(),
                max_holding_horizon_seconds: 14_400,
                venue_id: None,
            },
            account: AccountPortfolioSnapshot {
                account_id: "acct_demo_idr_beta".to_string(),
                account_currency: "IDR".to_string(),
                equity_now: dec!(248_000_000),
                equity_day_start: dec!(250_000_000),
                margin_used: dec!(10_000_000),
                open_positions: vec![],
                as_of_utc: t,
                max_age_seconds: 60,
            },
            trading_day: day,
            daily_stop: DailyStopState::new(day),
        };
        let port_idr = evaluate_portfolio_risk(
            &req_idr,
            &rules_v2,
            &cost_models,
            &[gp_v2],
            &[],
            &fx_rates,
            GapProfileAccessMode::Production,
        )
        .expect("portfolio risk IDR must succeed");

        let accounts = vec![
            AccountRiskInput {
                provider: "exness_demo".to_string(),
                account_id: "acct_demo_usd_alpha".to_string(),
                automation_level: AutomationLevel::default(),
                equity: dec!(9_950),
                max_margin_utilization_pct: rules_v2.max_margin_utilization_pct,
                tier1: t1_usd,
                portfolio: Some(port_usd.clone()),
                cost_breakdown: AccountCostBreakdown {
                    spread: CardField::available(dec!(20)),
                    commission: CardField::available(dec!(7)),
                    swap: CardField::available(port_usd.swap_stress_proposal),
                },
                event: clear_event(),
            },
            AccountRiskInput {
                provider: "exness_demo".to_string(),
                account_id: "acct_demo_idr_beta".to_string(),
                automation_level: AutomationLevel::default(),
                equity: dec!(248_000_000),
                max_margin_utilization_pct: rules_v2.max_margin_utilization_pct,
                tier1: t1_idr,
                portfolio: Some(port_idr.clone()),
                cost_breakdown: AccountCostBreakdown {
                    spread: CardField::available(dec!(320_000)),
                    commission: CardField::available(dec!(112_000)),
                    swap: CardField::available(port_idr.swap_stress_proposal),
                },
                event: clear_event(),
            },
        ];

        (sample_long_signal(t), spec, accounts, port_usd, port_idr)
    }

    #[test]
    fn two_accounts_different_equity_and_currency_match_risk_assessments_verbatim() {
        let t = dt("2026-12-22T10:00:00Z");
        let (signal, spec, accounts, port_usd, port_idr) = eval_two_accounts_real_risk(t);
        assert!(matches!(
            port_usd.decision,
            RiskDecision::Allow | RiskDecision::Reduce
        ));
        assert!(matches!(
            port_idr.decision,
            RiskDecision::Allow | RiskDecision::Reduce
        ));
        assert_ne!(port_usd.lot_size, port_idr.lot_size);
        assert_ne!(port_usd.margin_required, port_idr.margin_required);

        let proposals =
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &accounts).expect("must build");
        assert_eq!(proposals.len(), 2);

        // Account A (USD)
        let p_usd = &proposals[0];
        let c_usd = &p_usd.card;
        assert_eq!(p_usd.schema_version, TRADE_PROPOSAL_SCHEMA_VERSION);
        assert_eq!(p_usd.mode, ProposalMode::Hypothetical);
        assert_eq!(c_usd.schema_version, SIGNAL_CARD_SCHEMA_VERSION);
        assert_eq!(c_usd.account.account_id, "acct_demo_usd_alpha");
        assert_eq!(c_usd.account.account_currency, "USD");
        assert_eq!(c_usd.account.automation_level, AutomationLevel::L1);
        assert_eq!(
            c_usd.sizing.lot_size,
            CardField::available(port_usd.lot_size)
        );
        assert_eq!(
            c_usd.sizing.margin_required,
            CardField::available(port_usd.margin_required)
        );
        assert_eq!(
            c_usd.sizing.margin_utilization_after_pct,
            CardField::available(port_usd.margin_utilization_after_pct)
        );
        assert_eq!(
            c_usd.risk_and_cost.planned_risk_amount,
            CardField::available(port_usd.planned_risk)
        );
        assert_eq!(
            c_usd.risk_and_cost.stressed_risk_amount,
            CardField::available(port_usd.stressed_risk)
        );
        assert_eq!(
            c_usd.risk_and_cost.net_tp,
            CardField::available(port_usd.net_tp)
        );
        assert_eq!(
            c_usd.risk_and_cost.net_rr,
            CardField::available(port_usd.net_rr)
        );
        assert_eq!(
            c_usd.budget.remaining_daily_risk_budget,
            CardField::available(port_usd.daily_loss.remaining_hard_capacity)
        );
        assert!(c_usd.decision.overall_eligible);
        assert!(c_usd.decision.rejection_reasons.is_not_applicable());

        // Account B (IDR) — must reflect IDR assessment, never Account A's numbers (catches M1)
        let p_idr = &proposals[1];
        let c_idr = &p_idr.card;
        assert_eq!(c_idr.account.account_id, "acct_demo_idr_beta");
        assert_eq!(c_idr.account.account_currency, "IDR");
        assert_eq!(
            c_idr.sizing.lot_size,
            CardField::available(port_idr.lot_size)
        );
        assert_eq!(
            c_idr.sizing.margin_required,
            CardField::available(port_idr.margin_required)
        );
        assert_eq!(
            c_idr.risk_and_cost.planned_risk_amount,
            CardField::available(port_idr.planned_risk)
        );
        assert_eq!(
            c_idr.risk_and_cost.stressed_risk_amount,
            CardField::available(port_idr.stressed_risk)
        );
        assert_eq!(
            c_idr.budget.remaining_daily_risk_budget,
            CardField::available(port_idr.daily_loss.remaining_hard_capacity)
        );
        assert_ne!(c_usd.sizing.lot_size, c_idr.sizing.lot_size);
        assert_ne!(
            c_usd.budget.remaining_daily_risk_budget,
            c_idr.budget.remaining_daily_risk_budget
        );
        assert_ne!(
            c_usd.budget.remaining_margin_limit,
            c_idr.budget.remaining_margin_limit
        );

        // Order independence: reversing input slice yields identical cards per account_id
        let reversed = vec![accounts[1].clone(), accounts[0].clone()];
        let rev_proposals =
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &reversed).expect("must build");
        assert_eq!(rev_proposals[0], proposals[1]);
        assert_eq!(rev_proposals[1], proposals[0]);
    }

    #[test]
    fn json_contains_every_prd_7_10_field_and_no_missing_or_blank_reasons() {
        let t = dt("2026-12-22T10:00:00Z");
        let (signal, spec, accounts, _, _) = eval_two_accounts_real_risk(t);
        let cards = build_signal_cards(&signal, &spec, "EXNESS_OTC", &accounts).unwrap();
        let val = serde_json::to_value(&cards[0]).expect("serialize to JSON");
        let obj = val.as_object().expect("top-level JSON object");

        // Exact top-level keys (catches M4 if any section is removed)
        let expected_top: BTreeSet<&str> = [
            "schema_version",
            "mode",
            "identity",
            "instrument",
            "account",
            "entry",
            "exit",
            "sizing",
            "risk_and_cost",
            "budget",
            "rationale",
            "track_record",
            "decision",
        ]
        .into_iter()
        .collect();
        let actual_top: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
        assert_eq!(
            actual_top, expected_top,
            "top-level SignalCard fields changed"
        );

        // Exact keys per section matching PRD Bab 7.10 table
        let section_expectations: &[(&str, &[&str])] = &[
            (
                "identity",
                &[
                    "signal_id",
                    "signal_time",
                    "strategy_id",
                    "strategy_version",
                    "engine_version",
                    "promotion_status",
                    "instrument_origin",
                    "valid_until",
                ],
            ),
            (
                "instrument",
                &["canonical_instrument", "market_class", "venue"],
            ),
            (
                "account",
                &[
                    "provider",
                    "account_id",
                    "account_currency",
                    "automation_level",
                ],
            ),
            (
                "entry",
                &["direction", "entry_mode", "entry_zone", "worst_entry_price"],
            ),
            (
                "exit",
                &[
                    "exit_kind",
                    "stop_loss",
                    "take_profit",
                    "timeout_seconds",
                    "trailing_or_partial",
                ],
            ),
            (
                "sizing",
                &[
                    "lot_size",
                    "margin_required",
                    "margin_utilization_after_pct",
                    "margin_limit_used_pct",
                ],
            ),
            (
                "risk_and_cost",
                &[
                    "planned_risk_amount",
                    "planned_risk_pct",
                    "stressed_risk_amount",
                    "stressed_risk_pct",
                    "spread_cost",
                    "commission_cost",
                    "swap_cost",
                    "entry_cost_total",
                    "exit_cost_at_sl_total",
                    "roundtrip_cost_at_tp_total",
                    "net_tp",
                    "net_rr",
                    "breakeven_winrate",
                    "signal_reversal_substitute",
                ],
            ),
            (
                "budget",
                &["remaining_daily_risk_budget", "remaining_margin_limit"],
            ),
            (
                "rationale",
                &[
                    "supporting_evidence",
                    "opposing_evidence",
                    "market_condition",
                    "nearest_event",
                ],
            ),
            ("track_record", &["sample_count", "expectancy", "period"]),
            (
                "decision",
                &[
                    "research_decision",
                    "event_decision",
                    "risk_decision",
                    "overall_eligible",
                    "rejection_reasons",
                    "event_reasons",
                    "risk_reason_codes",
                    "risk_reasons",
                ],
            ),
        ];

        for (section, expected_keys) in section_expectations {
            let sec_obj = obj
                .get(*section)
                .and_then(Value::as_object)
                .unwrap_or_else(|| panic!("missing section `{section}`"));
            let actual: BTreeSet<&str> = sec_obj.keys().map(String::as_str).collect();
            let expected: BTreeSet<&str> = expected_keys.iter().copied().collect();
            assert_eq!(actual, expected, "section `{section}` keys mismatch");
        }

        // Verify every CardField object has either available+value or unavailable/not_applicable+non-empty reason
        fn assert_card_fields_valid(v: &Value, path: &str) {
            if let Some(map) = v.as_object() {
                if let Some(status) = map.get("status").and_then(Value::as_str) {
                    match status {
                        "available" => {
                            assert!(
                                map.contains_key("value"),
                                "CardField at {path} is available without value"
                            );
                        }
                        "unavailable" | "not_applicable" => {
                            let reason = map
                                .get("reason")
                                .and_then(Value::as_str)
                                .unwrap_or_else(|| panic!("CardField at {path} missing reason"));
                            assert!(
                                !reason.trim().is_empty(),
                                "CardField at {path} has blank reason"
                            );
                        }
                        other => panic!("unexpected CardField status `{other}` at {path}"),
                    }
                    return;
                }
                for (k, child) in map {
                    assert_card_fields_valid(child, &format!("{path}.{k}"));
                }
            }
        }
        assert_card_fields_valid(&val, "SignalCard");

        // Round-trip deserialization preserves exact Decimal precision
        let roundtrip: SignalCard = serde_json::from_value(val).expect("deserialize SignalCard");
        assert_eq!(roundtrip, cards[0]);
    }

    #[test]
    fn missing_portfolio_and_unknown_daily_loss_and_saksi_track_record_are_unavailable_not_zero() {
        let t = dt("2026-12-22T10:00:00Z");
        let (signal, spec, mut accounts, mut port_usd, _) = eval_two_accounts_real_risk(t);

        // Case 1: without portfolio assessment -> remaining_daily_risk_budget is Unavailable (catches M2)
        accounts[0].portfolio = None;
        let cards_no_port =
            build_signal_cards(&signal, &spec, "EXNESS_OTC", &accounts[0..1]).unwrap();
        assert_eq!(
            cards_no_port[0].budget.remaining_daily_risk_budget,
            CardField::unavailable(REASON_PORTFOLIO_ASSESSMENT_NOT_PROVIDED)
        );
        assert_eq!(
            cards_no_port[0].sizing.lot_size,
            CardField::available(accounts[0].tier1.lot_size)
        );

        // Case 2: portfolio present, but daily_loss.status == Unknown (where remaining_hard_capacity == 0)
        port_usd.daily_loss.status = DailyLossStatus::Unknown;
        port_usd.daily_loss.remaining_hard_capacity = Decimal::ZERO;
        accounts[0].portfolio = Some(port_usd);
        let cards_unknown =
            build_signal_cards(&signal, &spec, "EXNESS_OTC", &accounts[0..1]).unwrap();
        assert_eq!(
            cards_unknown[0].budget.remaining_daily_risk_budget,
            CardField::unavailable(REASON_DAILY_LOSS_STATUS_UNKNOWN)
        );

        // Case 3: SAKSI track record is ALWAYS unavailable with reason until C-05
        assert_eq!(
            cards_unknown[0].track_record.sample_count,
            CardField::unavailable(REASON_SAKSI_TRACK_RECORD_UNAVAILABLE)
        );
        assert_eq!(
            cards_unknown[0].track_record.expectancy,
            CardField::unavailable(REASON_SAKSI_TRACK_RECORD_UNAVAILABLE)
        );
        assert_eq!(
            cards_unknown[0].track_record.period,
            CardField::unavailable(REASON_SAKSI_TRACK_RECORD_UNAVAILABLE)
        );

        // Case 4: trailing/partial inactive -> NotApplicable with reason
        assert_eq!(
            cards_unknown[0].exit.trailing_or_partial,
            CardField::not_applicable(REASON_NO_TRAILING_OR_PARTIAL_ACTIVE)
        );
    }

    #[test]
    fn rejected_by_risk_or_locked_out_by_event_still_produces_card_with_verdict_and_reasons() {
        let t = dt("2026-12-22T10:00:00Z");
        let rules_v1 = load_tier1_master_rules_from_str(RULES_V1_TOML).unwrap();
        let cm = load_cost_model_from_str(FX_COST_TOML).unwrap();
        let gp_v1 = load_gap_profile_config_from_str(GAP_V1_TOML).unwrap();
        let spec = eurusd_spec();

        // Tight TP gives net RR below min_net_rr -> RiskDecision::Reject
        let prop_bad_rr = Tier1Proposal {
            canonical_instrument: "EURUSD".to_string(),
            direction: Direction::Short,
            entry_worst: dec!(1.1000),
            stop_loss: dec!(1.1050),
            take_profit: Some(dec!(1.0970)),
            exit_kind: ExitKind::TpSl,
            bid: Some(dec!(1.0999)),
            ask: Some(dec!(1.1001)),
            decision_time: t,
        };
        let snap = AccountRiskSnapshot {
            account_id: "acct_demo_usd_short".to_string(),
            account_currency: "USD".to_string(),
            equity: dec!(10_000),
            margin_used: Decimal::ZERO,
            open_positions: vec![],
        };
        let t1_rej = evaluate_tier1_risk_for_unit_test(
            &prop_bad_rr,
            &spec,
            &snap,
            &rules_v1,
            &cm,
            Some(&gp_v1),
            &[],
        );
        assert_eq!(t1_rej.decision, RiskDecision::Reject);

        let mut sig_short = sample_long_signal(t);
        sig_short.direction = Some(Direction::Short);
        sig_short.stop_loss = Some(dec!(1.1050));
        sig_short.take_profit = Some(dec!(1.0970));

        // Account 1: Risk Reject + Event Clear
        // Account 2: Risk Allow + Event Lockout
        let (_, _, ok_accounts, _, _) = eval_two_accounts_real_risk(t);
        let mut acct_event_lockout = ok_accounts[0].clone();
        acct_event_lockout.account_id = "acct_demo_usd_lockout".to_string();
        acct_event_lockout.tier1.account_id = "acct_demo_usd_lockout".to_string();
        if let Some(ref mut p) = acct_event_lockout.portfolio {
            p.account_id = "acct_demo_usd_lockout".to_string();
        }
        acct_event_lockout.event = lockout_event();

        let acct_risk_rej = AccountRiskInput {
            provider: "exness_demo".to_string(),
            account_id: "acct_demo_usd_short".to_string(),
            automation_level: AutomationLevel::L1,
            equity: dec!(10_000),
            max_margin_utilization_pct: rules_v1.max_margin_utilization_pct,
            tier1: t1_rej,
            portfolio: None,
            cost_breakdown: AccountCostBreakdown::unavailable_all("risk_rejected"),
            event: clear_event(),
        };

        let cards = build_signal_cards(
            &sig_short,
            &spec,
            "EXNESS_OTC",
            &[acct_risk_rej, acct_event_lockout],
        )
        .expect("rejected and locked-out signals must still produce cards (catches M3)");
        assert_eq!(cards.len(), 2);

        // Card 0: Risk Reject
        assert_eq!(cards[0].decision.risk_decision, RiskDecision::Reject);
        assert_eq!(cards[0].decision.event_decision, EventDecision::Clear);
        assert!(!cards[0].decision.overall_eligible);
        assert!(cards[0].decision.rejection_reasons.is_available());
        assert!(!cards[0]
            .decision
            .rejection_reasons
            .value()
            .unwrap()
            .is_empty());
        assert!(cards[0].sizing.lot_size.is_not_applicable());
        assert!(cards[0]
            .risk_and_cost
            .planned_risk_amount
            .is_not_applicable());

        // Card 1: Event Lockout (even though Risk passed)
        assert_eq!(cards[1].decision.event_decision, EventDecision::Lockout);
        assert!(!cards[1].decision.overall_eligible);
        let rej_reasons = cards[1].decision.rejection_reasons.value().unwrap();
        assert!(rej_reasons.iter().any(|r| r.contains("holiday lockout")));
    }

    #[test]
    fn signal_reversal_exit_marks_tp_and_net_rr_not_applicable_with_reason() {
        let t = dt("2026-12-22T10:00:00Z");
        let rules_v1 = load_tier1_master_rules_from_str(RULES_V1_TOML).unwrap();
        let cm = load_cost_model_from_str(FX_COST_TOML).unwrap();
        let gp_v1 = load_gap_profile_config_from_str(GAP_V1_TOML).unwrap();
        let spec = eurusd_spec();

        let prop = Tier1Proposal {
            canonical_instrument: "EURUSD".to_string(),
            direction: Direction::Long,
            entry_worst: dec!(1.1000),
            stop_loss: dec!(1.0950),
            take_profit: None,
            exit_kind: ExitKind::SignalReversal,
            bid: Some(dec!(1.0999)),
            ask: Some(dec!(1.1001)),
            decision_time: t,
        };
        let snap = AccountRiskSnapshot {
            account_id: "acct_demo_usd_rev".to_string(),
            account_currency: "USD".to_string(),
            equity: dec!(10_000),
            margin_used: Decimal::ZERO,
            open_positions: vec![],
        };
        let t1 = evaluate_tier1_risk_for_unit_test(
            &prop,
            &spec,
            &snap,
            &rules_v1,
            &cm,
            Some(&gp_v1),
            &[],
        );
        assert_eq!(t1.decision, RiskDecision::Reject);

        let mut sig = sample_long_signal(t);
        sig.exit_kind = Some(ExitKind::SignalReversal);
        sig.take_profit = None;

        let acct = AccountRiskInput {
            provider: "exness_demo".to_string(),
            account_id: "acct_demo_usd_rev".to_string(),
            automation_level: AutomationLevel::L1,
            equity: dec!(10_000),
            max_margin_utilization_pct: rules_v1.max_margin_utilization_pct,
            tier1: t1,
            portfolio: None,
            cost_breakdown: AccountCostBreakdown::unavailable_all("od21_undecided"),
            event: clear_event(),
        };

        let cards = build_signal_cards(&sig, &spec, "EXNESS_OTC", &[acct]).unwrap();
        let card = &cards[0];
        assert_eq!(
            card.exit.exit_kind,
            CardField::available(ExitKind::SignalReversal)
        );
        assert_eq!(
            card.exit.take_profit,
            CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_FIXED_TP)
        );
        assert_eq!(
            card.risk_and_cost.net_tp,
            CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_FIXED_TP)
        );
        assert_eq!(
            card.risk_and_cost.net_rr,
            CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_NET_RR)
        );
        assert_eq!(
            card.risk_and_cost.breakeven_winrate,
            CardField::not_applicable(REASON_SIGNAL_REVERSAL_NO_NET_RR)
        );
        assert_eq!(
            card.risk_and_cost.signal_reversal_substitute,
            CardField::unavailable(REASON_OD21_SUBSTITUTE_UNAVAILABLE)
        );
    }

    #[test]
    fn invalid_or_missing_required_inputs_return_clear_errors() {
        let t = dt("2026-12-22T10:00:00Z");
        let (signal, spec, accounts, _, _) = eval_two_accounts_real_risk(t);

        // Empty signal_id, strategy_id, strategy_version, engine_version, canonical_instrument, venue
        let mut s = signal.clone();
        s.signal_id = "   ".to_string();
        assert_eq!(
            build_trade_proposals(&s, &spec, "EXNESS_OTC", &accounts),
            Err(SignalCardError::EmptyField("signal_id"))
        );
        let mut s = signal.clone();
        s.strategy_id = "".to_string();
        assert_eq!(
            build_trade_proposals(&s, &spec, "EXNESS_OTC", &accounts),
            Err(SignalCardError::EmptyField("strategy_id"))
        );
        let mut s = signal.clone();
        s.strategy_version = "".to_string();
        assert_eq!(
            build_trade_proposals(&s, &spec, "EXNESS_OTC", &accounts),
            Err(SignalCardError::EmptyField("strategy_version"))
        );
        let mut s = signal.clone();
        s.engine_version = " ".to_string();
        assert_eq!(
            build_trade_proposals(&s, &spec, "EXNESS_OTC", &accounts),
            Err(SignalCardError::EmptyField("engine_version"))
        );
        let mut bad_spec = spec.clone();
        bad_spec.canonical_instrument = "".to_string();
        assert_eq!(
            build_trade_proposals(&signal, &bad_spec, "EXNESS_OTC", &accounts),
            Err(SignalCardError::EmptyField("canonical_instrument"))
        );

        // Empty venue
        assert_eq!(
            build_trade_proposals(&signal, &spec, "", &accounts),
            Err(SignalCardError::EmptyField("venue"))
        );

        // Empty account list
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[]),
            Err(SignalCardError::EmptyAccountList)
        );

        // Empty provider, account_id, account_currency
        let mut a = accounts[0].clone();
        a.provider = "".to_string();
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[a]),
            Err(SignalCardError::EmptyField("provider"))
        );
        let mut a = accounts[0].clone();
        a.account_id = "".to_string();
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[a]),
            Err(SignalCardError::EmptyField("account_id"))
        );
        let mut a = accounts[0].clone();
        a.tier1.account_currency = " ".to_string();
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[a]),
            Err(SignalCardError::EmptyField("account_currency"))
        );

        // Duplicate account_id
        let dup = vec![accounts[0].clone(), accounts[0].clone()];
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &dup),
            Err(SignalCardError::DuplicateAccountId(
                "acct_demo_usd_alpha".to_string()
            ))
        );

        // Mismatched tier1.account_id and portfolio.account_id
        let mut mismatch = accounts[0].clone();
        mismatch.tier1.account_id = "other_account".to_string();
        assert!(matches!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[mismatch]),
            Err(SignalCardError::AccountMismatch {
                field: "tier1.account_id",
                ..
            })
        ));
        let mut port_mismatch = accounts[0].clone();
        port_mismatch.portfolio.as_mut().unwrap().account_id = "other_port_acct".to_string();
        assert!(matches!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[port_mismatch]),
            Err(SignalCardError::AccountMismatch {
                field: "portfolio.account_id",
                ..
            })
        ));

        // Mismatched portfolio.account_currency
        let mut ccy_mismatch = accounts[0].clone();
        ccy_mismatch.portfolio.as_mut().unwrap().account_currency = "EUR".to_string();
        assert!(matches!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[ccy_mismatch]),
            Err(SignalCardError::AccountMismatch {
                field: "portfolio.account_currency",
                ..
            })
        ));

        // Invalid entry zone (low > high)
        let mut bad_zone = signal.clone();
        bad_zone.entry_zone_low = Some(dec!(1.1050));
        bad_zone.entry_zone_high = Some(dec!(1.1000));
        assert!(matches!(
            build_trade_proposals(&bad_zone, &spec, "EXNESS_OTC", &accounts),
            Err(SignalCardError::InvalidEntryZone { .. })
        ));

        // Non-positive timeout
        let mut bad_timeout = signal.clone();
        bad_timeout.timeout_seconds = Some(0);
        assert_eq!(
            build_trade_proposals(&bad_timeout, &spec, "EXNESS_OTC", &accounts),
            Err(SignalCardError::InvalidTimeout(0))
        );

        // Blank reasons inside CardField cost breakdown
        let mut blank_reason = accounts[0].clone();
        blank_reason.cost_breakdown.spread = CardField::unavailable("  ");
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[blank_reason]),
            Err(SignalCardError::EmptyReason("cost_breakdown.spread"))
        );
        let mut blank_comm = accounts[0].clone();
        blank_comm.cost_breakdown.commission = CardField::not_applicable("");
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[blank_comm]),
            Err(SignalCardError::EmptyReason("cost_breakdown.commission"))
        );
        let mut blank_swap = accounts[0].clone();
        blank_swap.cost_breakdown.swap = CardField::unavailable("\t");
        assert_eq!(
            build_trade_proposals(&signal, &spec, "EXNESS_OTC", &[blank_swap]),
            Err(SignalCardError::EmptyReason("cost_breakdown.swap"))
        );
    }

    #[test]
    fn abstain_signal_still_produces_card_with_not_applicable_fields_and_abstain_reason() {
        let t = dt("2026-12-22T10:00:00Z");
        let (_, spec, accounts, _, _) = eval_two_accounts_real_risk(t);
        let abstain_sig = SignalCardSignal {
            signal_id: "sig-eurusd-abstain-01".to_string(),
            signal_time: t,
            strategy_id: "ewmac_16_64".to_string(),
            strategy_version: "0.1.0-exploratory".to_string(),
            engine_version: "aiges-worker-0.1.0".to_string(),
            promotion_status: StrategyPromotionStatus::Research,
            instrument_origin: InstrumentOrigin::UserSelected,
            valid_until: None,
            research_decision: ResearchDecision::AbstainNoSetup,
            abstain_reason: Some("forecast below minimum threshold".to_string()),
            direction: None,
            entry_mode: None,
            entry_zone_low: None,
            entry_zone_high: None,
            entry_worst: None,
            stop_loss: None,
            take_profit: None,
            exit_kind: None,
            timeout_seconds: None,
            trailing_or_partial: None,
            supporting_evidence: vec![],
            opposing_evidence: vec![],
            market_condition: None,
            nearest_event: None,
            signal_reversal_substitute: None,
        };
        let cards = build_signal_cards(&abstain_sig, &spec, "EXNESS_OTC", &accounts[0..1]).unwrap();
        let c = &cards[0];
        assert!(!c.decision.overall_eligible);
        assert_eq!(
            c.decision.research_decision,
            ResearchDecision::AbstainNoSetup
        );
        assert!(c.entry.direction.is_not_applicable());
        assert!(c.exit.stop_loss.is_not_applicable());
        assert!(c.sizing.lot_size.is_not_applicable());
        assert!(c.rationale.supporting_evidence.is_unavailable());
        assert!(c.rationale.market_condition.is_unavailable());
        assert!(c.rationale.nearest_event.is_unavailable());
        let reasons = c.decision.rejection_reasons.value().unwrap();
        assert!(reasons
            .iter()
            .any(|r| r.contains("forecast below minimum threshold")));
    }

    #[test]
    fn no_raw_account_numbers_in_cards_and_non_positive_equity_never_panics() {
        let t = dt("2026-12-22T10:00:00Z");
        let (signal, spec, mut accounts, _, _) = eval_two_accounts_real_risk(t);
        let cards = build_signal_cards(&signal, &spec, "EXNESS_OTC", &accounts).unwrap();
        let json = serde_json::to_string_pretty(&cards).unwrap();
        // Verify no long digit-only broker account numbers appear in rendered cards
        for card in &cards {
            assert!(!card.account.account_id.chars().all(|c| c.is_ascii_digit()));
        }
        assert!(json.contains("acct_demo_usd_alpha"));
        assert!(json.contains("acct_demo_idr_beta"));

        // Non-positive equity does not panic on division and marks pct/margin fields unavailable
        accounts[0].equity = Decimal::ZERO;
        let zero_eq_cards =
            build_signal_cards(&signal, &spec, "EXNESS_OTC", &accounts[0..1]).unwrap();
        assert!(zero_eq_cards[0]
            .sizing
            .margin_utilization_after_pct
            .is_unavailable());
        assert!(zero_eq_cards[0]
            .sizing
            .margin_limit_used_pct
            .is_unavailable());
        assert!(zero_eq_cards[0]
            .budget
            .remaining_margin_limit
            .is_unavailable());
        assert!(zero_eq_cards[0]
            .risk_and_cost
            .planned_risk_pct
            .is_unavailable());
    }
}
