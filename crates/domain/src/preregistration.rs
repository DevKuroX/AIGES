//! Locked preregistration document verifier and sealed real-data forward-only proof
//! (`B-11`, `P0B-05`, `K-41`, `K-48 S5`, `K-49`, `K-56`, `PRD` Bab 12.4–12.5, `SP-03`, `FR-RESEARCH-23`).
//!
//! Historical backtesting (`historical_evaluation`) remains strictly CLOSED. Only `forward` runs
//! starting at `forward_start = 2027-01-04T00:00:00Z` may obtain a
//! [`PreregisteredForwardOriginProof`], and every decision prior to `forward_start` is labeled
//! `pre_activation_replay` without account risk evaluation or Signal Cards.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::GAP_PROFILE_STATUS_CALIBRATED_OD22;
use crate::error::{DomainError, DomainResult};
use crate::ewmac::{InstrumentSpecEntry, SwapMode};
use crate::provenance::{utc_from_text, DataOriginClass};

pub const PREREGISTRATION_EWMAC_V1_PATH: &str = "docs/research/preregistration/ewmac-16-64-v1.toml";
/// Compile-time pinned SHA-256 (LF-normalized, byte-exact) of `ewmac-16-64-v1.toml`.
/// Never read from the TOML document itself.
pub const PREREGISTRATION_EWMAC_V1_SHA256: &str =
    "4e6a5d4b41142058247a03335082a4832cc69f473b4e8dad8951a0cabf45ffeb";
pub const PREREGISTRATION_EWMAC_V1_ID: &str = "ewmac-16-64-v1-p0b05";
pub const PREREGISTRATION_SCHEMA_VERSION_V1: &str = "preregistration-v1";
pub const EWMAC_V1_FORWARD_START_UTC: &str = "2027-01-04T00:00:00Z";
pub const CALENDAR_SHA256_PENDING_P0A25: &str = "PENDING_P0A_25_MERGE";
pub const OD08_UNDECIDED_MARKER: &str = "BELUM DITETAPKAN";

pub const REASON_HISTORICAL_EVALUATION_LOCKED: &str = "historical_evaluation_locked";
pub const REASON_PREREGISTRATION_HASH_MISMATCH: &str = "preregistration_hash_mismatch";
pub const REASON_PREREGISTRATION_MISMATCH: &str = "preregistration_mismatch";
pub const REASON_MIXED_OR_INVALID_REAL_ORIGIN: &str = "mixed_or_invalid_real_data_origin";

pub const DECISION_ROLE_PRE_ACTIVATION_REPLAY: &str = "pre_activation_replay";
pub const DECISION_ROLE_FORWARD: &str = "forward";
pub const SWAP_ZERO_EXPLORATORY_LABEL: &str = "exploratory_zero_swap_not_real_cost_evidence";

/// Explicit purpose classification separating synthetic tests, forward-only real data, and
/// closed historical evaluation (`P0B-05`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EwmacDataPurpose {
    Synthetic,
    Forward,
    HistoricalEvaluation,
}

impl EwmacDataPurpose {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Synthetic => "synthetic",
            Self::Forward => "forward",
            Self::HistoricalEvaluation => "historical_evaluation",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "synthetic" => Some(Self::Synthetic),
            "forward" => Some(Self::Forward),
            "historical_evaluation" => Some(Self::HistoricalEvaluation),
            _ => None,
        }
    }
}

/// Computes SHA-256 of the exact TOML text after normalizing CRLF/CR to LF.
/// Intentionally does NOT trim spaces or newlines so ANY single-byte content change alters the hash.
pub fn preregistration_sha256_lf(content: &str) -> String {
    let lf = content.replace("\r\n", "\n").replace('\r', "\n");
    hex::encode(Sha256::digest(lf.as_bytes()))
}

