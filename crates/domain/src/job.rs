//! Job and report contracts for the engine host (ARCHITECTURE Bab 5.2, ADR-024,
//! FR-BOT-05). Types live in `domain`, state in `storage`, execution in `apps/worker`.
//!
//! Core rules encoded by the contracts:
//! - identity and version are explicit (`job_id`, `job_type`, `contract_version`);
//! - scope carries market/instruments/team/role, priority reason, and requester;
//! - input references carry versions, an `idempotency_key`, and a payload hash;
//! - timestamps are UTC typed values supplied by an injectable [`Clock`];
//! - status is one of QUEUED, RUNNING, SUCCEEDED, FAILED, CANCELLED, TIMED_OUT;
//! - reports carry reason, source references, and their own payload hash, and are
//!   recorded by the host without modifying their content.

use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{DomainError, DomainResult};
use crate::team::TeamPermission;

pub const JOB_CONTRACT_VERSION_V1: &str = "job-contract-v1";
pub const JOB_CONTRACT_VERSION: &str = "job-contract-v2";
pub const REPORT_SCHEMA_VERSION: &str = "report-schema-v1";
/// Upper bound for bounded transient retries (`FR-BOT-05`).
pub const MAX_JOB_ATTEMPTS: u32 = 5;
/// Upper bound for a single job timeout (30 days) to reject obviously invalid input.
pub const MAX_JOB_TIMEOUT_SECONDS: u32 = 30 * 24 * 60 * 60;

/// Injectable time source (ARCHITECTURE Bab 5.4). Core never calls the system clock;
/// the engine host supplies the implementation at the I/O boundary.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

/// Deterministic clock for replay and tests.
#[derive(Debug, Clone, Copy)]
pub struct FixedClock {
    instant: DateTime<Utc>,
}

impl FixedClock {
    pub fn new(instant: DateTime<Utc>) -> Self {
        Self { instant }
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.instant
    }
}

fn valid_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct JobId(String);

impl TryFrom<String> for JobId {
    type Error = DomainError;

    fn try_from(raw: String) -> DomainResult<Self> {
        Self::new(&raw)
    }
}

