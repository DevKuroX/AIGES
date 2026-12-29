use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

use crate::error::{DomainError, DomainResult};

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
    /// Deterministic synthetic fixture generated in-process for tests (never real market data).
    SyntheticFixture,
}

impl DataOriginClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OfficialSchemaSample => "official_schema_sample",
            Self::ReconstructedHistorical => "reconstructed_historical",
            Self::ForwardRecorded => "forward_recorded",
            Self::SyntheticFixture => "synthetic_fixture",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "official_schema_sample" => Some(Self::OfficialSchemaSample),
            "reconstructed_historical" => Some(Self::ReconstructedHistorical),
            "forward_recorded" => Some(Self::ForwardRecorded),
            "synthetic_fixture" => Some(Self::SyntheticFixture),
            _ => None,
        }
    }
}

/// Fail-closed reason prefix required whenever non-synthetic inputs are rejected (`K-56`).
pub const REASON_NON_SYNTHETIC_INPUT: &str = "non_synthetic_input";

/// Inspected DB provenance rows fed into [`SyntheticOriginProof::from_verified_db_audit`].
/// Every entry's `origin_class` is `Option<DataOriginClass>` so missing/unparseable origins
/// fail closed instead of defaulting to synthetic (`M33`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntheticProvenanceAuditInput {
    /// `(run_id, artifact_id, parsed_origin_class)` for ALL rows in `raw_artifacts`.
    pub raw_artifacts: Vec<(String, String, Option<DataOriginClass>)>,
    /// `(page_id, parsed_origin_class)` for ALL rows in `raw_payload_pages`.
    pub raw_payload_pages: Vec<(i64, Option<DataOriginClass>)>,
    /// `(observation_id, raw_run_id, raw_artifact_id, joined_origin_class)` for ALL H1 bars read.
    pub read_h1_bars: Vec<(i64, String, String, Option<DataOriginClass>)>,
}

/// Unforgeable-by-CLI proof token that an entire DB (`raw_artifacts`, `raw_payload_pages`)
/// and every read H1 bar originated exclusively from `DataOriginClass::SyntheticFixture` (`K-56`).
///
/// Fields are private so configuration, CLI flags, or environment variables cannot fabricate one.
/// On production/worker paths this must ONLY be built by
/// `aiges_storage::SqliteMarketStore::verify_synthetic_only_db_and_h1_bars`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntheticOriginProof {
    verified_artifact_count: usize,
    verified_raw_page_count: usize,
    verified_h1_bar_count: usize,
    provenance_digest_sha256: [u8; 32],
}

impl SyntheticOriginProof {
    /// Verifies that every `raw_artifacts` row, every `raw_payload_pages` row (even unread),
    /// and every read H1 bar has explicit `DataOriginClass::SyntheticFixture` and links to a
    /// verified artifact. Fails closed with `non_synthetic_input` otherwise (`M31`, `M33`, `M36`).
    pub fn from_verified_db_audit(input: &SyntheticProvenanceAuditInput) -> DomainResult<Self> {
        if input.raw_artifacts.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: raw_artifacts table is empty; synthetic origin cannot be proven"
            )));
        }
        let mut artifact_keys = BTreeSet::new();
        let mut artifact_lines = Vec::with_capacity(input.raw_artifacts.len());
        for (run_id, artifact_id, origin) in &input.raw_artifacts {
            if *origin != Some(DataOriginClass::SyntheticFixture) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: raw_artifact ({run_id}, {artifact_id}) has origin {:?}, expected synthetic_fixture",
                    origin.map(|o| o.as_str())
                )));
            }
            artifact_keys.insert((run_id.as_str(), artifact_id.as_str()));
            artifact_lines.push(format!("A|{run_id}|{artifact_id}|synthetic_fixture\n"));
        }

        let mut page_lines = Vec::with_capacity(input.raw_payload_pages.len());
        for (page_id, origin) in &input.raw_payload_pages {
            if *origin != Some(DataOriginClass::SyntheticFixture) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: raw_payload_pages row {page_id} has origin {:?}, expected synthetic_fixture",
                    origin.map(|o| o.as_str())
                )));
            }
            page_lines.push(format!("P|{page_id}|synthetic_fixture\n"));
        }

        if input.read_h1_bars.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: no H1 bars provided for synthetic provenance verification"
            )));
        }
        let mut h1_lines = Vec::with_capacity(input.read_h1_bars.len());
        for (obs_id, run_id, artifact_id, origin) in &input.read_h1_bars {
            if *origin != Some(DataOriginClass::SyntheticFixture) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: H1 observation_id={obs_id} ({run_id}, {artifact_id}) has origin {:?}, expected synthetic_fixture",
                    origin.map(|o| o.as_str())
                )));
            }
            if !artifact_keys.contains(&(run_id.as_str(), artifact_id.as_str())) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: H1 observation_id={obs_id} references unverified artifact ({run_id}, {artifact_id})"
                )));
            }
            h1_lines.push(format!(
                "H|{obs_id}|{run_id}|{artifact_id}|synthetic_fixture\n"
            ));
        }

        artifact_lines.sort();
        page_lines.sort();
        h1_lines.sort();
        let mut hasher = Sha256::new();
        hasher.update(b"aiges-synthetic-origin-proof-v1\0");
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

        Ok(Self {
            verified_artifact_count: input.raw_artifacts.len(),
            verified_raw_page_count: input.raw_payload_pages.len(),
            verified_h1_bar_count: input.read_h1_bars.len(),
            provenance_digest_sha256,
        })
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

    pub fn digest_hex(&self) -> String {
        hex::encode(self.provenance_digest_sha256)
    }
}