fn is_hex_sha256(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregHypothesisSection {
    pub primary: String,
    pub null_hypothesis: String,
    pub inconclusive_is_valid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregInstrumentSpec {
    pub canonical_instrument: String,
    pub base_currency: String,
    pub quote_currency: String,
    pub contract_size: String,
    pub tick_size: String,
    pub lot_min: String,
    pub lot_step: String,
    pub margin_requirement_rate: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregUniverseSection {
    pub instruments: Vec<String>,
    pub provider: String,
    pub venue: String,
    pub data_timeframe: String,
    pub allowed_real_origins: Vec<String>,
    pub instrument_specs: Vec<PreregInstrumentSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregBarDefinitionSection {
    pub day_boundary_utc: String,
    pub weekend_rule: String,
    pub derived_daily_algorithm: String,
    pub price_basis: String,
    pub eligible_quality: String,
    pub quote_sources: Vec<String>,
    pub pit_policy: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregCalendarSection {
    pub version: String,
    pub sha256: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregPeriodsSection {
    pub in_sample_start: String,
    pub in_sample_end: String,
    pub in_sample_status: String,
    pub holdout_start: String,
    pub holdout_end: String,
    pub holdout_status: String,
    pub historical_evaluation_allowed: bool,
    pub historical_evaluation_lock_reason: String,
    pub forward_start: String,
    pub pre_activation_label: String,
    pub pre_activation_account_eval: bool,
    pub pre_activation_counted_as_result: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregConfigRef {
    pub path: String,
    pub version: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregGapProfileRef {
    pub path: String,
    pub version: String,
    pub status: String,
    pub sha256: String,
    pub source: String,
    pub data_cutoff: String,
    pub valid_from: String,
    pub valid_to: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregConfigsSection {
    pub forecast_combination: PreregConfigRef,
    pub cost_model: PreregConfigRef,
    pub master_rules: PreregConfigRef,
    pub gap_profile: PreregGapProfileRef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregSwapPolicySection {
    pub historical_swap_available: bool,
    pub unit_status: String,
    pub research_note: String,
    pub full_swap_behavior: String,
    pub zero_swap_behavior: String,
    pub zero_swap_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregNullBenchmarksSection {
    pub random_entry: String,
    pub passive_forex: String,
    pub buy_and_hold_applicable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregStatisticalMethodologySection {
    pub confidence_interval: String,
    pub multiple_testing: String,
    pub stability: String,
    pub holdout_rule: String,
    pub synthetic_trials_counted_in_sp03: bool,
    pub failed_real_trials_counted_in_sp03: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregOd08ThresholdsSection {
    pub sp01_min_trades: String,
    pub sp01_min_trades_per_regime_session: String,
    pub sp02_confidence_level: String,
    pub sp04_max_subperiod_profit_share_pct: String,
    pub sp05_max_oos_degradation_pct: String,
    pub sp06_max_drawdown_r: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregTrialEntry {
    pub trial_label: String,
    pub swap_mode: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreregistrationDocument {
    pub schema_version: String,
    pub preregistration_id: String,
    pub status: String,
    pub strategy_id: String,
    pub strategy_version: String,
    pub strategy_spec_path: String,
    pub strategy_spec_sha256: String,
    pub hypothesis: PreregHypothesisSection,
    pub parameters: BTreeMap<String, String>,
    pub universe: PreregUniverseSection,
    pub bar_definition: PreregBarDefinitionSection,
    pub calendar: PreregCalendarSection,
    pub periods: PreregPeriodsSection,
    pub configs: PreregConfigsSection,
    pub swap_policy: PreregSwapPolicySection,
    pub null_benchmarks: PreregNullBenchmarksSection,
    pub statistical_methodology: PreregStatisticalMethodologySection,
    pub od08_thresholds: PreregOd08ThresholdsSection,
    pub trials: Vec<PreregTrialEntry>,
}

/// Parses and validates a preregistration TOML document fail-closed.
pub fn parse_preregistration_document_from_str(
    content: &str,
) -> DomainResult<PreregistrationDocument> {
    let doc: PreregistrationDocument = toml::from_str(content).map_err(|e| {
        DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: invalid preregistration TOML: {e}"
        ))
    })?;
    if doc.schema_version != PREREGISTRATION_SCHEMA_VERSION_V1 {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: schema_version '{}' != '{PREREGISTRATION_SCHEMA_VERSION_V1}'",
            doc.schema_version
        )));
    }
    if doc.periods.historical_evaluation_allowed {
        return Err(DomainError::ValidationError(format!(
            "{REASON_HISTORICAL_EVALUATION_LOCKED}: preregistration periods.historical_evaluation_allowed must remain false"
        )));
    }
    if doc.periods.pre_activation_account_eval || doc.periods.pre_activation_counted_as_result {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: periods.pre_activation_replay must not evaluate accounts or count as results"
        )));
    }
    if doc.statistical_methodology.synthetic_trials_counted_in_sp03
        || !doc
            .statistical_methodology
            .failed_real_trials_counted_in_sp03
    {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: statistical_methodology SP-03 trial counting policy violates K-56/SP-03"
        )));
    }
    if doc.null_benchmarks.buy_and_hold_applicable {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: null_benchmarks.buy_and_hold_applicable must be false for forex (SP-03)"
        )));
    }
    if doc.swap_policy.historical_swap_available {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: swap_policy.historical_swap_available must be false (K-48 S5)"
        )));
    }
    for (field, value) in [
        (
            "od08_thresholds.sp01_min_trades",
            &doc.od08_thresholds.sp01_min_trades,
        ),
        (
            "od08_thresholds.sp01_min_trades_per_regime_session",
            &doc.od08_thresholds.sp01_min_trades_per_regime_session,
        ),
        (
            "od08_thresholds.sp02_confidence_level",
            &doc.od08_thresholds.sp02_confidence_level,
        ),
        (
            "od08_thresholds.sp04_max_subperiod_profit_share_pct",
            &doc.od08_thresholds.sp04_max_subperiod_profit_share_pct,
        ),
        (
            "od08_thresholds.sp05_max_oos_degradation_pct",
            &doc.od08_thresholds.sp05_max_oos_degradation_pct,
        ),
        (
            "od08_thresholds.sp06_max_drawdown_r",
            &doc.od08_thresholds.sp06_max_drawdown_r,
        ),
    ] {
        if value != OD08_UNDECIDED_MARKER {
            return Err(DomainError::ValidationError(format!(
                "{REASON_PREREGISTRATION_MISMATCH}: {field} must be '{OD08_UNDECIDED_MARKER}' until owner closes OD-08, got '{value}'"
            )));
        }
    }
    if doc.universe.instruments.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: universe.instruments must not be empty"
        )));
    }
    if doc.trials.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: trials must declare at least one trial"
        )));
    }
    Ok(doc)
}

