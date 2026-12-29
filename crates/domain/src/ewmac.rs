//! EWMAC 16/64 daily v1 domain contracts, Option A report payload, and fail-closed configs
//! (`B-02` / `P0B-06`, `K-48`–`K-56`, `D-1`–`D-3a`, `P0B-04-A16`).
//!
//! Strictly pure data definitions + TOML loaders. Zero I/O beyond reading config files,
//! zero system clock reads, and zero `f64` values.

use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::config_sha256;
use crate::decision::{Direction, EventDecision, EvidenceItem, ExitKind, RiskDecision};
use crate::error::{DomainError, DomainResult};
use crate::exit_event::ExitEvent;
use crate::job::canonical_json_string;
use crate::provenance::DataOriginClass;
use crate::quality::DataQuality;

pub const EWMAC_STRATEGY_ID: &str = "ewmac-16-64";
pub const EWMAC_STRATEGY_VERSION: &str = "v1";
pub const EWMAC_STORAGE_PROFILE: &str = "demo_synthetic_v1";
pub const EWMAC_REPORT_PAYLOAD_PREFIX: &str = "EWMAC_REPORT_PAYLOAD_V1:";
pub const EWMAC_TRIAL_MUTABILITY_DISCLAIMER: &str =
    "Option A trial log lives in mutable jobs payload / job_reports: NOT statistical evidence and does NOT satisfy FR-RESEARCH-23 (K-56). Synthetic data only; NOT evidence of edge.";
pub const INSTRUMENT_SPECS_DEMO_VERSION: &str = "instrument-specs-demo-synthetic-v0.1";
pub const EWMAC_RUN_CONFIG_VERSION: &str = "ewmac-run-config-v1";
pub const EWMAC_STATUS_SYNTHETIC_TEST_ONLY: &str = "synthetic_test_only";

/// Explicit status for any numeric or optional field that may be inapplicable or unknown (`K-56`, `M38`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueStatus {
    Known,
    NotApplicable,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RawAuditedValue<T> {
    value: Option<T>,
    status: ValueStatus,
    reason: Option<String>,
}

/// Value paired with explicit applicability status (`M38`).
///
/// Invariant enforced on BOTH construction/validation AND deserialization:
/// - `status == Known` iff `value.is_some()`
/// - `status != Known` requires a non-empty `reason`
///
/// Zero is only ever `Known(0)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "RawAuditedValue<T>",
    bound(serialize = "T: Serialize", deserialize = "T: Deserialize<'de>")
)]
pub struct AuditedValue<T> {
    pub value: Option<T>,
    pub status: ValueStatus,
    pub reason: Option<String>,
}

impl<T> TryFrom<RawAuditedValue<T>> for AuditedValue<T> {
    type Error = String;

    fn try_from(raw: RawAuditedValue<T>) -> Result<Self, Self::Error> {
        let av = Self {
            value: raw.value,
            status: raw.status,
            reason: raw.reason,
        };
        av.validate().map_err(|e| e.to_string())?;
        Ok(av)
    }
}

impl<T> AuditedValue<T> {
    pub fn known(value: T) -> Self {
        Self {
            value: Some(value),
            status: ValueStatus::Known,
            reason: None,
        }
    }

    pub fn not_applicable(reason: impl Into<String>) -> Self {
        Self {
            value: None,
            status: ValueStatus::NotApplicable,
            reason: Some(reason.into()),
        }
    }

    pub fn unknown(reason: impl Into<String>) -> Self {
        Self {
            value: None,
            status: ValueStatus::Unknown,
            reason: Some(reason.into()),
        }
    }