impl JobId {
    pub fn new(raw: &str) -> DomainResult<Self> {
        let s = raw.trim();
        if s.is_empty() || s.len() > 128 || !s.chars().all(valid_id_char) {
            return Err(DomainError::InvalidIdentifier {
                kind: "job_id",
                value: raw.to_string(),
            });
        }
        Ok(Self(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Derives a deterministic job id from an idempotency key. Same key always maps to the
/// same `job_id`; a conflicting payload is rejected instead of creating a second job.
pub fn job_id_for_idempotency_key(idempotency_key: &str) -> DomainResult<JobId> {
    if idempotency_key.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "idempotency_key must not be empty".to_string(),
        ));
    }
    let mut hasher = Sha256::new();
    hasher.update(b"aiges-job-v1\0");
    hasher.update(idempotency_key.as_bytes());
    let digest = hex::encode(hasher.finalize());
    JobId::new(&format!("job-{}", &digest[..32]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobType {
    IngestBei,
    VerifyReproducibility,
    RunResearchBaseline,
    RunEwmacStrategy,
    RunSaksiShadow,
    BackfillProviderBars,
}

impl JobType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::IngestBei => "ingest_bei",
            Self::VerifyReproducibility => "verify_reproducibility",
            Self::RunResearchBaseline => "run_research_baseline",
            Self::RunEwmacStrategy => "run_ewmac_strategy",
            Self::RunSaksiShadow => "run_saksi_shadow",
            Self::BackfillProviderBars => "backfill_provider_bars",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw {
            "ingest_bei" => Ok(Self::IngestBei),
            "verify_reproducibility" => Ok(Self::VerifyReproducibility),
            "run_research_baseline" => Ok(Self::RunResearchBaseline),
            "run_ewmac_strategy" => Ok(Self::RunEwmacStrategy),
            "run_saksi_shadow" => Ok(Self::RunSaksiShadow),
            "backfill_provider_bars" => Ok(Self::BackfillProviderBars),
            _ => Err(DomainError::ValidationError(format!(
                "unknown job_type '{raw}'"
            ))),
        }
    }

    /// Returns the team permission required to admit this job type (`FR-BOT-04`, B-07),
    /// or `None` for non-research jobs that do not pass the research team admission gate.
    /// Exhaustive match (no wildcard) so any new `JobType` must explicitly declare its gate.
    pub fn required_permission(&self) -> Option<TeamPermission> {
        match self {
            Self::RunResearchBaseline | Self::RunEwmacStrategy => Some(TeamPermission::RunResearch),
            Self::RunSaksiShadow => Some(TeamPermission::EvaluateSaksi),
            Self::IngestBei | Self::VerifyReproducibility | Self::BackfillProviderBars => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "QUEUED",
            Self::Running => "RUNNING",
            Self::Succeeded => "SUCCEEDED",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
            Self::TimedOut => "TIMED_OUT",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw {
            "QUEUED" => Ok(Self::Queued),
            "RUNNING" => Ok(Self::Running),
            "SUCCEEDED" => Ok(Self::Succeeded),
            "FAILED" => Ok(Self::Failed),
            "CANCELLED" => Ok(Self::Cancelled),
            "TIMED_OUT" => Ok(Self::TimedOut),
            _ => Err(DomainError::ValidationError(format!(
                "unknown job status '{raw}'"
            ))),
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Cancelled | Self::TimedOut
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorClass {
    Transient,
    Permanent,
    Panic,
}

impl ErrorClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Transient => "TRANSIENT",
            Self::Permanent => "PERMANENT",
            Self::Panic => "PANIC",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw {
            "TRANSIENT" => Ok(Self::Transient),
            "PERMANENT" => Ok(Self::Permanent),
            "PANIC" => Ok(Self::Panic),
            _ => Err(DomainError::ValidationError(format!(
                "unknown error_class '{raw}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AttemptOutcome {
    Succeeded,
    FailedTransient,
    FailedPermanent,
    Cancelled,
    TimedOut,
}

impl AttemptOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Succeeded => "SUCCEEDED",
            Self::FailedTransient => "FAILED_TRANSIENT",
            Self::FailedPermanent => "FAILED_PERMANENT",
            Self::Cancelled => "CANCELLED",
            Self::TimedOut => "TIMED_OUT",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw {
            "SUCCEEDED" => Ok(Self::Succeeded),
            "FAILED_TRANSIENT" => Ok(Self::FailedTransient),
            "FAILED_PERMANENT" => Ok(Self::FailedPermanent),
            "CANCELLED" => Ok(Self::Cancelled),
            "TIMED_OUT" => Ok(Self::TimedOut),
            _ => Err(DomainError::ValidationError(format!(
                "unknown attempt outcome '{raw}'"
            ))),
        }
    }
}

/// Scope of a job or report (ARCHITECTURE Bab 5.2): market/instruments/team/role,
/// priority and its reason, and requester.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobScope {
    pub market: String,
    pub instruments: Vec<String>,
    pub team: String,
    pub role: String,
    pub priority: u32,
    pub priority_reason: String,
    pub requester: String,
}

impl JobScope {
    pub fn validate(&self) -> DomainResult<()> {
        for (field, value) in [
            ("market", self.market.as_str()),
            ("team", self.team.as_str()),
            ("role", self.role.as_str()),
            ("priority_reason", self.priority_reason.as_str()),
            ("requester", self.requester.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(DomainError::ValidationError(format!(
                    "job scope field '{field}' must not be empty"
                )));
            }
        }
        Ok(())
    }
}

fn canonicalize_json(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut canonical = serde_json::Map::new();
            for key in keys {
                canonical.insert(key.clone(), canonicalize_json(&map[key]));
            }
            serde_json::Value::Object(canonical)
        }
        serde_json::Value::Array(values) => {
            serde_json::Value::Array(values.iter().map(canonicalize_json).collect())
        }
        other => other.clone(),
    }
}

/// Canonical JSON text (object keys sorted recursively) used for payload hashes.
pub fn canonical_json_string(value: &serde_json::Value) -> DomainResult<String> {
    serde_json::to_string(&canonicalize_json(value))
        .map_err(|e| DomainError::ValidationError(format!("json serialization failed: {e}")))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Computes the comparison digest for legacy `job-contract-v1` rows (hash v1 + sorted `input_refs`).
/// Never written back to stored v1 rows; used solely for K-24 legacy comparison and conflict reporting.
pub fn job_v1_comparison_hash(
    payload_hash_v1: &str,
    input_refs: &[String],
) -> DomainResult<String> {
    let mut sorted_input_refs = input_refs.to_vec();
    sorted_input_refs.sort();
    let value = serde_json::json!({
        "payload_hash_v1": payload_hash_v1,
        "input_refs": sorted_input_refs,
    });
    Ok(sha256_hex(canonical_json_string(&value)?.as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobPayload {
    pub job_type: JobType,
    pub parameters: serde_json::Value,
}

impl JobPayload {
    pub fn canonical_json(&self) -> DomainResult<String> {
        let value = serde_json::to_value(self)
            .map_err(|e| DomainError::ValidationError(format!("payload encoding failed: {e}")))?;
        canonical_json_string(&value)
    }

    pub fn payload_hash_sha256(&self) -> DomainResult<String> {
        Ok(sha256_hex(self.canonical_json()?.as_bytes()))
    }
}

/// Input to `submit_job`: everything needed to create a job contract. `job_id`,
/// `contract_version`, status, attempts, and timestamps are assigned by the host.
#[derive(Debug, Clone, PartialEq)]
pub struct NewJob {
    pub job_type: JobType,
    pub scope: JobScope,
    pub input_refs: Vec<String>,
    pub idempotency_key: String,
    pub payload: serde_json::Value,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub deadline: Option<DateTime<Utc>>,
    pub timeout_seconds: u32,
    pub max_attempts: u32,
}

impl NewJob {
    pub fn payload(&self) -> JobPayload {
        JobPayload {
            job_type: self.job_type,
            parameters: self.payload.clone(),
        }
    }

    /// Contract v2 idempotency hash (`AUD-P0-STORAGE-19`, K-24): covers `job_type`, `parameters`,
    /// `scope.market`, sorted `scope.instruments`, `scope.team`, and sorted `input_refs`.
    /// Excludes `requester`, `role`, `priority`, and `priority_reason`.
    pub fn payload_hash_v2(&self) -> DomainResult<String> {
        let mut sorted_instruments = self.scope.instruments.clone();
        sorted_instruments.sort();
        let mut sorted_input_refs = self.input_refs.clone();
        sorted_input_refs.sort();
        let value = serde_json::json!({
            "job_type": self.job_type,
            "parameters": self.payload,
            "market": self.scope.market,
            "instruments": sorted_instruments,
            "team": self.scope.team,
            "input_refs": sorted_input_refs,
        });
        Ok(sha256_hex(canonical_json_string(&value)?.as_bytes()))
    }

    pub fn validate(&self) -> DomainResult<()> {
        self.scope.validate()?;
        if self.idempotency_key.trim().is_empty() || self.idempotency_key.len() > 256 {
            return Err(DomainError::ValidationError(
                "idempotency_key must be 1..=256 characters".to_string(),
            ));
        }
        if self.timeout_seconds == 0 || self.timeout_seconds > MAX_JOB_TIMEOUT_SECONDS {
            return Err(DomainError::ValidationError(format!(
                "timeout_seconds must be within 1..={MAX_JOB_TIMEOUT_SECONDS}"
            )));
        }
        if self.max_attempts == 0 || self.max_attempts > MAX_JOB_ATTEMPTS {
            return Err(DomainError::ValidationError(format!(
                "max_attempts must be within 1..={MAX_JOB_ATTEMPTS} (bounded retry)"
            )));
        }
        Ok(())
    }
}

/// Full job contract persisted by the engine host (ARCHITECTURE Bab 5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobContract {
    pub job_id: JobId,
    pub job_type: JobType,
    pub contract_version: String,
    pub scope: JobScope,
    /// Admitted research team id (`None` for non-research jobs and pre-0010 legacy rows).
    #[serde(default)]
    pub team_id: Option<String>,
    pub input_refs: Vec<String>,
    pub idempotency_key: String,
    pub payload_hash_sha256: String,
    pub payload_json: String,
    pub created_at: DateTime<Utc>,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub deadline: Option<DateTime<Utc>>,
    pub timeout_seconds: u32,
    pub max_attempts: u32,
    pub attempt_count: u32,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
    pub status: JobStatus,
    pub result_ref: Option<String>,
    pub error_class: Option<ErrorClass>,
    pub error_message: Option<String>,
}

impl JobContract {
    pub fn is_terminal(&self) -> bool {
        self.status.is_terminal()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobAttempt {
    pub job_id: JobId,
    pub attempt_number: u32,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub outcome: Option<AttemptOutcome>,
    pub error_class: Option<ErrorClass>,
    pub error_message: Option<String>,
    pub result_ref: Option<String>,
}

/// Report contract recorded by the engine host without modifying its content
/// (ARCHITECTURE Bab 5.2, FR-BOT-05). A report without reason, source reference, or
/// matching payload hash is rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportContract {
    pub report_id: String,
    pub job_id: JobId,
    pub producer: String,
    pub schema_version: String,
    pub scope: JobScope,
    pub generated_at: DateTime<Utc>,
    pub decision_time: DateTime<Utc>,
    pub findings: Vec<String>,
    pub supporting_evidence: Vec<String>,
    pub opposing_evidence: Vec<String>,
    pub limitations: Vec<String>,
    pub source_refs: Vec<String>,
    pub reason: String,
    pub payload_hash_sha256: String,
    pub supersedes: Option<String>,
}

impl ReportContract {
    /// Hash of the report content excluding `payload_hash_sha256` itself.
    pub fn compute_payload_hash(&self) -> DomainResult<String> {
        let mut copy = self.clone();
        copy.payload_hash_sha256 = String::new();
        let value = serde_json::to_value(&copy)
            .map_err(|e| DomainError::ValidationError(format!("report encoding failed: {e}")))?;
        Ok(sha256_hex(canonical_json_string(&value)?.as_bytes()))
    }

    /// Sets `payload_hash_sha256` from the canonical report content.
    pub fn with_computed_payload_hash(mut self) -> DomainResult<Self> {
        self.payload_hash_sha256 = self.compute_payload_hash()?;
        Ok(self)
    }

    pub fn validate(&self) -> DomainResult<()> {
        if self.report_id.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "report_id must not be empty".to_string(),
            ));
        }
        if self.producer.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "report producer must not be empty".to_string(),
            ));
        }
        if self.schema_version != REPORT_SCHEMA_VERSION {
            return Err(DomainError::ValidationError(format!(
                "report schema_version '{}' is not supported (expected '{}')",
                self.schema_version, REPORT_SCHEMA_VERSION
            )));
        }
        self.scope.validate()?;
        if self.reason.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "report reason must not be empty (FR-BOT-05)".to_string(),
            ));
        }
        if self.source_refs.is_empty() || self.source_refs.iter().any(|r| r.trim().is_empty()) {
            return Err(DomainError::ValidationError(
                "report source_refs must contain at least one non-empty source reference (FR-BOT-05)"
                    .to_string(),
            ));
        }
        if self.payload_hash_sha256.len() != 64
            || !self
                .payload_hash_sha256
                .chars()
                .all(|c| c.is_ascii_hexdigit())
        {
            return Err(DomainError::ValidationError(
                "report payload_hash_sha256 must be a 64-char hex SHA-256 (FR-BOT-05)".to_string(),
            ));
        }
        let computed = self.compute_payload_hash()?;
        if computed != self.payload_hash_sha256 {
            return Err(DomainError::ValidationError(format!(
                "report payload hash mismatch: declared {} != computed {}",
                self.payload_hash_sha256, computed
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).unwrap()
    }

    fn sample_scope() -> JobScope {
        JobScope {
            market: "idx_equity".to_string(),
            instruments: vec![],
            team: "research".to_string(),
            role: "research-baseline".to_string(),
            priority: 0,
            priority_reason: "test".to_string(),
            requester: "test".to_string(),
        }
    }

    #[test]
    fn job_id_is_deterministic_for_idempotency_key_and_short_keys_are_rejected() {
        let a = job_id_for_idempotency_key("key-1").unwrap();
        let b = job_id_for_idempotency_key("key-1").unwrap();
        let c = job_id_for_idempotency_key("key-2").unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(job_id_for_idempotency_key("   ").is_err());
    }

    #[test]
    fn payload_hash_is_independent_of_json_key_order() {
        let p1 = JobPayload {
            job_type: JobType::RunResearchBaseline,
            parameters: json!({"b": 2, "a": {"y": 1, "x": 2}}),
        };
        let p2 = JobPayload {
            job_type: JobType::RunResearchBaseline,
            parameters: json!({"a": {"x": 2, "y": 1}, "b": 2}),
        };
        assert_eq!(
            p1.payload_hash_sha256().unwrap(),
            p2.payload_hash_sha256().unwrap()
        );
    }

    #[test]
    fn new_job_validation_bounds_attempts_and_timeout() {
        let base = NewJob {
            job_type: JobType::IngestBei,
            scope: sample_scope(),
            input_refs: vec!["input:dir".to_string()],
            idempotency_key: "k".to_string(),
            payload: json!({"dir": "x"}),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 1,
        };
        base.validate().unwrap();

        let mut zero_attempts = base.clone();
        zero_attempts.max_attempts = 0;
        assert!(zero_attempts.validate().is_err());

        let mut too_many = base.clone();
        too_many.max_attempts = MAX_JOB_ATTEMPTS + 1;
        assert!(too_many.validate().is_err());

        let mut zero_timeout = base.clone();
        zero_timeout.timeout_seconds = 0;
        assert!(zero_timeout.validate().is_err());

        let mut empty_reason = base;
        empty_reason.scope.priority_reason = "  ".to_string();
        assert!(empty_reason.validate().is_err());
    }

    #[test]
    fn report_contract_requires_reason_source_and_matching_hash() {
        let report = ReportContract {
            report_id: "report-1".to_string(),
            job_id: JobId::new("job-1").unwrap(),
            producer: "aiges-worker:research:test".to_string(),
            schema_version: REPORT_SCHEMA_VERSION.to_string(),
            scope: sample_scope(),
            generated_at: ts(100),
            decision_time: ts(100),
            findings: vec!["finding".to_string()],
            supporting_evidence: vec!["digest:abc".to_string()],
            opposing_evidence: vec![],
            limitations: vec!["exploratory".to_string()],
            source_refs: vec!["file:config.toml".to_string()],
            reason: "cli one-shot".to_string(),
            payload_hash_sha256: String::new(),
            supersedes: None,
        };
        let hashed = report.clone().with_computed_payload_hash().unwrap();
        hashed.validate().unwrap();

        let mut no_reason = hashed.clone();
        no_reason.reason = " ".to_string();
        no_reason.payload_hash_sha256 = no_reason.compute_payload_hash().unwrap();
        assert!(no_reason.validate().is_err());

        let mut no_source = hashed.clone();
        no_source.source_refs.clear();
        no_source.payload_hash_sha256 = no_source.compute_payload_hash().unwrap();
        assert!(no_source.validate().is_err());

        let mut tampered = hashed.clone();
        tampered.findings.push("tampered".to_string());
        assert!(
            tampered.validate().is_err(),
            "content change without new hash must be rejected"
        );

        let mut bad_hash = hashed;
        bad_hash.payload_hash_sha256 = "not-a-hash".to_string();
        assert!(bad_hash.validate().is_err());
    }

    #[test]
    fn status_and_attempt_enums_round_trip_text_and_serde() {
        for status in [
            JobStatus::Queued,
            JobStatus::Running,
            JobStatus::Succeeded,
            JobStatus::Failed,
            JobStatus::Cancelled,
            JobStatus::TimedOut,
        ] {
            assert_eq!(JobStatus::parse(status.as_str()).unwrap(), status);
            let json = serde_json::to_string(&status).unwrap();
            assert_eq!(json, format!("\"{}\"", status.as_str()));
        }
        for outcome in [
            AttemptOutcome::Succeeded,
            AttemptOutcome::FailedTransient,
            AttemptOutcome::FailedPermanent,
            AttemptOutcome::Cancelled,
            AttemptOutcome::TimedOut,
        ] {
            assert_eq!(AttemptOutcome::parse(outcome.as_str()).unwrap(), outcome);
        }
        assert!(!JobStatus::Queued.is_terminal());
        assert!(!JobStatus::Running.is_terminal());
        for terminal in [
            JobStatus::Succeeded,
            JobStatus::Failed,
            JobStatus::Cancelled,
            JobStatus::TimedOut,
        ] {
            assert!(terminal.is_terminal());
        }
    }

    /// AUD-P0-RESEARCH-19: `JobId` read from JSON is validated like `JobId::new`.
    #[test]
    fn job_id_deserialization_is_validated() {
        assert!(serde_json::from_str::<JobId>("\"\"").is_err());
        assert!(serde_json::from_str::<JobId>("\"has space\"").is_err());
        let id = JobId::new("job-1").unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"job-1\"");
        assert_eq!(serde_json::from_str::<JobId>("\"job-1\"").unwrap(), id);
    }

    #[test]
    fn job_type_required_permission_maps_research_and_non_research_exhaustively() {
        assert_eq!(
            JobType::RunResearchBaseline.required_permission(),
            Some(TeamPermission::RunResearch)
        );
        assert_eq!(
            JobType::RunSaksiShadow.required_permission(),
            Some(TeamPermission::EvaluateSaksi)
        );
        assert_eq!(JobType::IngestBei.required_permission(), None);
        assert_eq!(JobType::VerifyReproducibility.required_permission(), None);
        assert_eq!(JobType::BackfillProviderBars.required_permission(), None);
    }

    #[test]
    fn payload_hash_v2_covers_scope_and_inputs_order_independently_and_ignores_metadata() {
        let base = NewJob {
            job_type: JobType::BackfillProviderBars,
            scope: JobScope {
                market: "forex".to_string(),
                instruments: vec!["GBPUSD".to_string(), "EURUSD".to_string()],
                team: "team-a".to_string(),
                role: "role-1".to_string(),
                priority: 1,
                priority_reason: "reason-1".to_string(),
                requester: "alice".to_string(),
            },
            input_refs: vec!["ref:b".to_string(), "ref:a".to_string()],
            idempotency_key: "k1".to_string(),
            payload: json!({"b": 2, "a": {"y": 1, "x": 2}}),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 1,
        };

        let mut reordered_and_diff_meta = base.clone();
        reordered_and_diff_meta.scope.instruments =
            vec!["EURUSD".to_string(), "GBPUSD".to_string()];
        reordered_and_diff_meta.input_refs = vec!["ref:a".to_string(), "ref:b".to_string()];
        reordered_and_diff_meta.payload = json!({"a": {"x": 2, "y": 1}, "b": 2});
        reordered_and_diff_meta.scope.requester = "bob".to_string();
        reordered_and_diff_meta.scope.role = "role-2".to_string();
        reordered_and_diff_meta.scope.priority = 99;
        reordered_and_diff_meta.scope.priority_reason = "reason-2".to_string();
        assert_eq!(
            base.payload_hash_v2().unwrap(),
            reordered_and_diff_meta.payload_hash_v2().unwrap()
        );

        let mut diff_market = base.clone();
        diff_market.scope.market = "crypto".to_string();
        assert_ne!(
            base.payload_hash_v2().unwrap(),
            diff_market.payload_hash_v2().unwrap()
        );

        let mut diff_inst = base.clone();
        diff_inst.scope.instruments = vec!["EURUSD".to_string()];
        assert_ne!(
            base.payload_hash_v2().unwrap(),
            diff_inst.payload_hash_v2().unwrap()
        );

        let mut diff_team = base.clone();
        diff_team.scope.team = "team-b".to_string();
        assert_ne!(
            base.payload_hash_v2().unwrap(),
            diff_team.payload_hash_v2().unwrap()
        );

        let mut diff_refs = base.clone();
        diff_refs.input_refs = vec!["ref:a".to_string(), "ref:c".to_string()];
        assert_ne!(
            base.payload_hash_v2().unwrap(),
            diff_refs.payload_hash_v2().unwrap()
        );

        let mut diff_job_type = base.clone();
        diff_job_type.job_type = JobType::VerifyReproducibility;
        assert_ne!(
            base.payload_hash_v2().unwrap(),
            diff_job_type.payload_hash_v2().unwrap()
        );

        let h1 = base.payload().payload_hash_sha256().unwrap();
        assert_eq!(
            job_v1_comparison_hash(&h1, &["ref:b".into(), "ref:a".into()]).unwrap(),
            job_v1_comparison_hash(&h1, &["ref:a".into(), "ref:b".into()]).unwrap()
        );
        assert_ne!(
            job_v1_comparison_hash(&h1, &["ref:a".into()]).unwrap(),
            job_v1_comparison_hash(&h1, &["ref:b".into()]).unwrap()
        );
    }
}