/// Point-in-time timestamps of one record (ARCHITECTURE Bab 7.5, ADR-024).
///
/// Every instant is a typed UTC value. A time that is not known is `None`; it is never
/// derived from a date or from an assumed time zone. When a source publishes a time
/// without an offset, the original text is kept in `source_time_raw` and the typed
/// field stays `None`. Date-level facts (trade date, ex-date) live on the record itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimestampSet {
    /// Instant of the event or measurement, when the source states one.
    pub event_time: Option<DateTime<Utc>>,
    /// Instant the source published the information.
    pub source_published_at: Option<DateTime<Utc>>,
    /// Source time text that could not be converted to UTC without an assumption.
    pub source_time_raw: Option<String>,
    /// Instant the engine received the payload (always known).
    pub received_at: DateTime<Utc>,
    /// Earliest instant the engine may use the information. `None` = unverified.
    pub available_at: Option<DateTime<Utc>>,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    /// Instant the record was stored; set by storage.
    pub recorded_at: Option<DateTime<Utc>>,
}

/// Result of asking whether a record may be used at a given `decision_time`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointInTime {
    /// `available_at <= decision_time` and validity covers `decision_time`.
    Available,
    /// `available_at > decision_time`: using it would be look-ahead.
    NotYetAvailable,
    /// Validity bounds are known and exclude `decision_time`.
    OutsideValidity,
    /// `available_at` is unknown; the caller must not treat the record as verified.
    AvailabilityUnverified,
}

impl TimestampSet {
    /// Only `received_at` known; everything else unknown.
    pub fn received(received_at: DateTime<Utc>) -> Self {
        Self {
            event_time: None,
            source_published_at: None,
            source_time_raw: None,
            received_at,
            available_at: None,
            valid_from: None,
            valid_to: None,
            recorded_at: None,
        }
    }

    pub fn point_in_time(&self, decision_time: DateTime<Utc>) -> PointInTime {
        if self.valid_from.is_some_and(|f| decision_time < f)
            || self.valid_to.is_some_and(|t| decision_time > t)
        {
            return PointInTime::OutsideValidity;
        }
        match self.available_at {
            Some(a) if a <= decision_time => PointInTime::Available,
            Some(_) => PointInTime::NotYetAvailable,
            None => PointInTime::AvailabilityUnverified,
        }
    }
}

/// Canonical text form for storage: RFC 3339, UTC `Z`, microsecond precision.
pub fn utc_to_text(t: &DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Parses an instant that carries an explicit offset (`Z` or `+07:00`) and converts to UTC.
/// Text without an offset is rejected: the zone is never assumed.
pub fn utc_from_text(raw: &str) -> DomainResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .map(|t| t.with_timezone(&Utc))
        .map_err(|e| {
            DomainError::ValidationError(format!("timestamp without valid offset '{raw}': {e}"))
        })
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
    pub received_at: DateTime<Utc>,
    pub limitations: Vec<String>,
}

/// Run-level provenance record written per ingestion execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceRecord {
    pub run_id: String,
    pub pipeline_version: String,
    pub origin_class: DataOriginClass,
    pub started_at: DateTime<Utc>,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> DateTime<Utc> {
        utc_from_text(s).unwrap()
    }

    #[test]
    fn offsets_are_converted_and_missing_offsets_rejected() {
        assert_eq!(
            utc_to_text(&t("2021-01-11T15:30:00+07:00")),
            "2021-01-11T08:30:00.000000Z"
        );
        assert!(utc_from_text("2021-01-11T15:30:00").is_err());
        assert!(utc_from_text("2021-01-11").is_err());
        let x = t("2021-01-11T08:30:00.123456Z");
        assert_eq!(utc_from_text(&utc_to_text(&x)).unwrap(), x);
    }

    #[test]
    fn point_in_time_blocks_look_ahead_and_flags_unknown_availability() {
        let mut ts = TimestampSet::received(t("2026-12-15T10:00:00Z"));
        let decision = t("2021-01-05T09:00:00Z");
        assert_eq!(
            ts.point_in_time(decision),
            PointInTime::AvailabilityUnverified
        );
        ts.available_at = Some(t("2021-01-05T09:00:00Z"));
        assert_eq!(ts.point_in_time(decision), PointInTime::Available);
        ts.available_at = Some(t("2021-01-05T09:00:01Z"));
        assert_eq!(ts.point_in_time(decision), PointInTime::NotYetAvailable);
        ts.available_at = Some(t("2021-01-01T00:00:00Z"));
        ts.valid_to = Some(t("2021-01-04T23:59:59Z"));
        assert_eq!(ts.point_in_time(decision), PointInTime::OutsideValidity);
    }
}