    pub fn validate(&self) -> DomainResult<()> {
        match self.status {
            ValueStatus::Known => {
                if self.value.is_none() {
                    return Err(DomainError::ValidationError(
                        "audited value with status 'known' must carry a value".to_string(),
                    ));
                }
            }
            ValueStatus::NotApplicable | ValueStatus::Unknown => {
                if self.value.is_some() {
                    return Err(DomainError::ValidationError(format!(
                        "audited value with status '{:?}' must have null value, never a placeholder",
                        self.status
                    )));
                }
                if self.reason.as_deref().is_none_or(|r| r.trim().is_empty()) {
                    return Err(DomainError::ValidationError(format!(
                        "audited value with status '{:?}' must carry a non-empty reason",
                        self.status
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Swap assumption mode selected in the run config (`L-27`, `M22`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwapMode {
    Zero,
    Full,
}

impl SwapMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::Full => "full",
        }
    }
}

/// Explicit swap input for the OD-21 cost gate (`P-10`, `M14`, `M15`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SwapCostInput {
    ZeroMode,
    /// Verified price-unit swap per night (signed: negative = paid, positive = received -> 0).
    VerifiedPricePerNight {
        price_per_night: Decimal,
        unit_evidence: String,
    },
    /// Unit not proven (e.g. Exness API or exploratory `account_currency_per_lot_per_night`).
    UnverifiedUnit {
        declared_unit: String,
        reason: String,
    },
}

/// Recorded H1 quote snapshot (`P0B-04-A16`, `K-51 A11/A12/T1`, `M12`, `M13`).
/// Never uses `"STALE"` as a fallback label (that is a `DataQuality` value).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedQuote {
    pub bid: Decimal,
    pub ask: Decimal,
    pub mid: Decimal,
    pub quote_time: DateTime<Utc>,
    pub received_at: DateTime<Utc>,
    pub age_seconds: i64,
    pub quote_fallback: bool,
    pub bid_quality: DataQuality,
    pub ask_quality: DataQuality,
    /// True when `received_at > reference_time` (depends on K-27 first-version assumption).
    pub received_after_reference_time: bool,
}

/// Status of the exit event for the previous signal when a new `SIGNAL_CANDIDATE` fires (`D-2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriorExitEventStatus {
    NotApplicable,
    Created,
    FailedTimeoutWithin24h,
    FailedTimeoutPassed,
}

impl PriorExitEventStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotApplicable => "not_applicable",
            Self::Created => "created",
            Self::FailedTimeoutWithin24h => "failed_timeout_within_24h",
            Self::FailedTimeoutPassed => "failed_timeout_passed",
        }
    }
}

/// Immutable failure record when a reversal exit event cannot satisfy `D-2` (`K-55`, `M29`, `M35`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitEventFailureRecord {
    pub reason: PriorExitEventStatus,
    pub prior_signal_id: String,
    pub new_signal_id: String,
    pub prior_timeout_utc: DateTime<Utc>,
    pub remaining_seconds_at_issue: i64,
    pub issued_at: DateTime<Utc>,
}

impl ExitEventFailureRecord {
    pub fn validate(&self) -> DomainResult<()> {
        if !matches!(
            self.reason,
            PriorExitEventStatus::FailedTimeoutWithin24h
                | PriorExitEventStatus::FailedTimeoutPassed
        ) {
            return Err(DomainError::ValidationError(
                "exit event failure record must have a failure reason".to_string(),
            ));
        }
        if self.prior_signal_id.trim().is_empty() || self.new_signal_id.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "exit event failure record must name both prior_signal_id and new_signal_id"
                    .to_string(),
            ));
        }
        Ok(())
    }
}

/// Single leg descriptor for EWMAC candidate (`risk_fraction = 1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacLegSpec {
    pub direction: Direction,
    pub risk_fraction: Decimal,
}

