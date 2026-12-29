//! Forecast, gate, and signal-family contracts (PRD Bab 7.6, `FR-RESEARCH-21`, ROADMAP B-09).
//!
//! Pure data types and fail-closed configuration loading (ADR-031, ADR-032).
//! No business combination algorithm lives here; combination is implemented in `aiges-research`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::config::config_sha256;
use crate::decision::{Direction, EvidenceItem};
use crate::error::{DomainError, DomainResult};

pub const FORECAST_COMBINATION_EXPLORATORY_VERSION: &str = "forecast-combination-exploratory-v0.1";
pub const CONFIG_STATUS_EXPLORATORY_OD17: &str = "exploratory_assumption_od17_open";
pub const FORECAST_COMBINATION_EWMAC_V1_VERSION: &str = "forecast-combination-ewmac-v1.0";
pub const CONFIG_STATUS_LOCKED_K48_K51: &str = "locked_k48_k51";

/// Intra-family aggregation rule (one family, one vote — PRD Bab 7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntraFamilyAggregation {
    /// Arithmetic mean of all forecast sources within the same family.
    EqualMean,
}

impl IntraFamilyAggregation {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::EqualMean => "equal_mean",
        }
    }
}

/// Inter-family weighting policy. P0 strictly allows only equal weighting across families;
/// non-equal weights are deferred to P1 (`FR-RESEARCH-11`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterFamilyWeighting {
    Equal,
}

impl InterFamilyWeighting {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Equal => "equal",
        }
    }
}

/// Versioned, SHA-256-hashed forecast combination configuration (ADR-032, OD-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastCombinationConfig {
    pub version: String,
    pub sha256: String,
    pub status: String,
    pub scale_min: Decimal,
    pub scale_max: Decimal,
    pub abstain_threshold: Decimal,
    pub intra_family_aggregation: IntraFamilyAggregation,
    pub inter_family_weighting: InterFamilyWeighting,
    pub registered_families: Vec<String>,
}

impl ForecastCombinationConfig {
    pub fn is_family_registered(&self, family: &str) -> bool {
        self.registered_families.iter().any(|f| f == family)
    }
}

/// Declared output contract for a Research input source (`FR-RESEARCH-21`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceOutputContract {
    Forecast {
        definition: String,
        scale_min: Decimal,
        scale_max: Decimal,
    },
    Gate {
        rule_id: String,
    },
}

/// Declaration of a signal/gate source registered for combination (`FR-RESEARCH-21`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDeclaration {
    pub id: String,
    pub version: String,
    pub family: String,
    pub output: SourceOutputContract,
}

/// One numeric forecast value emitted by a declared forecast source at `decision_time`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastValue {
    pub source_id: String,
    pub family: String,
    pub value: Decimal,
    pub decision_time: DateTime<Utc>,
}

/// Deterministic gate outcome status (`FR-RESEARCH-21`, PRD Bab 7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GateStatus {
    Pass,
    Reduce,
    Block,
}

impl GateStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Reduce => "REDUCE",
            Self::Block => "BLOCK",
        }
    }
}

/// Output of a deterministic gate source applied AFTER net forecast combination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateOutcome {
    pub source_id: String,
    pub rule_id: String,
    pub status: GateStatus,
    /// Size multiplier in `(0, 1]` when `status == GateStatus::Reduce`; `None` otherwise.
    pub size_multiplier: Option<Decimal>,
    pub reason: String,
    /// Instant the gate was evaluated; must equal the combination `decision_time`.
    pub decision_time: DateTime<Utc>,
}

/// Regime sizing contract field (PRD Bab 7.6: regime is a size multiplier, never an entry trigger).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegimeSizingContext {
    pub regime_label: String,
    pub size_multiplier: Decimal,
}

/// Per-family aggregated forecast breakdown (one family, one vote).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyForecastBreakdown {
    pub family: String,
    pub source_ids: Vec<String>,
    pub family_forecast: Decimal,
}

/// Counterfactual snapshot stored whenever a directional candidate is blocked by a gate
/// so C-09 / SAKSI can evaluate gate usefulness (`FR-RESEARCH-21`, `FR-SAKSI-05`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateCounterfactualRecord {
    pub net_forecast: Decimal,
    pub candidate_direction: Direction,
    pub blocking_gates: Vec<GateOutcome>,
    pub reducing_gates: Vec<GateOutcome>,
    pub decision_time: DateTime<Utc>,
}

/// Decision emitted by forecast + gate combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CombinedDecision {
    Candidate,
    Abstain,
    BlockedByGate,
}

impl CombinedDecision {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Candidate => "CANDIDATE",
            Self::Abstain => "ABSTAIN",
            Self::BlockedByGate => "BLOCKED_BY_GATE",
        }
    }
}

