use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