/// EWMAC `SIGNAL_CANDIDATE` payload intentionally WITHOUT any take-profit field (`D-3a`, `M30`).
/// Legacy `ResearchCandidate` (used by IDX/SAKSI) is left unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EwmacSignalCandidate {
    pub signal_id: String,
    pub reversal_id: String,
    pub strategy_id: String,
    pub strategy_version: String,
    pub engine_version: String,
    pub instrument: String,
    pub decision_time: DateTime<Utc>,
    pub direction: Direction,
    pub exit_kind: ExitKind,
    pub mid_signal: Decimal,
    pub entry_limit_price: Decimal,
    pub entry_zone_low: Decimal,
    pub entry_zone_high: Decimal,
    pub stop_loss: Decimal,
    pub expiry_utc: DateTime<Utc>,
    pub timeout_utc: DateTime<Utc>,
    pub timeout_calendar_version: String,
    pub timeout_calendar_sha256: String,
    pub invalidation_conditions: Vec<String>,
    pub prior_signal_exit_status: PriorExitEventStatus,
    pub legs: Vec<EwmacLegSpec>,
    pub data_origin: DataOriginClass,
}

/// Decision kind emitted by EWMAC 16/64 v1 (`P0B-06` Bab 4.4–4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EwmacDecisionKind {
    SignalCandidate,
    AbstainInsufficientData,
    AbstainNoSetup,
}

impl EwmacDecisionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SignalCandidate => "SIGNAL_CANDIDATE",
            Self::AbstainInsufficientData => "ABSTAIN_INSUFFICIENT_DATA",
            Self::AbstainNoSetup => "ABSTAIN_NO_SETUP",
        }
    }
}

/// One immutable research decision record for one `(instrument, decision_time)` (`P0B-06` Bab 4.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacDecisionRecord {
    pub signal_id: String,
    pub decision_time: DateTime<Utc>,
    pub strategy_id: String,
    pub strategy_version: String,
    pub engine_version: String,
    pub instrument: String,
    pub calendar_version: String,
    pub calendar_sha256: String,
    pub config_versions_sha256: BTreeMap<String, String>,
    pub decision: EwmacDecisionKind,
    pub reason: Option<String>,
    pub eligible_bar_count: usize,
    pub ema16: AuditedValue<Decimal>,
    pub ema64: AuditedValue<Decimal>,
    pub volatility: AuditedValue<Decimal>,
    pub forecast: AuditedValue<Decimal>,
    pub atr20: AuditedValue<Decimal>,
    pub direction_before: Option<Direction>,
    pub direction_after: Option<Direction>,
    pub signal_quote: Option<RecordedQuote>,
    pub session_status: String,
    pub event_status: EventDecision,
    pub warm_up_status: String,
    pub supporting_evidence: Vec<EvidenceItem>,
    pub opposing_evidence: Vec<EvidenceItem>,
    pub instrument_origin: String,
    pub promotion_status: String,
    pub data_origin: DataOriginClass,
    pub prior_signal_exit_status: PriorExitEventStatus,
    pub candidate: Option<EwmacSignalCandidate>,
    pub exit_event: Option<ExitEvent>,
    pub exit_event_failure: Option<ExitEventFailureRecord>,
}

impl EwmacDecisionRecord {
    pub fn validate(&self) -> DomainResult<()> {
        self.ema16.validate()?;
        self.ema64.validate()?;
        self.volatility.validate()?;
        self.forecast.validate()?;
        self.atr20.validate()?;
        if self.data_origin != DataOriginClass::SyntheticFixture {
            return Err(DomainError::ValidationError(format!(
                "non_synthetic_input: decision '{}' has data_origin '{}'",
                self.signal_id,
                self.data_origin.as_str()
            )));
        }
        match self.decision {
            EwmacDecisionKind::SignalCandidate => {
                let cand = self.candidate.as_ref().ok_or_else(|| {
                    DomainError::ValidationError(format!(
                        "SIGNAL_CANDIDATE '{}' must include candidate payload",
                        self.signal_id
                    ))
                })?;
                if cand.exit_kind != ExitKind::SignalReversal {
                    return Err(DomainError::ValidationError(
                        "EWMAC candidate must use exit_kind='signal_reversal'".to_string(),
                    ));
                }
            }
            EwmacDecisionKind::AbstainInsufficientData | EwmacDecisionKind::AbstainNoSetup => {
                if self.candidate.is_some() {
                    return Err(DomainError::ValidationError(format!(
                        "ABSTAIN decision '{}' must not carry candidate fields (FR-RESEARCH-09)",
                        self.signal_id
                    )));
                }
                if self.reason.as_deref().is_none_or(|r| r.trim().is_empty()) {
                    return Err(DomainError::ValidationError(format!(
                        "ABSTAIN decision '{}' must carry a non-empty reason",
                        self.signal_id
                    )));
                }
            }
        }
        if let Some(ev) = &self.exit_event {
            ev.validate_shape()?;
        }
        if let Some(fail) = &self.exit_event_failure {
            fail.validate()?;
        }
        Ok(())
    }
}