/// Deterministic output of pure forecast & gate combination (`FR-RESEARCH-21`, `FR-RESEARCH-06/09`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForecastCombinationOutput {
    pub config_version: String,
    pub config_sha256: String,
    pub config_status: String,
    pub decision_time: DateTime<Utc>,
    pub decision: CombinedDecision,
    /// Direction derived from sign of `net_forecast` when `|net_forecast| >= abstain_threshold`.
    /// Preserved on `BlockedByGate` for counterfactual evaluation.
    pub direction: Option<Direction>,
    /// Equal-weighted net forecast across participating families (never altered by gates).
    pub net_forecast: Decimal,
    pub family_count: usize,
    pub family_breakdowns: Vec<FamilyForecastBreakdown>,
    /// Combined size multiplier from all `REDUCE` gates (`1` when none).
    pub gate_size_multiplier: Decimal,
    /// Contract field for Risk sizing (regime is a size multiplier, never an entry trigger).
    pub regime_sizing: Option<RegimeSizingContext>,
    /// All evaluated gate outcomes in deterministic order.
    pub gate_outcomes: Vec<GateOutcome>,
    /// Populated when `decision == CombinedDecision::Abstain` (`FR-RESEARCH-09`).
    pub abstain_reason: Option<String>,
    /// Populated when `decision == CombinedDecision::BlockedByGate` for C-09 counterfactuals.
    pub counterfactual: Option<GateCounterfactualRecord>,
    /// Explanatory evidence only (`FR-RESEARCH-06`); never a decision mechanism or probability.
    pub supporting_evidence: Vec<EvidenceItem>,
    pub opposing_evidence: Vec<EvidenceItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawForecastCombinationConfig {
    version: Option<String>,
    status: Option<String>,
    scale_min: Option<String>,
    scale_max: Option<String>,
    abstain_threshold: Option<String>,
    intra_family_aggregation: Option<String>,
    inter_family_weighting: Option<String>,
    registered_families: Option<Vec<String>>,
    /// Explicitly rejected in P0: non-equal / custom weights are forbidden until P1 (`FR-RESEARCH-11`).
    family_weights: Option<BTreeMap<String, String>>,
}

fn required<T>(value: Option<T>, field: &str) -> DomainResult<T> {
    value.ok_or_else(|| {
        DomainError::ValidationError(format!("missing required config field '{field}'"))
    })
}

fn parse_decimal(field: &str, raw: &str) -> DomainResult<Decimal> {
    Decimal::from_str(raw.trim()).map_err(|err| {
        DomainError::ValidationError(format!(
            "config field '{field}' must be a decimal string, got '{raw}': {err}"
        ))
    })
}