/// Inspected DB provenance rows fed into [`PreregisteredForwardOriginProof`].
/// Parallel to [`crate::provenance::SyntheticProvenanceAuditInput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealProvenanceAuditInput {
    /// `(run_id, artifact_id, parsed_origin_class)` for ALL rows in `raw_artifacts`.
    pub raw_artifacts: Vec<(String, String, Option<DataOriginClass>)>,
    /// `(page_id, parsed_origin_class)` for ALL rows in `raw_payload_pages`.
    pub raw_payload_pages: Vec<(i64, Option<DataOriginClass>)>,
    /// `(observation_id, raw_run_id, raw_artifact_id, joined_origin_class)` for ALL H1 bars read.
    pub read_h1_bars: Vec<(i64, String, String, Option<DataOriginClass>)>,
}

/// Complete runtime configuration + provenance snapshot verified against the locked preregistration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealForwardAuditInput {
    pub purpose: EwmacDataPurpose,
    pub strategy_id: String,
    pub strategy_version: String,
    pub parameters: BTreeMap<String, String>,
    pub instrument: String,
    pub swap_mode: SwapMode,
    pub day_boundary_utc: String,
    pub weekend_rule: String,
    pub derived_daily_algorithm: String,
    pub calendar_version: String,
    pub calendar_sha256: String,
    pub calendar_valid_from: NaiveDate,
    pub calendar_valid_to: NaiveDate,
    pub run_end_utc: DateTime<Utc>,
    pub forecast_version: String,
    pub forecast_sha256: String,
    pub cost_model_version: String,
    pub cost_model_sha256: String,
    pub master_rules_version: String,
    pub master_rules_sha256: String,
    pub gap_profile_version: String,
    pub gap_profile_status: String,
    pub gap_profile_sha256: String,
    pub gap_profile_data_cutoff: DateTime<Utc>,
    pub instrument_spec: InstrumentSpecEntry,
    pub provenance: RealProvenanceAuditInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FixedText64 {
    bytes: [u8; 64],
    len: u8,
}

impl FixedText64 {
    fn from_str_checked(field: &str, value: &str) -> DomainResult<Self> {
        let raw = value.as_bytes();
        if raw.len() > 64 {
            return Err(DomainError::ValidationError(format!(
                "{REASON_PREREGISTRATION_MISMATCH}: field '{field}' exceeds 64 bytes ({})",
                raw.len()
            )));
        }
        let mut bytes = [0u8; 64];
        bytes[..raw.len()].copy_from_slice(raw);
        Ok(Self {
            bytes,
            len: raw.len() as u8,
        })
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }
}

/// Unforgeable proof token that a real-data EWMAC run passed the locked preregistration gate
/// for `purpose = forward` with zero mixed synthetic/sample/unknown rows (`P0B-05`, `K-41`, `K-56`).
///
/// All fields are private so code outside this module cannot fabricate one:
///
/// ```compile_fail
/// use aiges_domain::preregistration::PreregisteredForwardOriginProof;
/// let _ = PreregisteredForwardOriginProof {
///     preregistration_id: String::new(),
///     preregistration_sha256: [0u8; 32],
///     provenance_digest_sha256: [0u8; 32],
/// };
/// ```
///
/// The test-only pinned-preregistration constructor is absent from default/production builds:
///
#[cfg_attr(
    not(feature = "test-support"),
    doc = r#"```compile_fail