/// Per-account cost breakdown & Risk Tier 1 verdict for one `(signal_id, account_id, trial_hash)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacAccountDecisionRecord {
    pub signal_id: String,
    pub reversal_id: String,
    pub account_id: String,
    pub account_currency: String,
    pub trial_hash_sha256: String,
    pub account_eval_time: DateTime<Utc>,
    /// Always set when this signal replaces a prior signal, even if exit event creation failed (`K-55`, `M34`).
    pub requires_closed_signal_id: Option<String>,
    pub data_origin: DataOriginClass,
    pub event_decision: EventDecision,
    pub decision: RiskDecision,
    pub reason_codes: Vec<String>,
    pub reasons: Vec<String>,
    pub account_quote: Option<RecordedQuote>,
    pub fx_conversion_quote: Option<RecordedQuote>,
    pub spread_cost: AuditedValue<Decimal>,
    pub slippage_cost: AuditedValue<Decimal>,
    pub commission_cost: AuditedValue<Decimal>,
    pub swap_cost: AuditedValue<Decimal>,
    pub total_cost: AuditedValue<Decimal>,
    pub cost_atr_ratio: AuditedValue<Decimal>,
    pub cost_accepted: Option<bool>,
    pub lot_size: AuditedValue<Decimal>,
    pub margin_required: AuditedValue<Decimal>,
    pub planned_risk: AuditedValue<Decimal>,
    pub stressed_risk: AuditedValue<Decimal>,
    pub portfolio_risk: AuditedValue<Decimal>,
    pub signal_card_json: Option<String>,
    pub proposal_json: Option<String>,
}

impl EwmacAccountDecisionRecord {
    pub fn validate(&self) -> DomainResult<()> {
        for v in [
            &self.spread_cost,
            &self.slippage_cost,
            &self.commission_cost,
            &self.swap_cost,
            &self.total_cost,
            &self.cost_atr_ratio,
            &self.lot_size,
            &self.margin_required,
            &self.planned_risk,
            &self.stressed_risk,
            &self.portfolio_risk,
        ] {
            v.validate()?;
        }
        if self.data_origin != DataOriginClass::SyntheticFixture {
            return Err(DomainError::ValidationError(format!(
                "non_synthetic_input: account decision '{}'/'{}' has data_origin '{}'",
                self.signal_id,
                self.account_id,
                self.data_origin.as_str()
            )));
        }
        Ok(())
    }
}

/// Trial identity hashed into `jobs.payload_json` BEFORE the first decision (`Bab 4.8`, `M21`, `M22`).
/// Intentionally excludes date range, DB path, calendar, and account list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacTrialIdentity {
    pub strategy_id: String,
    pub strategy_version: String,
    pub parameters: BTreeMap<String, String>,
    pub forecast_config_version: String,
    pub forecast_config_sha256: String,
    pub cost_model_version: String,
    pub cost_model_sha256: String,
    pub swap_mode: SwapMode,
    pub instrument_config_version: String,
    pub instrument_config_sha256: String,
}

impl EwmacTrialIdentity {
    pub fn trial_hash_sha256(&self) -> DomainResult<String> {
        let value = serde_json::to_value(self).map_err(|e| {
            DomainError::ValidationError(format!("trial identity serialization failed: {e}"))
        })?;
        let canonical = canonical_json_string(&value)?;
        Ok(hex::encode(Sha256::digest(canonical.as_bytes())))
    }
}