/// Parses and validates a versioned forecast combination TOML document fail-closed (ADR-032).
pub fn load_forecast_combination_config_from_str(
    content: &str,
) -> DomainResult<ForecastCombinationConfig> {
    let raw: RawForecastCombinationConfig = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid forecast combination TOML: {err}"))
    })?;

    let version = required(raw.version, "version")?;
    let status = required(raw.status, "status")?;
    match (version.as_str(), status.as_str()) {
        (FORECAST_COMBINATION_EXPLORATORY_VERSION, CONFIG_STATUS_EXPLORATORY_OD17)
        | (FORECAST_COMBINATION_EWMAC_V1_VERSION, CONFIG_STATUS_LOCKED_K48_K51) => {}
        (FORECAST_COMBINATION_EXPLORATORY_VERSION, other) => {
            return Err(DomainError::ValidationError(format!(
                "forecast combination config status must be '{CONFIG_STATUS_EXPLORATORY_OD17}', got '{other}'"
            )));
        }
        (FORECAST_COMBINATION_EWMAC_V1_VERSION, other) => {
            return Err(DomainError::ValidationError(format!(
                "forecast combination config status must be '{CONFIG_STATUS_LOCKED_K48_K51}', got '{other}'"
            )));
        }
        (other, _) => {
            return Err(DomainError::ValidationError(format!(
                "unknown forecast combination config version '{other}' (known: {FORECAST_COMBINATION_EXPLORATORY_VERSION}, {FORECAST_COMBINATION_EWMAC_V1_VERSION})"
            )));
        }
    }

    if raw.family_weights.is_some() {
        return Err(DomainError::ValidationError(
            "custom 'family_weights' are forbidden in P0; inter-family weighting must be strictly equal (FR-RESEARCH-11 is P1)"
                .to_string(),
        ));
    }

    let scale_min = parse_decimal("scale_min", &required(raw.scale_min, "scale_min")?)?;
    let scale_max = parse_decimal("scale_max", &required(raw.scale_max, "scale_max")?)?;
    if scale_min >= Decimal::ZERO || scale_max <= Decimal::ZERO || scale_min >= scale_max {
        return Err(DomainError::ValidationError(format!(
            "forecast scale must satisfy scale_min < 0 < scale_max, got [{scale_min}, {scale_max}]"
        )));
    }

    let abstain_threshold = parse_decimal(
        "abstain_threshold",
        &required(raw.abstain_threshold, "abstain_threshold")?,
    )?;
    let max_abs_scale = scale_min.abs().min(scale_max.abs());
    if abstain_threshold <= Decimal::ZERO || abstain_threshold > max_abs_scale {
        return Err(DomainError::ValidationError(format!(
            "config field 'abstain_threshold' must be > 0 and <= {max_abs_scale}, got {abstain_threshold}"
        )));
    }

    let intra_raw = required(raw.intra_family_aggregation, "intra_family_aggregation")?;
    let intra_family_aggregation = match intra_raw.as_str() {
        "equal_mean" => IntraFamilyAggregation::EqualMean,
        other => {
            return Err(DomainError::ValidationError(format!(
                "unsupported intra_family_aggregation '{other}' (supported: equal_mean)"
            )))
        }
    };

    let inter_raw = required(raw.inter_family_weighting, "inter_family_weighting")?;
    let inter_family_weighting = match inter_raw.as_str() {
        "equal" => InterFamilyWeighting::Equal,
        other => {
            return Err(DomainError::ValidationError(format!(
                "unsupported inter_family_weighting '{other}': P0 requires strictly 'equal' (FR-RESEARCH-11 is P1)"
            )))
        }
    };

    let raw_families = required(raw.registered_families, "registered_families")?;
    if raw_families.is_empty() {
        return Err(DomainError::ValidationError(
            "config field 'registered_families' must contain at least one family".to_string(),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut registered_families = Vec::with_capacity(raw_families.len());
    for (idx, fam) in raw_families.into_iter().enumerate() {
        let trimmed = fam.trim();
        if trimmed.is_empty() || trimmed != fam {
            return Err(DomainError::ValidationError(format!(
                "registered_families[{idx}] must be non-empty without leading/trailing whitespace"
            )));
        }
        if !seen.insert(fam.clone()) {
            return Err(DomainError::ValidationError(format!(
                "duplicate family '{fam}' in registered_families"
            )));
        }
        registered_families.push(fam);
    }

    Ok(ForecastCombinationConfig {
        version,
        sha256: config_sha256(content),
        status,
        scale_min,
        scale_max,
        abstain_threshold,
        intra_family_aggregation,
        inter_family_weighting,
        registered_families,
    })
}

/// Loads a versioned forecast combination TOML file fail-closed (ADR-032).
pub fn load_forecast_combination_config(path: &Path) -> DomainResult<ForecastCombinationConfig> {
    let content = std::fs::read_to_string(path).map_err(|err| {
        DomainError::IoError(format!(
            "failed to read config file '{}': {err}",
            path.display()
        ))
    })?;
    load_forecast_combination_config_from_str(&content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    const REPO_TOML: &str =
        include_str!("../../../config/forecast_combination.exploratory_v0_1.toml");

    #[test]
    fn repo_forecast_combination_config_loads_with_hash() {
        let cfg = load_forecast_combination_config_from_str(REPO_TOML)
            .expect("repo forecast combination config must load");
        assert_eq!(cfg.version, FORECAST_COMBINATION_EXPLORATORY_VERSION);
        assert_eq!(cfg.status, CONFIG_STATUS_EXPLORATORY_OD17);
        assert_eq!(cfg.sha256.len(), 64);
        assert_eq!(cfg.scale_min, dec!(-20));
        assert_eq!(cfg.scale_max, dec!(20));
        assert_eq!(cfg.abstain_threshold, dec!(5));
        assert_eq!(
            cfg.intra_family_aggregation,
            IntraFamilyAggregation::EqualMean
        );
        assert_eq!(cfg.inter_family_weighting, InterFamilyWeighting::Equal);
        assert!(cfg.is_family_registered("trend_following"));
        assert!(cfg.is_family_registered("carry"));
    }

    #[test]
    fn config_with_non_equal_or_custom_weights_is_rejected_fail_closed() {
        let weighted_mode = REPO_TOML.replace(
            "inter_family_weighting = \"equal\"",
            "inter_family_weighting = \"weighted\"",
        );
        assert!(load_forecast_combination_config_from_str(&weighted_mode).is_err());

        let with_custom_weights =
            format!("{REPO_TOML}\n[family_weights]\ntrend_following = \"0.7\"\ncarry = \"0.3\"\n");
        assert!(load_forecast_combination_config_from_str(&with_custom_weights).is_err());

        let wrong_status = REPO_TOML.replace(CONFIG_STATUS_EXPLORATORY_OD17, "final");
        assert!(load_forecast_combination_config_from_str(&wrong_status).is_err());

        let invalid_scale = REPO_TOML.replace("scale_min = \"-20\"", "scale_min = \"5\"");
        assert!(load_forecast_combination_config_from_str(&invalid_scale).is_err());

        let invalid_threshold =
            REPO_TOML.replace("abstain_threshold = \"5\"", "abstain_threshold = \"0\"");
        assert!(load_forecast_combination_config_from_str(&invalid_threshold).is_err());
    }
}
