use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Explicit classification of data provenance quality per P0-A Data Policy.
/// Prevents reconstructed or sample data from ever being mislabeled as genuine historical PIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataOriginClass {
    /// Official exchange schema sample (short window, verifies format/parser, not historical depth).
    OfficialSchemaSample,
    /// Reconstructed historical dataset (explicitly NOT true historical PIT / survivorship-complete).
    ReconstructedHistorical,
    /// Forward-recorded data captured live with actual `received_at` / `available_at`.
    ForwardRecorded,
}

impl DataOriginClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OfficialSchemaSample => "official_schema_sample",
            Self::ReconstructedHistorical => "reconstructed_historical",
            Self::ForwardRecorded => "forward_recorded",
        }
    }
}

/// Provenance timestamps (legacy six-field shape; full contract in ARCHITECTURE Bab 7.5, task T0-07).
/// Unknown historical availability timestamps must remain `None` — never fabricated.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TimestampSet {
    /// Market event date/time (e.g., trading date or exchange event time).
    pub event_time: Option<String>,
    /// Timestamp published by authoritative source (e.g., E0X3 `submitDateTime`).
    pub source_published_at: Option<String>,
    /// Actual wall-clock timestamp when AIGES ingested/received the payload.
    pub received_at: String,
    /// Earliest timestamp the record may be consumed by Research Engine without look-ahead.
    /// `None` if historical availability cannot be verified.
    pub available_at: Option<String>,
    pub valid_from: Option<String>,
    pub valid_to: Option<String>,
}

/// Immutable raw source artifact metadata stored before normalization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawArtifact {
    pub artifact_id: String,
    pub provider: String,
    pub source_product: String,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub sha256_hex: String,
    pub origin_class: DataOriginClass,
    pub schema_version: String,
    pub received_at: String,
    pub limitations: Vec<String>,
}

/// Run-level provenance record written per ingestion execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceRecord {
    pub run_id: String,
    pub pipeline_version: String,
    pub origin_class: DataOriginClass,
    pub started_at: String,
    pub artifact_count: usize,
    pub canonical_digest_sha256: String,
    pub explicit_limitations: Vec<String>,
}

/// Auditable integrity report produced by the P0-A vertical slice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrityReport {
    pub run_id: String,
    pub pipeline_version: String,
    pub origin_class: DataOriginClass,
    pub canonical_digest_sha256: String,
    pub artifacts_ingested: usize,
    pub instruments_total: usize,
    pub instruments_with_verified_isin: usize,
    pub instruments_without_isin: usize,
    pub daily_bars_valid: usize,
    pub daily_bars_missing_open: usize,
    pub daily_bars_with_open: usize,
    pub daily_bars_unverified_zero_trade: usize,
    pub index_bars_valid: usize,
    pub corporate_actions_valid: usize,
    pub corporate_actions_post_ex_revisions: usize,
    pub trading_state_events_valid: usize,
    pub quarantine_total: usize,
    pub quarantine_by_reason: BTreeMap<String, usize>,
    pub explicit_limitations: Vec<String>,
    pub p0a_gate_note: String,
}