/// Summary counts stored in every Option A EWMAC job report (`Bab 4.9`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EwmacReportCounts {
    pub by_decision: BTreeMap<String, usize>,
    pub by_abstain_reason: BTreeMap<String, usize>,
    pub by_account_decision: BTreeMap<String, usize>,
    pub exit_events_created: usize,
    pub exit_events_failed_timeout_within_24h: usize,
    pub exit_events_failed_timeout_passed: usize,
}

/// Option A structured report payload serialized into `ReportContract.findings` (`K-56`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacJobReportPayload {
    pub storage_profile: String,
    pub trial_mutability_disclaimer: String,
    pub data_origin: DataOriginClass,
    pub warm_up_status: String,
    pub strategy_id: String,
    pub strategy_version: String,
    pub engine_version: String,
    pub instrument: String,
    pub calendar_version: String,
    pub calendar_sha256: String,
    pub config_versions_sha256: BTreeMap<String, String>,
    pub trial_identity: EwmacTrialIdentity,
    pub trial_hash_sha256: String,
    pub provenance_digest_sha256: String,
    pub decisions: Vec<EwmacDecisionRecord>,
    pub account_decisions: Vec<EwmacAccountDecisionRecord>,
    pub counts: EwmacReportCounts,
    /// Deterministic SHA-256 over decisions, exit events/failures, and account decisions (NO wall clock).
    pub decisions_digest_sha256: String,
    pub run_note: String,
}

impl EwmacJobReportPayload {
    pub fn validate(&self) -> DomainResult<()> {
        if self.storage_profile != EWMAC_STORAGE_PROFILE {
            return Err(DomainError::ValidationError(format!(
                "unsupported EWMAC storage_profile '{}' (expected '{EWMAC_STORAGE_PROFILE}')",
                self.storage_profile
            )));
        }
        if self.trial_mutability_disclaimer.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "EWMAC report must include non-empty trial_mutability_disclaimer (K-56, M40)"
                    .to_string(),
            ));
        }
        if self.data_origin != DataOriginClass::SyntheticFixture {
            return Err(DomainError::ValidationError(format!(
                "non_synthetic_input: EWMAC report has data_origin '{}'",
                self.data_origin.as_str()
            )));
        }
        let expected_trial_hash = self.trial_identity.trial_hash_sha256()?;
        if self.trial_hash_sha256 != expected_trial_hash {
            return Err(DomainError::ValidationError(format!(
                "trial_hash_sha256 mismatch: declared {} != computed {}",
                self.trial_hash_sha256, expected_trial_hash
            )));
        }
        for dec in &self.decisions {
            dec.validate()?;
        }
        for acct in &self.account_decisions {
            acct.validate()?;
        }
        let expected_digest =
            compute_ewmac_decisions_digest(&self.decisions, &self.account_decisions)?;
        if self.decisions_digest_sha256 != expected_digest {
            return Err(DomainError::ValidationError(format!(
                "decisions_digest_sha256 mismatch: declared {} != computed {}",
                self.decisions_digest_sha256, expected_digest
            )));
        }
        Ok(())
    }

    pub fn encode_finding(&self) -> DomainResult<String> {
        self.validate()?;
        let val = serde_json::to_value(self).map_err(|e| {
            DomainError::ValidationError(format!("EWMAC report serialization failed: {e}"))
        })?;
        Ok(format!(
            "{EWMAC_REPORT_PAYLOAD_PREFIX}{}",
            canonical_json_string(&val)?
        ))
    }

    pub fn decode_from_findings(findings: &[String]) -> DomainResult<Option<Self>> {
        let Some(entry) = findings
            .iter()
            .find(|f| f.starts_with(EWMAC_REPORT_PAYLOAD_PREFIX))
        else {
            return Ok(None);
        };
        let raw_json = &entry[EWMAC_REPORT_PAYLOAD_PREFIX.len()..];
        let payload: Self = serde_json::from_str(raw_json).map_err(|e| {
            DomainError::ValidationError(format!("invalid EWMAC report payload JSON: {e}"))
        })?;
        payload.validate()?;
        Ok(Some(payload))
    }
}