use aiges_domain::preregistration::PreregisteredForwardOriginProof;
let _ = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test;
```"#
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreregisteredForwardOriginProof {
    preregistration_id: FixedText64,
    preregistration_sha256: [u8; 32],
    provenance_digest_sha256: [u8; 32],
    purpose: EwmacDataPurpose,
    effective_data_origin: DataOriginClass,
    forward_start: DateTime<Utc>,
    allowed_decision_start: DateTime<Utc>,
    allowed_decision_end: DateTime<Utc>,
    swap_mode: SwapMode,
    instrument: FixedText64,
    calendar_version: FixedText64,
    calendar_sha256: [u8; 32],
    verified_artifact_count: usize,
    verified_raw_page_count: usize,
    verified_h1_bar_count: usize,
}

impl PreregisteredForwardOriginProof {
    /// Production locked verifier: hashes `preregistration_toml` against the compile-time
    /// pinned [`PREREGISTRATION_EWMAC_V1_SHA256`] and rejects pending/unhashed calendars.
    pub fn verify_locked_ewmac_v1(
        preregistration_toml: &str,
        input: &RealForwardAuditInput,
    ) -> DomainResult<Self> {
        verify_preregistration_core(preregistration_toml, PREREGISTRATION_EWMAC_V1_SHA256, input)
    }

    /// Test-only entrypoint using the EXACT same verifier core with a caller-pinned test
    /// preregistration SHA-256 (used only to test Criteria 2, 4, 5, 6, 7 while `P0A-25`
    /// `exness_calendar_v0.4` hash is pending merge). Compiled ONLY under `cfg(test)` or the
    /// non-default `test-support` feature (enabled solely in `[dev-dependencies]`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn verify_with_pinned_preregistration_for_test(
        preregistration_toml: &str,
        expected_sha256: &str,
        input: &RealForwardAuditInput,
    ) -> DomainResult<Self> {
        verify_preregistration_core(preregistration_toml, expected_sha256, input)
    }

    pub fn preregistration_id(&self) -> &str {
        self.preregistration_id.as_str()
    }

    pub fn preregistration_sha256_hex(&self) -> String {
        hex::encode(self.preregistration_sha256)
    }

    pub fn provenance_digest_hex(&self) -> String {
        hex::encode(self.provenance_digest_sha256)
    }

    pub fn purpose(&self) -> EwmacDataPurpose {
        self.purpose
    }

    pub fn effective_data_origin(&self) -> DataOriginClass {
        self.effective_data_origin
    }

    pub fn forward_start(&self) -> DateTime<Utc> {
        self.forward_start
    }

    pub fn allowed_decision_start(&self) -> DateTime<Utc> {
        self.allowed_decision_start
    }

    pub fn allowed_decision_end(&self) -> DateTime<Utc> {
        self.allowed_decision_end
    }

    pub fn swap_mode(&self) -> SwapMode {
        self.swap_mode
    }

    pub fn instrument(&self) -> &str {
        self.instrument.as_str()
    }

    pub fn calendar_version(&self) -> &str {
        self.calendar_version.as_str()
    }

    pub fn calendar_sha256(&self) -> String {
        hex::encode(self.calendar_sha256)
    }

    pub fn verified_artifact_count(&self) -> usize {
        self.verified_artifact_count
    }

    pub fn verified_raw_page_count(&self) -> usize {
        self.verified_raw_page_count
    }

    pub fn verified_h1_bar_count(&self) -> usize {
        self.verified_h1_bar_count
    }
}

/// Unified origin proof passed to Option B storage writers (`P0B-16`, `P0B-05`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum StrategyOriginProof {
    Synthetic(crate::provenance::SyntheticOriginProof),
    RealForward(PreregisteredForwardOriginProof),
}

fn check_eq_field(field: &str, got: &str, expected: &str) -> DomainResult<()> {
    if got != expected {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field '{field}' mismatch: got '{got}', expected '{expected}'"
        )));
    }
    Ok(())
}

fn parse_dec_field(field: &str, raw: &str) -> DomainResult<Decimal> {
    raw.parse::<Decimal>().map_err(|e| {
        DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field '{field}' invalid decimal '{raw}': {e}"
        ))
    })
}

fn check_dec_field(field: &str, got: Decimal, expected_raw: &str) -> DomainResult<()> {
    let expected = parse_dec_field(field, expected_raw)?;
    if got != expected {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field '{field}' mismatch: got '{got}', expected '{expected}'"
        )));
    }
    Ok(())
}

fn is_allowed_real_origin(origin: Option<DataOriginClass>) -> bool {
    matches!(
        origin,
        Some(DataOriginClass::ReconstructedHistorical | DataOriginClass::ForwardRecorded)
    )
}

fn verify_preregistration_core(
    preregistration_toml: &str,
    expected_sha256: &str,
    input: &RealForwardAuditInput,
) -> DomainResult<PreregisteredForwardOriginProof> {
    // 1. Purpose gate: historical_evaluation is ALWAYS closed.
    match input.purpose {
        EwmacDataPurpose::HistoricalEvaluation => {
            return Err(DomainError::ValidationError(format!(
                "{REASON_HISTORICAL_EVALUATION_LOCKED}: historical backtesting is closed until OD-08 thresholds and SAKSI forex simulator exist (P0B-05)"
            )));
        }
        EwmacDataPurpose::Synthetic => {
            return Err(DomainError::ValidationError(format!(
                "{REASON_PREREGISTRATION_MISMATCH}: real forward preregistration gate requires data_purpose='forward', got 'synthetic'"
            )));
        }
        EwmacDataPurpose::Forward => {}
    }

    // 2. Byte-exact SHA-256 check against externally pinned hash (never read from document).
    let actual_sha = preregistration_sha256_lf(preregistration_toml);
    if !is_hex_sha256(expected_sha256) || actual_sha != expected_sha256 {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_HASH_MISMATCH}: preregistration SHA-256 mismatch: actual '{actual_sha}' != pinned '{expected_sha256}'"
        )));
    }

    // 3. Parse and structurally validate locked TOML document.
    let doc = parse_preregistration_document_from_str(preregistration_toml)?;

    // 4. Verify strategy identity & every locked parameter.
    check_eq_field("strategy_id", &input.strategy_id, &doc.strategy_id)?;
    check_eq_field(
        "strategy_version",
        &input.strategy_version,
        &doc.strategy_version,
    )?;
    for (param_key, expected_val) in &doc.parameters {
        if matches!(
            param_key.as_str(),
            "forecast_scale_min"
                | "forecast_scale_max"
                | "abstain_threshold"
                | "exit_kind"
                | "signal_family"
        ) {
            continue;
        }
        let field = format!("parameters.{param_key}");
        let Some(got_val) = input.parameters.get(param_key) else {
            return Err(DomainError::ValidationError(format!(
                "{REASON_PREREGISTRATION_MISMATCH}: field '{field}' missing in run parameters"
            )));
        };
        check_eq_field(&field, got_val, expected_val)?;
    }
    for param_key in input.parameters.keys() {
        if !doc.parameters.contains_key(param_key) {
            return Err(DomainError::ValidationError(format!(
                "{REASON_PREREGISTRATION_MISMATCH}: field 'parameters.{param_key}' is not declared in preregistration"
            )));
        }
    }

    // 5. Verify universe instrument membership & locked instrument specs.
    let norm_inst = input.instrument.trim().to_ascii_uppercase();
    if !doc
        .universe
        .instruments
        .iter()
        .any(|u| u.eq_ignore_ascii_case(&norm_inst))
    {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'universe.instruments' excludes '{norm_inst}'"
        )));
    }
    let locked_spec = doc
        .universe
        .instrument_specs
        .iter()
        .find(|s| s.canonical_instrument.eq_ignore_ascii_case(&norm_inst))
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "{REASON_PREREGISTRATION_MISMATCH}: field 'universe.instrument_specs' missing '{norm_inst}'"
            ))
        })?;
    let spec_prefix = format!("universe.instrument_specs.{norm_inst}");
    check_eq_field(
        &format!("{spec_prefix}.base_currency"),
        &input.instrument_spec.base_currency.to_ascii_uppercase(),
        &locked_spec.base_currency.to_ascii_uppercase(),
    )?;
    check_eq_field(
        &format!("{spec_prefix}.quote_currency"),
        &input.instrument_spec.quote_currency.to_ascii_uppercase(),
        &locked_spec.quote_currency.to_ascii_uppercase(),
    )?;
    check_dec_field(
        &format!("{spec_prefix}.contract_size"),
        input.instrument_spec.contract_size,
        &locked_spec.contract_size,
    )?;
    check_dec_field(
        &format!("{spec_prefix}.tick_size"),
        input.instrument_spec.tick_size,
        &locked_spec.tick_size,
    )?;
    check_dec_field(
        &format!("{spec_prefix}.lot_min"),
        input.instrument_spec.lot_min,
        &locked_spec.lot_min,
    )?;
    check_dec_field(
        &format!("{spec_prefix}.lot_step"),
        input.instrument_spec.lot_step,
        &locked_spec.lot_step,
    )?;
    check_dec_field(
        &format!("{spec_prefix}.margin_requirement_rate"),
        input.instrument_spec.margin_requirement_rate,
        &locked_spec.margin_requirement_rate,
    )?;

    // 6. Verify swap mode is declared in [[trials]].
    let swap_str = input.swap_mode.as_str();
    if !doc.trials.iter().any(|t| t.swap_mode == swap_str) {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'swap_mode' value '{swap_str}' is not declared in preregistration trials"
        )));
    }

    // 7. Verify bar definition.
    check_eq_field(
        "bar_definition.day_boundary_utc",
        &input.day_boundary_utc,
        &doc.bar_definition.day_boundary_utc,
    )?;
    check_eq_field(
        "bar_definition.weekend_rule",
        &input.weekend_rule,
        &doc.bar_definition.weekend_rule,
    )?;
    check_eq_field(
        "bar_definition.derived_daily_algorithm",
        &input.derived_daily_algorithm,
        &doc.bar_definition.derived_daily_algorithm,
    )?;

    // 8. Verify calendar version & locked SHA-256 (reject PENDING_P0A_25_MERGE fail-closed!).
    if doc.calendar.sha256 == CALENDAR_SHA256_PENDING_P0A25 || !is_hex_sha256(&doc.calendar.sha256)
    {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'calendar.sha256' is not yet finalized ('{}'); waiting for P0A-25 merge",
            doc.calendar.sha256
        )));
    }
    check_eq_field(
        "calendar.version",
        &input.calendar_version,
        &doc.calendar.version,
    )?;
    check_eq_field(
        "calendar.sha256",
        &input.calendar_sha256,
        &doc.calendar.sha256,
    )?;

    // 9. Verify all pinned config versions, SHA-256s, gap profile status, and K-41 data_cutoff.
    check_eq_field(
        "configs.forecast_combination.version",
        &input.forecast_version,
        &doc.configs.forecast_combination.version,
    )?;
    check_eq_field(
        "configs.forecast_combination.sha256",
        &input.forecast_sha256,
        &doc.configs.forecast_combination.sha256,
    )?;
    check_eq_field(
        "configs.cost_model.version",
        &input.cost_model_version,
        &doc.configs.cost_model.version,
    )?;
    check_eq_field(
        "configs.cost_model.sha256",
        &input.cost_model_sha256,
        &doc.configs.cost_model.sha256,
    )?;
    check_eq_field(
        "configs.master_rules.version",
        &input.master_rules_version,
        &doc.configs.master_rules.version,
    )?;
    check_eq_field(
        "configs.master_rules.sha256",
        &input.master_rules_sha256,
        &doc.configs.master_rules.sha256,
    )?;
    check_eq_field(
        "configs.gap_profile.version",
        &input.gap_profile_version,
        &doc.configs.gap_profile.version,
    )?;
    check_eq_field(
        "configs.gap_profile.status",
        &input.gap_profile_status,
        &doc.configs.gap_profile.status,
    )?;
    if input.gap_profile_status != GAP_PROFILE_STATUS_CALIBRATED_OD22 {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'configs.gap_profile.status' must be '{GAP_PROFILE_STATUS_CALIBRATED_OD22}', got '{}'",
            input.gap_profile_status
        )));
    }
    check_eq_field(
        "configs.gap_profile.sha256",
        &input.gap_profile_sha256,
        &doc.configs.gap_profile.sha256,
    )?;

    let forward_start = utc_from_text(&doc.periods.forward_start)?;
    let locked_cutoff = utc_from_text(&doc.configs.gap_profile.data_cutoff)?;
    if input.gap_profile_data_cutoff != locked_cutoff {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'configs.gap_profile.data_cutoff' mismatch: got '{}', expected '{}'",
            input.gap_profile_data_cutoff, locked_cutoff
        )));
    }
    if locked_cutoff >= forward_start {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'configs.gap_profile.data_cutoff' ({locked_cutoff}) must be strictly before periods.forward_start ({forward_start}) (K-41)"
        )));
    }

    if input.calendar_valid_from > input.calendar_valid_to {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: calendar.valid_from ({}) must be <= calendar.valid_to ({})",
            input.calendar_valid_from, input.calendar_valid_to
        )));
    }
    let allowed_decision_start = utc_from_text(&doc.periods.in_sample_start).map_err(|e| {
        DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'periods.in_sample_start' invalid timestamp '{}': {e}",
            doc.periods.in_sample_start
        ))
    })?;
    let cal_end_utc = input
        .calendar_valid_to
        .and_hms_opt(23, 59, 59)
        .unwrap()
        .and_utc();
    if cal_end_utc < forward_start {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'calendar.valid_to' ({}) must cover periods.forward_start ({forward_start})",
            input.calendar_valid_to
        )));
    }
    if input.run_end_utc < allowed_decision_start || input.run_end_utc > cal_end_utc {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'run_end_utc' ({}) outside proof window [{}, {}]",
            input.run_end_utc, allowed_decision_start, cal_end_utc
        )));
    }
    let allowed_decision_end = input.run_end_utc;

    // 10. Verify DB provenance: ALL artifacts, ALL raw payload pages, ALL read H1 bars must be
    //     in {reconstructed_historical, forward_recorded}. Zero synthetic/sample/unknown allowed.
    let prov = &input.provenance;
    if prov.raw_artifacts.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_artifacts table is empty; real data origin cannot be proven"
        )));
    }
    let mut artifact_keys = BTreeSet::new();
    let mut all_forward_recorded = true;
    let mut artifact_lines = Vec::with_capacity(prov.raw_artifacts.len());
    for (run_id, artifact_id, origin) in &prov.raw_artifacts {
        if !is_allowed_real_origin(*origin) {
            return Err(DomainError::ValidationError(format!(
                "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_artifact ({run_id}, {artifact_id}) has origin {:?}, expected reconstructed_historical or forward_recorded",
                origin.map(|o| o.as_str())
            )));
        }
        let o = origin.unwrap();
        if o != DataOriginClass::ForwardRecorded {
            all_forward_recorded = false;
        }
        artifact_keys.insert((run_id.as_str(), artifact_id.as_str()));
        artifact_lines.push(format!("A|{run_id}|{artifact_id}|{}\n", o.as_str()));
    }

    let mut page_lines = Vec::with_capacity(prov.raw_payload_pages.len());
    for (page_id, origin) in &prov.raw_payload_pages {
        if !is_allowed_real_origin(*origin) {
            return Err(DomainError::ValidationError(format!(
                "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_payload_pages row {page_id} has origin {:?}, expected reconstructed_historical or forward_recorded",
                origin.map(|o| o.as_str())
            )));
        }
        let o = origin.unwrap();
        if o != DataOriginClass::ForwardRecorded {
            all_forward_recorded = false;
        }
        page_lines.push(format!("P|{page_id}|{}\n", o.as_str()));
    }

    if prov.read_h1_bars.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: no H1 bars provided for real forward provenance verification"
        )));
    }
    let mut h1_lines = Vec::with_capacity(prov.read_h1_bars.len());
    for (obs_id, run_id, artifact_id, origin) in &prov.read_h1_bars {
        if !is_allowed_real_origin(*origin) {
            return Err(DomainError::ValidationError(format!(
                "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: H1 observation_id={obs_id} ({run_id}, {artifact_id}) has origin {:?}, expected reconstructed_historical or forward_recorded",
                origin.map(|o| o.as_str())
            )));
        }
        if !artifact_keys.contains(&(run_id.as_str(), artifact_id.as_str())) {
            return Err(DomainError::ValidationError(format!(
                "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: H1 observation_id={obs_id} references unverified artifact ({run_id}, {artifact_id})"
            )));
        }
        let o = origin.unwrap();
        if o != DataOriginClass::ForwardRecorded {
            all_forward_recorded = false;
        }
        h1_lines.push(format!(
            "H|{obs_id}|{run_id}|{artifact_id}|{}\n",
            o.as_str()
        ));
    }

    artifact_lines.sort();
    page_lines.sort();
    h1_lines.sort();
    let mut hasher = Sha256::new();
    hasher.update(b"aiges-preregistered-real-forward-proof-v1\0");
    hasher.update(actual_sha.as_bytes());
    hasher.update(b"\0forward\0");
    hasher.update(
        format!(
            "W|{}|{}\n",
            allowed_decision_start.to_rfc3339(),
            allowed_decision_end.to_rfc3339()
        )
        .as_bytes(),
    );
    for l in artifact_lines {
        hasher.update(l.as_bytes());
    }
    for l in page_lines {
        hasher.update(l.as_bytes());
    }
    for l in h1_lines {
        hasher.update(l.as_bytes());
    }
    let digest_bytes = hasher.finalize();
    let mut provenance_digest_sha256 = [0u8; 32];
    provenance_digest_sha256.copy_from_slice(&digest_bytes);

    let prereg_bytes = hex::decode(&actual_sha).map_err(|e| {
        DomainError::ValidationError(format!("invalid preregistration sha256 hex: {e}"))
    })?;
    let mut preregistration_sha256 = [0u8; 32];
    preregistration_sha256.copy_from_slice(&prereg_bytes);

    let effective_data_origin = if all_forward_recorded {
        DataOriginClass::ForwardRecorded
    } else {
        DataOriginClass::ReconstructedHistorical
    };

    let cal_bytes = hex::decode(&input.calendar_sha256).map_err(|e| {
        DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'calendar.sha256' invalid hex: {e}"
        ))
    })?;
    if cal_bytes.len() != 32 {
        return Err(DomainError::ValidationError(format!(
            "{REASON_PREREGISTRATION_MISMATCH}: field 'calendar.sha256' must decode to 32 bytes"
        )));
    }
    let mut calendar_sha256 = [0u8; 32];
    calendar_sha256.copy_from_slice(&cal_bytes);

    Ok(PreregisteredForwardOriginProof {
        preregistration_id: FixedText64::from_str_checked(
            "preregistration_id",
            &doc.preregistration_id,
        )?,
        preregistration_sha256,
        provenance_digest_sha256,
        purpose: EwmacDataPurpose::Forward,
        effective_data_origin,
        forward_start,
        allowed_decision_start,
        allowed_decision_end,
        swap_mode: input.swap_mode,
        instrument: FixedText64::from_str_checked("universe.instruments", &norm_inst)?,
        calendar_version: FixedText64::from_str_checked(
            "calendar.version",
            &input.calendar_version,
        )?,
        calendar_sha256,
        verified_artifact_count: prov.raw_artifacts.len(),
        verified_raw_page_count: prov.raw_payload_pages.len(),
        verified_h1_bar_count: prov.read_h1_bars.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::config_sha256;
    use rust_decimal_macros::dec;

    const EMBEDDED_LOCKED_TOML: &str =
        include_str!("../../../docs/research/preregistration/ewmac-16-64-v1.toml");

    fn sample_params() -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        m.insert("ema_fast".into(), "16".into());
        m.insert("ema_slow".into(), "64".into());
        m.insert("vol_ewma_span".into(), "32".into());
        m.insert("atr_period".into(), "20".into());
        m.insert("forecast_scalar".into(), "4.1".into());
        m.insert("entry_atr_mult".into(), "0.25".into());
        m.insert("sl_atr_mult".into(), "4".into());
        m.insert("warmup_bars".into(), "300".into());
        m.insert("timeout_trading_days".into(), "250".into());
        m.insert("expiry_hours".into(), "24".into());
        m.insert("max_quote_age_seconds".into(), "3600".into());
        m.insert("cost_atr_max_ratio".into(), "0.2".into());
        m.insert("swap_expected_nights".into(), "70".into());
        m
    }

    fn finalized_toml_and_input() -> (String, String, RealForwardAuditInput) {
        let cal_sha = config_sha256(include_str!(
            "../../../config/venue_calendar.exness_v0_4.toml"
        ));
        let toml = EMBEDDED_LOCKED_TOML.to_string();
        let sha = preregistration_sha256_lf(&toml);
        let input = RealForwardAuditInput {
            purpose: EwmacDataPurpose::Forward,
            strategy_id: "ewmac-16-64".into(),
            strategy_version: "v1".into(),
            parameters: sample_params(),
            instrument: "EURUSD".into(),
            swap_mode: SwapMode::Zero,
            day_boundary_utc: "00:00".into(),
            weekend_rule: "merge_sunday_into_monday".into(),
            derived_daily_algorithm: "derived_daily_h1_v2".into(),
            calendar_version: "exness_calendar_v0.4".into(),
            calendar_sha256: cal_sha,
            calendar_valid_from: NaiveDate::from_ymd_opt(2025, 10, 1).unwrap(),
            calendar_valid_to: NaiveDate::from_ymd_opt(2028, 1, 31).unwrap(),
            run_end_utc: utc_from_text("2027-01-15T00:00:00Z").unwrap(),
            forecast_version: "forecast-combination-ewmac-v1.0".into(),
            forecast_sha256: "d7ea2249af216c7dd644af23b4142d366bd2d349306d8f6c1bf44c1c8ba81cff"
                .into(),
            cost_model_version: "fx-cost-synthetic-v0.1".into(),
            cost_model_sha256: "7152cdcb6092e134ef5c7a66d93ea3f99cdcbe5f9d1141705029216ec650780c"
                .into(),
            master_rules_version: "master-rules-tier1-exploratory-v0.2".into(),
            master_rules_sha256: "932a26cfd364cf5e51e59e3fa5930f5ec743facf0ecf7ed4407ad6c4826dfb37"
                .into(),
            gap_profile_version: "gap-profile-exness-fx-h1-v0.2".into(),
            gap_profile_status: GAP_PROFILE_STATUS_CALIBRATED_OD22.into(),
            gap_profile_sha256: "67d034a921bf0898719f01fc4886fbc8b346aa6d89d1a2ca06e21b633a3b74b8"
                .into(),
            gap_profile_data_cutoff: utc_from_text("2026-12-18T22:00:00.000000Z").unwrap(),
            instrument_spec: InstrumentSpecEntry {
                canonical_instrument: "EURUSD".into(),
                base_currency: "EUR".into(),
                quote_currency: "USD".into(),
                contract_size: dec!(100000),
                tick_size: dec!(0.00001),
                lot_min: dec!(0.01),
                lot_step: dec!(0.01),
                margin_requirement_rate: dec!(0.01),
            },
            provenance: RealProvenanceAuditInput {
                raw_artifacts: vec![(
                    "run-1".into(),
                    "art-1".into(),
                    Some(DataOriginClass::ForwardRecorded),
                )],
                raw_payload_pages: vec![(1, Some(DataOriginClass::ForwardRecorded))],
                read_h1_bars: vec![(
                    1,
                    "run-1".into(),
                    "art-1".into(),
                    Some(DataOriginClass::ForwardRecorded),
                )],
            },
        };
        (toml, sha, input)
    }

    #[test]
    fn embedded_preregistration_hash_and_config_shas_match_repo_files() {
        assert_eq!(
            preregistration_sha256_lf(EMBEDDED_LOCKED_TOML),
            PREREGISTRATION_EWMAC_V1_SHA256
        );
        let doc = parse_preregistration_document_from_str(EMBEDDED_LOCKED_TOML).unwrap();
        assert_eq!(
            doc.calendar.sha256,
            config_sha256(include_str!(
                "../../../config/venue_calendar.exness_v0_4.toml"
            ))
        );
        assert_eq!(
            doc.configs.forecast_combination.sha256,
            config_sha256(include_str!(
                "../../../config/forecast_combination.ewmac_v1.toml"
            ))
        );
        assert_eq!(
            doc.configs.cost_model.sha256,
            config_sha256(include_str!(
                "../../../config/cost_model.fx_exploratory_v0_1.toml"
            ))
        );
        assert_eq!(
            doc.configs.master_rules.sha256,
            config_sha256(include_str!(
                "../../../config/master_rules.tier1_exploratory_v0_2.toml"
            ))
        );
        assert_eq!(
            doc.configs.gap_profile.sha256,
            config_sha256(include_str!(
                "../../../config/gap_profile.exness_fx_h1_v0_2.toml"
            ))
        );
        assert_eq!(
            doc.strategy_spec_sha256,
            config_sha256(include_str!(
                "../../../docs/research/strategies/ewmac-16-64-v1.md"
            ))
        );
    }

    #[test]
    fn locked_verifier_rejects_pending_calendar_and_single_byte_change() {
        let (_, _, input) = finalized_toml_and_input();
        assert!(PreregisteredForwardOriginProof::verify_locked_ewmac_v1(
            EMBEDDED_LOCKED_TOML,
            &input
        )
        .is_ok());

        let pending_toml =
            EMBEDDED_LOCKED_TOML.replace(&input.calendar_sha256, CALENDAR_SHA256_PENDING_P0A25);
        let pending_sha = preregistration_sha256_lf(&pending_toml);
        let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
            &pending_toml,
            &pending_sha,
            &input,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("calendar.sha256"), "got: {err}");

        let tampered = format!("{EMBEDDED_LOCKED_TOML} ");
        let err = PreregisteredForwardOriginProof::verify_locked_ewmac_v1(&tampered, &input)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(REASON_PREREGISTRATION_HASH_MISMATCH),
            "got: {err}"
        );
    }

    #[test]
    fn verifier_rejects_historical_evaluation_and_every_field_mismatch() {
        let (toml, sha, base) = finalized_toml_and_input();
        assert!(
            PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
                &toml, &sha, &base
            )
            .is_ok()
        );

        let mut hist = base.clone();
        hist.purpose = EwmacDataPurpose::HistoricalEvaluation;
        let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
            &toml, &sha, &hist,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains(REASON_HISTORICAL_EVALUATION_LOCKED));

        let mut cases: Vec<(&str, RealForwardAuditInput)> = Vec::new();
        macro_rules! bad {
            ($name:expr, |$i:ident| $body:block) => {{
                let mut $i = base.clone();
                $body
                cases.push(($name, $i));
            }};
        }
        bad!("strategy_id", |i| {
            i.strategy_id = "other".into();
        });
        bad!("strategy_version", |i| {
            i.strategy_version = "v2".into();
        });
        bad!("parameters.ema_fast", |i| {
            i.parameters.insert("ema_fast".into(), "8".into());
        });
        bad!("universe.instruments", |i| {
            i.instrument = "EURGBP".into();
        });
        bad!("tick_size", |i| {
            i.instrument_spec.tick_size = dec!(0.0001);
        });
        bad!("day_boundary_utc", |i| {
            i.day_boundary_utc = "01:00".into();
        });
        bad!("calendar.version", |i| {
            i.calendar_version = "exness_calendar_v0.3".into();
        });
        bad!("calendar.sha256", |i| {
            i.calendar_sha256 = "b".repeat(64);
        });
        bad!("configs.forecast_combination.sha256", |i| {
            i.forecast_sha256 = "b".repeat(64);
        });
        bad!("configs.cost_model.sha256", |i| {
            i.cost_model_sha256 = "b".repeat(64);
        });
        bad!("configs.master_rules.sha256", |i| {
            i.master_rules_sha256 = "b".repeat(64);
        });
        bad!("configs.gap_profile.status", |i| {
            i.gap_profile_status = "synthetic_test_only".into();
        });
        bad!("configs.gap_profile.sha256", |i| {
            i.gap_profile_sha256 = "b".repeat(64);
        });
        bad!("configs.gap_profile.data_cutoff", |i| {
            i.gap_profile_data_cutoff = utc_from_text("2027-01-05T00:00:00Z").unwrap();
        });

        for (expected_field, bad_input) in cases {
            let err = PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
                &toml, &sha, &bad_input,
            )
            .unwrap_err()
            .to_string();
            assert!(
                err.contains(expected_field),
                "expected error mentioning '{expected_field}', got: {err}"
            );
        }
    }
}