/// Computes deterministic digest strictly from logical decisions, exit events/failures, and
/// account decisions — never from wall-clock timestamps.
pub fn compute_ewmac_decisions_digest(
    decisions: &[EwmacDecisionRecord],
    account_decisions: &[EwmacAccountDecisionRecord],
) -> DomainResult<String> {
    let val = serde_json::json!({
        "decisions": decisions,
        "account_decisions": account_decisions,
    });
    let canonical = canonical_json_string(&val)?;
    Ok(hex::encode(Sha256::digest(canonical.as_bytes())))
}

// ---------------------------------------------------------------------------
// Fail-closed TOML configs for synthetic instrument specs & EWMAC run configs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentSpecEntry {
    pub canonical_instrument: String,
    pub base_currency: String,
    pub quote_currency: String,
    pub contract_size: Decimal,
    pub tick_size: Decimal,
    pub lot_min: Decimal,
    pub lot_step: Decimal,
    pub margin_requirement_rate: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentSpecConfig {
    pub version: String,
    pub sha256: String,
    pub status: String,
    pub instruments: Vec<InstrumentSpecEntry>,
}

impl InstrumentSpecConfig {
    pub fn find(&self, instrument: &str) -> Option<&InstrumentSpecEntry> {
        let norm = instrument.trim().to_ascii_uppercase();
        self.instruments
            .iter()
            .find(|i| i.canonical_instrument.eq_ignore_ascii_case(&norm))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstrumentSpecEntry {
    canonical_instrument: Option<String>,
    base_currency: Option<String>,
    quote_currency: Option<String>,
    contract_size: Option<String>,
    tick_size: Option<String>,
    lot_min: Option<String>,
    lot_step: Option<String>,
    margin_requirement_rate: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstrumentSpecConfig {
    version: Option<String>,
    status: Option<String>,
    instruments: Option<Vec<RawInstrumentSpecEntry>>,
}

fn req_field<T>(v: Option<T>, field: &str) -> DomainResult<T> {
    v.ok_or_else(|| {
        DomainError::ValidationError(format!("missing required config field '{field}'"))
    })
}

fn req_non_empty(v: Option<String>, field: &str) -> DomainResult<String> {
    let s = req_field(v, field)?;
    let t = s.trim();
    if t.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must not be empty"
        )));
    }
    Ok(t.to_string())
}

fn req_pos_dec(v: Option<String>, field: &str) -> DomainResult<Decimal> {
    let raw = req_non_empty(v, field)?;
    let d = Decimal::from_str(&raw).map_err(|e| {
        DomainError::ValidationError(format!(
            "config field '{field}' must be a decimal string, got '{raw}': {e}"
        ))
    })?;
    if d <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be > 0, got {d}"
        )));
    }
    Ok(d)
}

pub fn load_instrument_spec_config_from_str(content: &str) -> DomainResult<InstrumentSpecConfig> {
    let raw: RawInstrumentSpecConfig = toml::from_str(content)
        .map_err(|e| DomainError::ValidationError(format!("invalid instrument specs TOML: {e}")))?;
    let version = req_non_empty(raw.version, "version")?;
    if version != INSTRUMENT_SPECS_DEMO_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unsupported instrument specs version '{version}' (expected '{INSTRUMENT_SPECS_DEMO_VERSION}')"
        )));
    }
    let status = req_non_empty(raw.status, "status")?;
    if status != EWMAC_STATUS_SYNTHETIC_TEST_ONLY {
        return Err(DomainError::ValidationError(format!(
            "instrument specs status must be '{EWMAC_STATUS_SYNTHETIC_TEST_ONLY}', got '{status}'"
        )));
    }
    let raw_items = req_field(raw.instruments, "instruments")?;
    if raw_items.is_empty() {
        return Err(DomainError::ValidationError(
            "instrument specs 'instruments' must not be empty".to_string(),
        ));
    }
    let mut instruments = Vec::with_capacity(raw_items.len());
    for (idx, item) in raw_items.into_iter().enumerate() {
        let p = format!("instruments[{idx}]");
        instruments.push(InstrumentSpecEntry {
            canonical_instrument: req_non_empty(
                item.canonical_instrument,
                &format!("{p}.canonical_instrument"),
            )?
            .to_ascii_uppercase(),
            base_currency: req_non_empty(item.base_currency, &format!("{p}.base_currency"))?
                .to_ascii_uppercase(),
            quote_currency: req_non_empty(item.quote_currency, &format!("{p}.quote_currency"))?
                .to_ascii_uppercase(),
            contract_size: req_pos_dec(item.contract_size, &format!("{p}.contract_size"))?,
            tick_size: req_pos_dec(item.tick_size, &format!("{p}.tick_size"))?,
            lot_min: req_pos_dec(item.lot_min, &format!("{p}.lot_min"))?,
            lot_step: req_pos_dec(item.lot_step, &format!("{p}.lot_step"))?,
            margin_requirement_rate: req_pos_dec(
                item.margin_requirement_rate,
                &format!("{p}.margin_requirement_rate"),
            )?,
        });
    }
    Ok(InstrumentSpecConfig {
        version,
        sha256: config_sha256(content),
        status,
        instruments,
    })
}

pub fn load_instrument_spec_config(path: &Path) -> DomainResult<InstrumentSpecConfig> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        DomainError::IoError(format!(
            "failed to read instrument specs config '{}': {e}",
            path.display()
        ))
    })?;
    load_instrument_spec_config_from_str(&text)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacAccountConfig {
    pub account_id: String,
    pub account_currency: String,
    pub equity: Decimal,
    pub margin_used: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwmacRunConfig {
    pub version: String,
    pub sha256: String,
    pub status: String,
    pub swap_mode: SwapMode,
    pub calendar_path: String,
    pub forecast_config_path: String,
    pub cost_model_path: String,
    pub master_rules_path: String,
    pub gap_profile_path: String,
    pub instrument_config_path: String,
    pub accounts: Vec<EwmacAccountConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEwmacAccountConfig {
    account_id: Option<String>,
    account_currency: Option<String>,
    equity: Option<String>,
    margin_used: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEwmacRunConfig {
    version: Option<String>,
    status: Option<String>,
    swap_mode: Option<String>,
    calendar_path: Option<String>,
    forecast_config_path: Option<String>,
    cost_model_path: Option<String>,
    master_rules_path: Option<String>,
    gap_profile_path: Option<String>,
    instrument_config_path: Option<String>,
    accounts: Option<Vec<RawEwmacAccountConfig>>,
}

pub fn load_ewmac_run_config_from_str(content: &str) -> DomainResult<EwmacRunConfig> {
    let raw: RawEwmacRunConfig = toml::from_str(content)
        .map_err(|e| DomainError::ValidationError(format!("invalid EWMAC run config TOML: {e}")))?;
    let version = req_non_empty(raw.version, "version")?;
    if version != EWMAC_RUN_CONFIG_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unsupported EWMAC run config version '{version}' (expected '{EWMAC_RUN_CONFIG_VERSION}')"
        )));
    }
    let status = req_non_empty(raw.status, "status")?;
    if status != EWMAC_STATUS_SYNTHETIC_TEST_ONLY {
        return Err(DomainError::ValidationError(format!(
            "EWMAC run config status must be '{EWMAC_STATUS_SYNTHETIC_TEST_ONLY}', got '{status}'"
        )));
    }
    let swap_raw = req_non_empty(raw.swap_mode, "swap_mode")?;
    let swap_mode = match swap_raw.as_str() {
        "zero" => SwapMode::Zero,
        "full" => SwapMode::Full,
        other => {
            return Err(DomainError::ValidationError(format!(
                "unsupported swap_mode '{other}' (expected zero|full)"
            )))
        }
    };
    let raw_accounts = req_field(raw.accounts, "accounts")?;
    if raw_accounts.is_empty() {
        return Err(DomainError::ValidationError(
            "EWMAC run config 'accounts' must contain at least one synthetic account".to_string(),
        ));
    }
    let mut accounts = Vec::with_capacity(raw_accounts.len());
    for (idx, a) in raw_accounts.into_iter().enumerate() {
        let p = format!("accounts[{idx}]");
        let margin_raw = req_non_empty(a.margin_used, &format!("{p}.margin_used"))?;
        let margin_used = Decimal::from_str(&margin_raw).map_err(|e| {
            DomainError::ValidationError(format!(
                "config field '{p}.margin_used' must be a decimal string, got '{margin_raw}': {e}"
            ))
        })?;
        if margin_used < Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "config field '{p}.margin_used' must be >= 0, got {margin_used}"
            )));
        }
        let account_id = req_non_empty(a.account_id, &format!("{p}.account_id"))?;
        if accounts
            .iter()
            .any(|known: &EwmacAccountConfig| known.account_id == account_id)
        {
            return Err(DomainError::ValidationError(format!(
                "EWMAC run config has duplicate account_id '{account_id}'"
            )));
        }
        accounts.push(EwmacAccountConfig {
            account_id,
            account_currency: req_non_empty(a.account_currency, &format!("{p}.account_currency"))?
                .to_ascii_uppercase(),
            equity: req_pos_dec(a.equity, &format!("{p}.equity"))?,
            margin_used,
        });
    }
    Ok(EwmacRunConfig {
        version,
        sha256: config_sha256(content),
        status,
        swap_mode,
        calendar_path: req_non_empty(raw.calendar_path, "calendar_path")?,
        forecast_config_path: req_non_empty(raw.forecast_config_path, "forecast_config_path")?,
        cost_model_path: req_non_empty(raw.cost_model_path, "cost_model_path")?,
        master_rules_path: req_non_empty(raw.master_rules_path, "master_rules_path")?,
        gap_profile_path: req_non_empty(raw.gap_profile_path, "gap_profile_path")?,
        instrument_config_path: req_non_empty(
            raw.instrument_config_path,
            "instrument_config_path",
        )?,
        accounts,
    })
}

pub fn load_ewmac_run_config(path: &Path) -> DomainResult<EwmacRunConfig> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        DomainError::IoError(format!(
            "failed to read EWMAC run config '{}': {e}",
            path.display()
        ))
    })?;
    load_ewmac_run_config_from_str(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn audited_value_enforces_status_and_reason_on_serde_roundtrip() {
        let ok_zero = AuditedValue::known(Decimal::ZERO);
        let j = serde_json::to_string(&ok_zero).unwrap();
        assert_eq!(
            serde_json::from_str::<AuditedValue<Decimal>>(&j).unwrap(),
            ok_zero
        );

        let na: AuditedValue<Decimal> = AuditedValue::not_applicable("no_tp");
        let j = serde_json::to_string(&na).unwrap();
        assert_eq!(
            serde_json::from_str::<AuditedValue<Decimal>>(&j).unwrap(),
            na
        );

        for bad in [
            r#"{"value":null,"status":"known","reason":null}"#,
            r#"{"value":"0","status":"not_applicable","reason":"no_tp"}"#,
            r#"{"value":null,"status":"unknown","reason":""}"#,
        ] {
            assert!(
                serde_json::from_str::<AuditedValue<Decimal>>(bad).is_err(),
                "expected rejection for {bad}"
            );
        }
        assert!(dec!(0).is_zero());
    }
}
