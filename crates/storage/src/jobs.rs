//! Job runner state machine and append-only report storage (T0-16, ARCHITECTURE Bab 5.2,
//! ADR-024, FR-BOT-05).
//!
//! State transitions are explicit and transactional:
//! - `submit_job`: key + same payload returns the existing job; key + different payload is
//!   rejected with `DomainError::IdempotencyConflict`;
//! - `claim_next_job` / `claim_job`: QUEUED -> RUNNING, creating a new attempt row on the
//!   same `job_id`;
//! - `heartbeat_job`: refreshes `last_heartbeat_at` only while RUNNING;
//! - `request_cancel`: cooperative (QUEUED -> CANCELLED immediately; RUNNING sets a flag
//!   that the runner observes at checkpoints and `finish_attempt` honors);
//! - `finish_attempt`: SUCCEEDED / FAILED / CANCELLED / TIMED_OUT; transient failures are
//!   retried only up to `max_attempts` as a new attempt on the same job; late results for
//!   terminal jobs are ignored (`FinishOutcome::IgnoredLate`);
//! - `reap_stale_jobs`: RUNNING without heartbeat past `timeout_seconds` (or past
//!   `deadline`) -> TIMED_OUT; QUEUED past `deadline` -> TIMED_OUT;
//! - reports are insert-only and stored unmodified; DB triggers refuse UPDATE/DELETE.

use aiges_domain::job::{job_v1_comparison_hash, JOB_CONTRACT_VERSION_V1};
use aiges_domain::{
    job_id_for_idempotency_key, utc_from_text, utc_to_text, AttemptOutcome, DomainError,
    DomainResult, ErrorClass, JobAttempt, JobContract, JobId, JobStatus, JobType, NewJob,
    ReportContract, JOB_CONTRACT_VERSION, REASON_NON_SYNTHETIC_INPUT,
};
use chrono::{DateTime, Duration, Utc};
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use crate::SqliteMarketStore;

#[derive(Debug, Clone, PartialEq)]
pub struct SubmitJobResult {
    pub job: JobContract,
    /// `true` when this call created the job, `false` when an identical job already existed.
    pub created: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelOutcome {
    /// The job was still QUEUED and is now terminal CANCELLED.
    CancelledQueued,
    /// The job is RUNNING and a cooperative cancellation request is pending.
    CancelRequestedRunning,
    /// The job was already terminal; nothing changed.
    AlreadyTerminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishOutcome {
    /// The transition was recorded (including requeue for a bounded transient retry).
    Recorded,
    /// The job was already terminal; the late result was ignored without any state change.
    IgnoredLate,
}

fn storage_err(message: impl Into<String>) -> DomainError {
    DomainError::StorageError(message.into())
}

fn opt_ts(v: &Option<DateTime<Utc>>) -> Option<String> {
    v.as_ref().map(utc_to_text)
}

fn parse_ts(v: &str) -> DomainResult<DateTime<Utc>> {
    utc_from_text(v)
}

fn parse_opt_ts(v: Option<String>) -> DomainResult<Option<DateTime<Utc>>> {
    v.as_deref().map(parse_ts).transpose()
}

fn parse_opt_error_class(v: Option<String>) -> DomainResult<Option<ErrorClass>> {
    v.as_deref().map(ErrorClass::parse).transpose()
}

fn parse_opt_outcome(v: Option<String>) -> DomainResult<Option<AttemptOutcome>> {
    v.as_deref().map(AttemptOutcome::parse).transpose()
}

const JOB_COLUMNS: &str = "job_id, job_type, contract_version, scope_json, input_refs_json, \
     idempotency_key, payload_hash_sha256, payload_json, created_at, scheduled_at, started_at, \
     finished_at, deadline, timeout_seconds, max_attempts, attempt_count, last_heartbeat_at, \
     status, result_ref, error_class, error_message, team_id";

fn job_from_row_at(row: &rusqlite::Row<'_>, offset: usize) -> rusqlite::Result<JobContractRow> {
    Ok(JobContractRow {
        job_id: row.get(offset)?,
        job_type: row.get(offset + 1)?,
        contract_version: row.get(offset + 2)?,
        scope_json: row.get(offset + 3)?,
        input_refs_json: row.get(offset + 4)?,
        idempotency_key: row.get(offset + 5)?,
        payload_hash_sha256: row.get(offset + 6)?,
        payload_json: row.get(offset + 7)?,
        created_at: row.get(offset + 8)?,
        scheduled_at: row.get(offset + 9)?,
        started_at: row.get(offset + 10)?,
        finished_at: row.get(offset + 11)?,
        deadline: row.get(offset + 12)?,
        timeout_seconds: row.get(offset + 13)?,
        max_attempts: row.get(offset + 14)?,
        attempt_count: row.get(offset + 15)?,
        last_heartbeat_at: row.get(offset + 16)?,
        status: row.get(offset + 17)?,
        result_ref: row.get(offset + 18)?,
        error_class: row.get(offset + 19)?,
        error_message: row.get(offset + 20)?,
        team_id: row.get(offset + 21)?,
    })
}

fn job_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<JobContractRow> {
    job_from_row_at(row, 0)
}

fn is_row_decode_error(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::InvalidColumnType(..)
            | rusqlite::Error::FromSqlConversionFailure(..)
            | rusqlite::Error::IntegralValueOutOfRange(..)
            | rusqlite::Error::Utf8Error(..)
            | rusqlite::Error::NulError(..)
    )
}

struct JobContractRow {
    job_id: String,
    job_type: String,
    contract_version: String,
    scope_json: String,
    input_refs_json: String,
    idempotency_key: String,
    payload_hash_sha256: String,
    payload_json: String,
    created_at: String,
    scheduled_at: Option<String>,
    started_at: Option<String>,
    finished_at: Option<String>,
    deadline: Option<String>,
    timeout_seconds: u32,
    max_attempts: u32,
    attempt_count: u32,
    last_heartbeat_at: Option<String>,
    status: String,
    result_ref: Option<String>,
    error_class: Option<String>,
    error_message: Option<String>,
    team_id: Option<String>,
}

impl JobContractRow {
    fn into_contract(self) -> DomainResult<JobContract> {
        let scope = serde_json::from_str(&self.scope_json)
            .map_err(|e| storage_err(format!("invalid stored job scope JSON: {e}")))?;
        let input_refs = serde_json::from_str(&self.input_refs_json)
            .map_err(|e| storage_err(format!("invalid stored job input_refs JSON: {e}")))?;
        Ok(JobContract {
            job_id: JobId::new(&self.job_id)?,
            job_type: JobType::parse(&self.job_type)?,
            contract_version: self.contract_version,
            scope,
            team_id: self.team_id,
            input_refs,
            idempotency_key: self.idempotency_key,
            payload_hash_sha256: self.payload_hash_sha256,
            payload_json: self.payload_json,
            created_at: parse_ts(&self.created_at)?,
            scheduled_at: parse_opt_ts(self.scheduled_at)?,
            started_at: parse_opt_ts(self.started_at)?,
            finished_at: parse_opt_ts(self.finished_at)?,
            deadline: parse_opt_ts(self.deadline)?,
            timeout_seconds: self.timeout_seconds,
            max_attempts: self.max_attempts,
            attempt_count: self.attempt_count,
            last_heartbeat_at: parse_opt_ts(self.last_heartbeat_at)?,
            status: JobStatus::parse(&self.status)?,
            result_ref: self.result_ref,
            error_class: parse_opt_error_class(self.error_class)?,
            error_message: self.error_message,
        })
    }
}

pub(crate) fn load_job_from(
    conn: &Connection,
    job_id: &JobId,
) -> DomainResult<Option<JobContract>> {
    let row = conn
        .query_row(
            &format!("SELECT {JOB_COLUMNS} FROM jobs WHERE job_id = ?1"),
            params![job_id.as_str()],
            job_from_row,
        )
        .optional()
        .map_err(|e| storage_err(e.to_string()))?;
    row.map(JobContractRow::into_contract).transpose()
}

/// Inspects every `QUEUED` and `RUNNING` row one by one inside an open transaction.
/// Rows with wrong column types, unparseable `JobContract` fields, or `QUEUED` rows whose
/// `attempt_count >= max_attempts` are marked `FAILED` (`PERMANENT`,
/// `error_message = "unreadable_job_row: <reason>"`, `finished_at = now`, `cancel_requested = 0`)
/// addressed by `rowid` while leaving all other columns untouched, and any open attempt rows
/// are closed as `FAILED_PERMANENT`.
///
/// Genuine SQLite errors (lock, disk, I/O) are propagated rather than treated as bad rows.
/// Returns `(job_id_or_rowid, old_status, reason)` for each newly quarantined row.
fn quarantine_unreadable_active_jobs_in_tx(
    tx: &Connection,
    now: DateTime<Utc>,
) -> DomainResult<Vec<(String, String, String)>> {
    let sql = format!(
        "SELECT rowid, {JOB_COLUMNS}, cancel_requested, priority
         FROM jobs
         WHERE status IN ('QUEUED', 'RUNNING')
         ORDER BY rowid ASC"
    );
    let mut stmt = tx.prepare(&sql).map_err(|e| storage_err(e.to_string()))?;
    let mut rows = stmt.query([]).map_err(|e| storage_err(e.to_string()))?;

    let mut bad_rows: Vec<(i64, String, String, String)> = Vec::new();
    while let Some(row) = rows.next().map_err(|e| storage_err(e.to_string()))? {
        let rowid: i64 = row.get(0).map_err(|e| storage_err(e.to_string()))?;
        // `ValueRef` keeps the raw bytes: converting to an owned `Value` panics on invalid UTF-8.
        let job_id_display = match row.get_ref(1).map_err(|e| storage_err(e.to_string()))? {
            ValueRef::Text([]) => format!("rowid:{rowid}(empty)"),
            ValueRef::Text(bytes) => match std::str::from_utf8(bytes) {
                Ok(id) => id.to_string(),
                Err(_) => format!("rowid:{rowid}(invalid UTF-8)"),
            },
            ValueRef::Null => format!("rowid:{rowid}(NULL)"),
            ValueRef::Integer(n) => format!("rowid:{rowid}(int:{n})"),
            ValueRef::Real(f) => format!("rowid:{rowid}(real:{f})"),
            ValueRef::Blob(b) => format!("rowid:{rowid}(blob:{}B)", b.len()),
        };
        let old_status = row
            .get::<_, String>(18)
            .unwrap_or_else(|_| "UNKNOWN".to_string());

        let mut bad_reason: Option<String> = None;
        let decoded = match job_from_row_at(row, 1) {
            Ok(contract_row) => {
                // Also verify columns used outside `JobContractRow` (cancel_requested, priority).
                let cancel_ok: rusqlite::Result<i64> = row.get(23);
                let prio_ok: rusqlite::Result<i64> = row.get(24);
                match (cancel_ok, prio_ok) {
                    (Ok(_), Ok(_)) => Some(contract_row),
                    (Err(e), _) | (_, Err(e)) if is_row_decode_error(&e) => {
                        bad_reason = Some(format!("column decode error: {e}"));
                        None
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        return Err(storage_err(e.to_string()));
                    }
                }
            }
            Err(e) if is_row_decode_error(&e) => {
                bad_reason = Some(format!("column decode error: {e}"));
                None
            }
            Err(e) => {
                return Err(storage_err(e.to_string()));
            }
        };

        if let Some(contract_row) = decoded {
            match contract_row.into_contract() {
                Ok(contract) => {
                    if contract.status == JobStatus::Queued
                        && contract.attempt_count >= contract.max_attempts
                    {
                        bad_reason = Some(format!(
                            "queued job has exhausted attempts ({}/{})",
                            contract.attempt_count, contract.max_attempts
                        ));
                    }
                }
                Err(e) => {
                    bad_reason = Some(e.to_string());
                }
            }
        }

        if let Some(reason) = bad_reason {
            bad_rows.push((rowid, job_id_display, old_status, reason));
        }
    }
    drop(rows);
    drop(stmt);

    let now_text = utc_to_text(&now);
    let mut marked = Vec::with_capacity(bad_rows.len());
    for (rowid, job_id_display, old_status, reason) in bad_rows {
        let error_message = format!("unreadable_job_row: {reason}");
        tx.execute(
            "UPDATE jobs
             SET status = 'FAILED',
                 error_class = 'PERMANENT',
                 error_message = ?2,
                 finished_at = ?3,
                 cancel_requested = 0
             WHERE rowid = ?1 AND status IN ('QUEUED', 'RUNNING')",
            params![rowid, &error_message, &now_text],
        )
        .map_err(|e| storage_err(e.to_string()))?;
        tx.execute(
            "UPDATE job_attempts
             SET finished_at = ?2,
                 outcome = 'FAILED_PERMANENT',
                 error_class = 'PERMANENT',
                 error_message = ?3
             WHERE job_id = (SELECT job_id FROM jobs WHERE rowid = ?1) AND finished_at IS NULL",
            params![rowid, &now_text, &error_message],
        )
        .map_err(|e| storage_err(e.to_string()))?;
        marked.push((job_id_display, old_status, reason));
    }
    Ok(marked)
}

fn load_jobs_by_status(conn: &Connection, status: JobStatus) -> DomainResult<Vec<JobContract>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {JOB_COLUMNS} FROM jobs WHERE status = ?1 \
             ORDER BY priority DESC, created_at ASC, job_id ASC"
        ))
        .map_err(|e| storage_err(e.to_string()))?;
    let rows = stmt
        .query_map(params![status.as_str()], job_from_row)
        .map_err(|e| storage_err(e.to_string()))?;
    let mut out = Vec::new();
    for row in rows {
        let row = row.map_err(|e| storage_err(e.to_string()))?;
        out.push(row.into_contract()?);
    }
    Ok(out)
}

pub(crate) fn insert_job_row(conn: &Connection, job: &JobContract) -> DomainResult<()> {
    let scope_json = serde_json::to_string(&job.scope)
        .map_err(|e| storage_err(format!("scope encoding failed: {e}")))?;
    let input_refs_json = serde_json::to_string(&job.input_refs)
        .map_err(|e| storage_err(format!("input_refs encoding failed: {e}")))?;
    conn.execute(
        "INSERT INTO jobs
         (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
          idempotency_key, payload_hash_sha256, payload_json, created_at, scheduled_at,
          started_at, finished_at, deadline, timeout_seconds, max_attempts, attempt_count,
          last_heartbeat_at, cancel_requested, status, result_ref, error_class, error_message,
          team_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, 0, ?19, ?20, ?21, ?22, ?23)",
        params![
            job.job_id.as_str(),
            job.job_type.as_str(),
            job.contract_version,
            scope_json,
            i64::from(job.scope.priority),
            input_refs_json,
            job.idempotency_key,
            job.payload_hash_sha256,
            job.payload_json,
            utc_to_text(&job.created_at),
            opt_ts(&job.scheduled_at),
            opt_ts(&job.started_at),
            opt_ts(&job.finished_at),
            opt_ts(&job.deadline),
            i64::from(job.timeout_seconds),
            i64::from(job.max_attempts),
            i64::from(job.attempt_count),
            opt_ts(&job.last_heartbeat_at),
            job.status.as_str(),
            job.result_ref,
            job.error_class.map(|c| c.as_str().to_string()),
            job.error_message,
            job.team_id,
        ],
    )
    .map_err(|e| storage_err(e.to_string()))?;
    Ok(())
}

/// Compares an incoming job against an existing row under the existing row's contract version
/// (`K-24`, `AUD-P0-STORAGE-19`):
/// - `job-contract-v2`: compares stored v2 hash against incoming v2 hash.
/// - `job-contract-v1`: compares legacy hash v1 + sorted `input_refs` (does not compare
///   market, instruments, or team because old CLI rows wrote fixed placeholders).
/// - unknown version: fails closed with `ValidationError` (never treated as identical or as
///   `IdempotencyConflict`).
pub(crate) fn verify_existing_job_idempotency(
    existing: &JobContract,
    new_job: &NewJob,
    incoming_hash_v2: &str,
) -> DomainResult<()> {
    match existing.contract_version.as_str() {
        JOB_CONTRACT_VERSION => {
            if existing.payload_hash_sha256 != incoming_hash_v2 {
                return Err(DomainError::IdempotencyConflict {
                    idempotency_key: new_job.idempotency_key.clone(),
                    existing_payload_hash: existing.payload_hash_sha256.clone(),
                    incoming_payload_hash: incoming_hash_v2.to_string(),
                });
            }
            Ok(())
        }
        JOB_CONTRACT_VERSION_V1 => {
            let existing_cmp =
                job_v1_comparison_hash(&existing.payload_hash_sha256, &existing.input_refs)?;
            let incoming_v1 = new_job.payload().payload_hash_sha256()?;
            let incoming_cmp = job_v1_comparison_hash(&incoming_v1, &new_job.input_refs)?;
            if existing_cmp != incoming_cmp {
                return Err(DomainError::IdempotencyConflict {
                    idempotency_key: new_job.idempotency_key.clone(),
                    existing_payload_hash: existing_cmp,
                    incoming_payload_hash: incoming_cmp,
                });
            }
            Ok(())
        }
        other => Err(DomainError::ValidationError(format!(
            "unsupported job contract_version '{other}' for existing job '{}'",
            existing.job_id
        ))),
    }
}

pub(crate) fn build_queued_contract(
    new_job: &NewJob,
    job_id: JobId,
    payload_hash_v2: String,
    payload_json: String,
    team_id: Option<String>,
    now: DateTime<Utc>,
) -> JobContract {
    JobContract {
        job_id,
        job_type: new_job.job_type,
        contract_version: JOB_CONTRACT_VERSION.to_string(),
        scope: new_job.scope.clone(),
        team_id,
        input_refs: new_job.input_refs.clone(),
        idempotency_key: new_job.idempotency_key.clone(),
        payload_hash_sha256: payload_hash_v2,
        payload_json,
        created_at: now,
        scheduled_at: new_job.scheduled_at,
        started_at: None,
        finished_at: None,
        deadline: new_job.deadline,
        timeout_seconds: new_job.timeout_seconds,
        max_attempts: new_job.max_attempts,
        attempt_count: 0,
        last_heartbeat_at: None,
        status: JobStatus::Queued,
        result_ref: None,
        error_class: None,
        error_message: None,
    }
}

/// Legacy Option A finding prefix (removed in P0B-16, K-56); forbidden in `job_reports`.
pub(crate) const LEGACY_OPTION_A_EWMAC_PREFIX: &str = "EWMAC_REPORT_PAYLOAD_V1:";

pub(crate) fn reject_legacy_option_a_report(report: &ReportContract) -> DomainResult<()> {
    if report
        .findings
        .iter()
        .any(|f| f.starts_with(LEGACY_OPTION_A_EWMAC_PREFIX))
    {
        return Err(DomainError::ValidationError(format!(
            "{REASON_NON_SYNTHETIC_INPUT}: legacy Option A EWMAC payload is removed and forbidden in job_reports (K-56, P0B-06-A10)"
        )));
    }
    Ok(())
}

pub(crate) fn load_job_for_tx(
    conn: &Connection,
    job_id: &JobId,
) -> DomainResult<Option<JobContract>> {
    load_job_from(conn, job_id)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn complete_job_attempt_in_tx(
    tx: &Connection,
    job: &JobContract,
    attempt_number: u32,
    effective_outcome: AttemptOutcome,
    error_class: Option<ErrorClass>,
    error_message: Option<String>,
    result_ref: Option<String>,
    report: Option<&ReportContract>,
    now: DateTime<Utc>,
) -> DomainResult<FinishOutcome> {
    let mut updated = job.clone();
    match effective_outcome {
        AttemptOutcome::Succeeded => {
            updated.status = JobStatus::Succeeded;
            updated.finished_at = Some(now);
            updated.result_ref = result_ref.clone();
            updated.error_class = None;
            updated.error_message = None;
            if let Some(report) = report {
                insert_report_in_tx(tx, report)?;
            }
        }
        AttemptOutcome::FailedTransient => {
            updated.error_class = Some(ErrorClass::Transient);
            updated.error_message = error_message.clone();
            updated.result_ref = None;
            if job.attempt_count < job.max_attempts {
                updated.status = JobStatus::Queued;
                updated.finished_at = None;
                updated.last_heartbeat_at = None;
            } else {
                updated.status = JobStatus::Failed;
                updated.finished_at = Some(now);
            }
        }
        AttemptOutcome::FailedPermanent => {
            updated.status = JobStatus::Failed;
            updated.finished_at = Some(now);
            updated.error_class = error_class.or(Some(ErrorClass::Permanent));
            updated.error_message = error_message.clone();
            if let Some(report) = report {
                insert_report_in_tx(tx, report)?;
                updated.result_ref = result_ref.clone();
            } else {
                updated.result_ref = None;
            }
        }
        AttemptOutcome::Cancelled => {
            updated.status = JobStatus::Cancelled;
            updated.finished_at = Some(now);
            updated.result_ref = None;
            updated.error_class = None;
            updated.error_message =
                error_message.or_else(|| Some("cancelled cooperatively".to_string()));
        }
        AttemptOutcome::TimedOut => {
            updated.status = JobStatus::TimedOut;
            updated.finished_at = Some(now);
            updated.result_ref = None;
            updated.error_class = None;
            updated.error_message = error_message.or_else(|| Some("job timed out".to_string()));
        }
    }

    let attempt_rows = tx
        .execute(
            "UPDATE job_attempts
             SET finished_at = ?3, outcome = ?4, error_class = ?5, error_message = ?6,
                 result_ref = ?7
             WHERE job_id = ?1 AND attempt_number = ?2 AND finished_at IS NULL",
            params![
                job.job_id.as_str(),
                job.attempt_count,
                utc_to_text(&now),
                effective_outcome.as_str(),
                updated.error_class.map(|c| c.as_str().to_string()),
                updated.error_message,
                updated.result_ref,
            ],
        )
        .map_err(|e| storage_err(e.to_string()))?;
    if attempt_rows != 1 {
        return Err(storage_err(format!(
            "no open attempt {} for job '{}'",
            job.attempt_count, job.job_id
        )));
    }

    tx.execute(
        "UPDATE jobs
         SET status = ?2, started_at = ?3, finished_at = ?4, last_heartbeat_at = ?5,
             result_ref = ?6, error_class = ?7, error_message = ?8, cancel_requested = 0
         WHERE job_id = ?1 AND status = 'RUNNING' AND attempt_count = ?9",
        params![
            job.job_id.as_str(),
            updated.status.as_str(),
            opt_ts(&updated.started_at),
            opt_ts(&updated.finished_at),
            opt_ts(&updated.last_heartbeat_at),
            updated.result_ref,
            updated.error_class.map(|c| c.as_str().to_string()),
            updated.error_message,
            i64::from(attempt_number),
        ],
    )
    .map_err(|e| storage_err(e.to_string()))?;
    Ok(FinishOutcome::Recorded)
}

pub(crate) fn insert_report_in_tx(conn: &Connection, report: &ReportContract) -> DomainResult<()> {
    report.validate()?;
    reject_legacy_option_a_report(report)?;
    let scope_json = serde_json::to_string(&report.scope)
        .map_err(|e| storage_err(format!("report scope encoding failed: {e}")))?;
    let findings_json = serde_json::to_string(&report.findings)
        .map_err(|e| storage_err(format!("report findings encoding failed: {e}")))?;
    let supporting_json = serde_json::to_string(&report.supporting_evidence)
        .map_err(|e| storage_err(format!("report supporting evidence encoding failed: {e}")))?;
    let opposing_json = serde_json::to_string(&report.opposing_evidence)
        .map_err(|e| storage_err(format!("report opposing evidence encoding failed: {e}")))?;
    let limitations_json = serde_json::to_string(&report.limitations)
        .map_err(|e| storage_err(format!("report limitations encoding failed: {e}")))?;
    let source_refs_json = serde_json::to_string(&report.source_refs)
        .map_err(|e| storage_err(format!("report source refs encoding failed: {e}")))?;
    let report_json = serde_json::to_string(report)
        .map_err(|e| storage_err(format!("report encoding failed: {e}")))?;
    conn.execute(
        "INSERT INTO job_reports
         (report_id, job_id, producer, schema_version, scope_json, generated_at, decision_time,
          findings_json, supporting_evidence_json, opposing_evidence_json, limitations_json,
          source_refs_json, reason, payload_hash_sha256, supersedes, report_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            report.report_id,
            report.job_id.as_str(),
            report.producer,
            report.schema_version,
            scope_json,
            utc_to_text(&report.generated_at),
            utc_to_text(&report.decision_time),
            findings_json,
            supporting_json,
            opposing_json,
            limitations_json,
            source_refs_json,
            report.reason,
            report.payload_hash_sha256,
            report.supersedes,
            report_json,
        ],
    )
    .map_err(|e| {
        storage_err(format!(
            "failed to record report '{}': {e}",
            report.report_id
        ))
    })?;
    Ok(())
}

fn transition_to_running(
    conn: &Connection,
    job: &JobContract,
    now: DateTime<Utc>,
) -> DomainResult<JobContract> {
    let attempt_number = job.attempt_count + 1;
    if attempt_number > job.max_attempts {
        return Err(storage_err(format!(
            "job '{}' would exceed max_attempts {} (attempt {})",
            job.job_id, job.max_attempts, attempt_number
        )));
    }
    conn.execute(
        "UPDATE jobs
         SET status = 'RUNNING', started_at = COALESCE(started_at, ?2), last_heartbeat_at = ?2,
             attempt_count = ?3, cancel_requested = 0
         WHERE job_id = ?1",
        params![job.job_id.as_str(), utc_to_text(&now), attempt_number],
    )
    .map_err(|e| storage_err(e.to_string()))?;
    conn.execute(
        "INSERT INTO job_attempts (job_id, attempt_number, started_at) VALUES (?1, ?2, ?3)",
        params![job.job_id.as_str(), attempt_number, utc_to_text(&now)],
    )
    .map_err(|e| storage_err(e.to_string()))?;
    let mut started = job.clone();
    started.status = JobStatus::Running;
    if started.started_at.is_none() {
        started.started_at = Some(now);
    }
    started.last_heartbeat_at = Some(now);
    started.attempt_count = attempt_number;
    Ok(started)
}

fn timeout_running_job_in_tx(
    conn: &Connection,
    job: &JobContract,
    now: DateTime<Utc>,
    reason: &str,
) -> DomainResult<()> {
    conn.execute(
        "UPDATE jobs
         SET status = 'TIMED_OUT', finished_at = ?2, error_class = NULL, error_message = ?3,
             cancel_requested = 0
         WHERE job_id = ?1 AND status = 'RUNNING'",
        params![job.job_id.as_str(), utc_to_text(&now), reason],
    )
    .map_err(|e| storage_err(e.to_string()))?;
    conn.execute(
        "UPDATE job_attempts
         SET finished_at = ?3, outcome = 'TIMED_OUT', error_message = ?4
         WHERE job_id = ?1 AND attempt_number = ?2 AND finished_at IS NULL",
        params![
            job.job_id.as_str(),
            job.attempt_count,
            utc_to_text(&now),
            reason
        ],
    )
    .map_err(|e| storage_err(e.to_string()))?;
    Ok(())
}

impl SqliteMarketStore {
    /// Submits a non-research job contract. Research job types that require team admission
    /// (`JobType::required_permission().is_some()`) are rejected here so no shortcut can bypass
    /// the admission gate (`FR-BOT-04`, `B-07`).
    ///
    /// Idempotency (ARCHITECTURE Bab 5.2, K-24):
    /// same key + matching content returns the existing job; same key + different content is
    /// rejected with `DomainError::IdempotencyConflict`.
    pub fn submit_job(
        &mut self,
        new_job: &NewJob,
        now: DateTime<Utc>,
    ) -> DomainResult<SubmitJobResult> {
        if let Some(required_permission) = new_job.job_type.required_permission() {
            return Err(DomainError::ValidationError(format!(
                "job_type '{}' requires research team admission (permission '{}'); use submit_research_job instead of submit_job (FR-BOT-04)",
                new_job.job_type.as_str(),
                required_permission.as_str()
            )));
        }
        new_job.validate()?;
        let payload = new_job.payload();
        let payload_json = payload.canonical_json()?;
        let payload_hash = new_job.payload_hash_v2()?;
        let job_id = job_id_for_idempotency_key(&new_job.idempotency_key)?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        if let Some(existing) = load_job_from(&tx, &job_id)? {
            verify_existing_job_idempotency(&existing, new_job, &payload_hash)?;
            tx.commit().map_err(|e| storage_err(e.to_string()))?;
            return Ok(SubmitJobResult {
                job: existing,
                created: false,
            });
        }

        let contract =
            build_queued_contract(new_job, job_id, payload_hash, payload_json, None, now);
        insert_job_row(&tx, &contract)?;
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(SubmitJobResult {
            job: contract,
            created: true,
        })
    }

    pub fn get_job(&self, job_id: &JobId) -> DomainResult<Option<JobContract>> {
        load_job_from(&self.conn, job_id)
    }

    pub fn list_jobs(&self) -> DomainResult<Vec<JobContract>> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {JOB_COLUMNS} FROM jobs ORDER BY created_at ASC, job_id ASC"
            ))
            .map_err(|e| storage_err(e.to_string()))?;
        let rows = stmt
            .query_map([], job_from_row)
            .map_err(|e| storage_err(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            let row = row.map_err(|e| storage_err(e.to_string()))?;
            out.push(row.into_contract()?);
        }
        Ok(out)
    }

    /// Inspects all `QUEUED` and `RUNNING` rows one by one and marks any unreadable or
    /// unclaimable row as `FAILED` (`PERMANENT`, `unreadable_job_row: <reason>`) while closing
    /// any open attempt rows. Returns `(job_id_or_rowid, old_status, reason)` for each newly
    /// marked row.
    pub fn quarantine_unreadable_active_jobs(
        &mut self,
        now: DateTime<Utc>,
    ) -> DomainResult<Vec<(String, String, String)>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        let marked = quarantine_unreadable_active_jobs_in_tx(&tx, now)?;
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(marked)
    }

    /// Cancels `QUEUED` jobs whose `idempotency_key` starts with exact case-sensitive `prefix`
    /// without parsing unrelated or terminal rows. Any unreadable active rows are quarantined
    /// first inside the same `IMMEDIATE` transaction.
    pub fn cancel_queued_jobs_with_key_prefix(
        &mut self,
        prefix: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<usize> {
        let prefix_len = i64::try_from(prefix.chars().count())
            .map_err(|_| storage_err("idempotency key prefix length overflow"))?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        quarantine_unreadable_active_jobs_in_tx(&tx, now)?;
        let cancelled = tx
            .execute(
                "UPDATE jobs
                 SET status = 'CANCELLED', finished_at = ?3, cancel_requested = 0
                 WHERE status = 'QUEUED'
                   AND typeof(idempotency_key) = 'text'
                   AND substr(idempotency_key, 1, ?1) = ?2",
                params![prefix_len, prefix, utc_to_text(&now)],
            )
            .map_err(|e| storage_err(e.to_string()))?;
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(cancelled)
    }

    /// Simple priority-FIFO claim: highest `scope.priority`, then earliest `created_at`,
    /// then lowest `job_id`. Jobs with a future `scheduled_at` are not eligible yet.
    pub fn claim_next_job(&mut self, now: DateTime<Utc>) -> DomainResult<Option<JobContract>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        quarantine_unreadable_active_jobs_in_tx(&tx, now)?;
        let queued = load_jobs_by_status(&tx, JobStatus::Queued)?;
        let candidate = queued
            .into_iter()
            .find(|j| j.scheduled_at.is_none_or(|s| s <= now));
        let Some(job) = candidate else {
            tx.commit().map_err(|e| storage_err(e.to_string()))?;
            return Ok(None);
        };
        let started = transition_to_running(&tx, &job, now)?;
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(Some(started))
    }

    /// Claims one specific QUEUED job (used by one-shot CLI invocations through the same
    /// runner so they never steal unrelated queued jobs from a daemon queue).
    pub fn claim_job(
        &mut self,
        job_id: &JobId,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<JobContract>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        let Some(job) = load_job_from(&tx, job_id)? else {
            tx.commit().map_err(|e| storage_err(e.to_string()))?;
            return Ok(None);
        };
        if job.status != JobStatus::Queued {
            tx.commit().map_err(|e| storage_err(e.to_string()))?;
            return Ok(None);
        }
        if let Some(scheduled) = job.scheduled_at {
            if scheduled > now {
                tx.commit().map_err(|e| storage_err(e.to_string()))?;
                return Ok(None);
            }
        }
        let started = transition_to_running(&tx, &job, now)?;
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(Some(started))
    }

    /// Records a heartbeat for the currently `RUNNING` attempt `attempt_number`.
    /// Returns `false` (no change) when the job does not exist, is not `RUNNING`, or is
    /// currently running a different attempt (`AUD-P0-STORAGE-12`).
    pub fn heartbeat_job(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        let rows = tx
            .execute(
                "UPDATE jobs SET last_heartbeat_at = ?3
                 WHERE job_id = ?1 AND status = 'RUNNING' AND attempt_count = ?2",
                params![
                    job_id.as_str(),
                    i64::from(attempt_number),
                    utc_to_text(&now)
                ],
            )
            .map_err(|e| storage_err(e.to_string()))?;
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(rows == 1)
    }

    pub fn is_cancel_requested(&self, job_id: &JobId) -> DomainResult<bool> {
        let flag: Option<i64> = self
            .conn
            .query_row(
                "SELECT cancel_requested FROM jobs WHERE job_id = ?1",
                params![job_id.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| storage_err(e.to_string()))?;
        Ok(flag.unwrap_or(0) != 0)
    }

    /// Cooperative cancellation: a QUEUED job becomes CANCELLED immediately; a RUNNING job
    /// gets a cancellation request that the runner observes at its next checkpoint and
    /// `finish_attempt` enforces. Terminal jobs are never modified.
    pub fn request_cancel(
        &mut self,
        job_id: &JobId,
        now: DateTime<Utc>,
    ) -> DomainResult<CancelOutcome> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        let Some(job) = load_job_from(&tx, job_id)? else {
            return Err(storage_err(format!("job '{job_id}' not found")));
        };
        if job.status.is_terminal() {
            tx.commit().map_err(|e| storage_err(e.to_string()))?;
            return Ok(CancelOutcome::AlreadyTerminal);
        }
        let outcome = match job.status {
            JobStatus::Queued => {
                tx.execute(
                    "UPDATE jobs
                     SET status = 'CANCELLED', finished_at = ?2, cancel_requested = 0
                     WHERE job_id = ?1 AND status = 'QUEUED'",
                    params![job_id.as_str(), utc_to_text(&now)],
                )
                .map_err(|e| storage_err(e.to_string()))?;
                CancelOutcome::CancelledQueued
            }
            JobStatus::Running => {
                tx.execute(
                    "UPDATE jobs SET cancel_requested = 1 WHERE job_id = ?1 AND status = 'RUNNING'",
                    params![job_id.as_str()],
                )
                .map_err(|e| storage_err(e.to_string()))?;
                CancelOutcome::CancelRequestedRunning
            }
            _ => return Err(storage_err("unreachable job status for cancel")),
        };
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(outcome)
    }

    /// Marks RUNNING jobs without a heartbeat past `timeout_seconds` (or past `deadline`)
    /// as TIMED_OUT and closes their open attempt. Also marks QUEUED jobs past `deadline`.
    /// Returns the affected job ids.
    pub fn reap_stale_jobs(&mut self, now: DateTime<Utc>) -> DomainResult<Vec<JobId>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        quarantine_unreadable_active_jobs_in_tx(&tx, now)?;
        let mut reaped = Vec::new();
        for job in load_jobs_by_status(&tx, JobStatus::Running)? {
            let heartbeat_ref = job
                .last_heartbeat_at
                .or(job.started_at)
                .unwrap_or(job.created_at);
            let heartbeat_deadline =
                heartbeat_ref + Duration::seconds(i64::from(job.timeout_seconds));
            let deadline_exceeded = job.deadline.is_some_and(|d| now > d);
            let heartbeat_expired = now > heartbeat_deadline;
            if deadline_exceeded || heartbeat_expired {
                let reason = if deadline_exceeded {
                    "deadline exceeded while RUNNING"
                } else {
                    "heartbeat timeout: no heartbeat within timeout_seconds"
                };
                timeout_running_job_in_tx(&tx, &job, now, reason)?;
                reaped.push(job.job_id);
            }
        }
        for job in load_jobs_by_status(&tx, JobStatus::Queued)? {
            if job.deadline.is_some_and(|d| now > d) {
                tx.execute(
                    "UPDATE jobs
                     SET status = 'TIMED_OUT', finished_at = ?2, cancel_requested = 0,
                         error_message = 'deadline exceeded while QUEUED'
                     WHERE job_id = ?1 AND status = 'QUEUED'",
                    params![job.job_id.as_str(), utc_to_text(&now)],
                )
                .map_err(|e| storage_err(e.to_string()))?;
                reaped.push(job.job_id);
            }
        }
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(reaped)
    }

    /// Recovers any jobs left in `RUNNING` state from a prior crashed daemon process.
    /// Must only be called once on daemon startup after the single-instance OS lock has
    /// been acquired (guaranteeing no other writer/worker is executing those jobs).
    /// Jobs with remaining attempts (`attempt_count < max_attempts`) are requeued so
    /// checkpointed jobs (such as `backfill_provider_bars`) resume automatically. A job with a
    /// pending cancellation request becomes CANCELLED instead.
    pub fn recover_interrupted_running_jobs(&mut self, now: DateTime<Utc>) -> DomainResult<usize> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        quarantine_unreadable_active_jobs_in_tx(&tx, now)?;
        let mut stmt = tx
            .prepare("SELECT job_id FROM jobs WHERE status = 'RUNNING' ORDER BY created_at ASC")
            .map_err(|e| storage_err(e.to_string()))?;
        let ids: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .map_err(|e| storage_err(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| storage_err(e.to_string()))?;
        drop(stmt);

        let mut recovered = 0usize;
        for raw_id in ids {
            let job_id = JobId::new(&raw_id)?;
            let Some(job) = load_job_from(&tx, &job_id)? else {
                continue;
            };
            if job.status != JobStatus::Running {
                continue;
            }
            // An accepted cancellation stays in force across a crash: never requeue the job.
            let cancel_requested: bool = tx
                .query_row(
                    "SELECT cancel_requested FROM jobs WHERE job_id = ?1",
                    params![job.job_id.as_str()],
                    |r| r.get(0),
                )
                .map_err(|e| storage_err(e.to_string()))?;
            if cancel_requested {
                let reason = "cancelled: cancellation was requested before the daemon crash";
                tx.execute(
                    "UPDATE job_attempts
                     SET finished_at = ?3, outcome = 'CANCELLED', error_message = ?4
                     WHERE job_id = ?1 AND attempt_number = ?2 AND finished_at IS NULL",
                    params![
                        job.job_id.as_str(),
                        job.attempt_count,
                        utc_to_text(&now),
                        reason
                    ],
                )
                .map_err(|e| storage_err(e.to_string()))?;
                tx.execute(
                    "UPDATE jobs
                     SET status = 'CANCELLED', finished_at = ?2, error_class = NULL,
                         error_message = ?3, cancel_requested = 0
                     WHERE job_id = ?1 AND status = 'RUNNING'",
                    params![job.job_id.as_str(), utc_to_text(&now), reason],
                )
                .map_err(|e| storage_err(e.to_string()))?;
            } else if job.attempt_count < job.max_attempts {
                let reason = "interrupted by daemon crash; requeued on startup for resume";
                tx.execute(
                    "UPDATE job_attempts
                     SET finished_at = ?3, outcome = 'FAILED_TRANSIENT',
                         error_class = 'TRANSIENT', error_message = ?4
                     WHERE job_id = ?1 AND attempt_number = ?2 AND finished_at IS NULL",
                    params![
                        job.job_id.as_str(),
                        job.attempt_count,
                        utc_to_text(&now),
                        reason
                    ],
                )
                .map_err(|e| storage_err(e.to_string()))?;
                tx.execute(
                    "UPDATE jobs
                     SET status = 'QUEUED', last_heartbeat_at = NULL,
                         error_class = 'TRANSIENT', error_message = ?2
                     WHERE job_id = ?1 AND status = 'RUNNING'",
                    params![job.job_id.as_str(), reason],
                )
                .map_err(|e| storage_err(e.to_string()))?;
            } else {
                timeout_running_job_in_tx(
                    &tx,
                    &job,
                    now,
                    "interrupted by daemon crash with no remaining retry attempts",
                )?;
            }
            recovered += 1;
        }
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(recovered)
    }

    /// Finishes the currently open attempt of a RUNNING job.
    ///
    /// Rules:
    /// - a late result for a terminal job is ignored (`FinishOutcome::IgnoredLate`) with no
    ///   state change and no report inserted;
    /// - a pending cancellation request wins over a normal completion and records CANCELLED
    ///   (cooperative cancellation);
    /// - transient failures are retried only when `attempt_count < max_attempts`, recorded
    ///   as a new attempt on the same `job_id`; otherwise the job becomes FAILED;
    /// - a SUCCEEDED attempt may carry a report, which is validated and inserted unmodified
    ///   in the same transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_attempt(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
        outcome: AttemptOutcome,
        error_class: Option<ErrorClass>,
        error_message: Option<String>,
        result_ref: Option<String>,
        report: Option<&ReportContract>,
        now: DateTime<Utc>,
    ) -> DomainResult<FinishOutcome> {
        match outcome {
            AttemptOutcome::FailedTransient => {
                if error_class != Some(ErrorClass::Transient) {
                    return Err(DomainError::ValidationError(
                        "FAILED_TRANSIENT attempt requires error_class TRANSIENT".to_string(),
                    ));
                }
            }
            AttemptOutcome::FailedPermanent => {
                if !matches!(
                    error_class,
                    Some(ErrorClass::Permanent) | Some(ErrorClass::Panic)
                ) {
                    return Err(DomainError::ValidationError(
                        "FAILED_PERMANENT attempt requires error_class PERMANENT or PANIC"
                            .to_string(),
                    ));
                }
            }
            AttemptOutcome::Succeeded | AttemptOutcome::Cancelled | AttemptOutcome::TimedOut => {
                if error_class.is_some() {
                    return Err(DomainError::ValidationError(format!(
                        "attempt outcome '{}' must not carry an error_class",
                        outcome.as_str()
                    )));
                }
            }
        }
        if let Some(report) = report {
            let allow_report = outcome == AttemptOutcome::Succeeded
                || (outcome == AttemptOutcome::FailedPermanent
                    && error_class == Some(ErrorClass::Panic));
            if !allow_report {
                return Err(DomainError::ValidationError(
                    "a report can only be attached to a SUCCEEDED or PANIC-failed attempt"
                        .to_string(),
                ));
            }
            if report.job_id != *job_id {
                return Err(DomainError::ValidationError(format!(
                    "report job_id '{}' does not match job '{}'",
                    report.job_id, job_id
                )));
            }
            report.validate()?;
            reject_legacy_option_a_report(report)?;
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        let Some(job) = load_job_from(&tx, job_id)? else {
            return Err(storage_err(format!("job '{job_id}' not found")));
        };
        if job.status.is_terminal() {
            tx.commit().map_err(|e| storage_err(e.to_string()))?;
            return Ok(FinishOutcome::IgnoredLate);
        }
        // Check attempt number inside the IMMEDIATE transaction before rejecting non-RUNNING:
        // - If RUNNING on another attempt, ignore the stale result without changing state.
        // - If back in QUEUED after an earlier attempt closed/recovered (1..=attempt_count),
        //   ignore a late result from that earlier attempt rather than returning an error.
        let is_stale_attempt = match job.status {
            JobStatus::Running => attempt_number != job.attempt_count,
            JobStatus::Queued => attempt_number > 0 && attempt_number <= job.attempt_count,
            _ => false,
        };
        if is_stale_attempt {
            tx.commit().map_err(|e| storage_err(e.to_string()))?;
            return Ok(FinishOutcome::IgnoredLate);
        }
        if job.status != JobStatus::Running {
            return Err(storage_err(format!(
                "job '{}' is not RUNNING (status {})",
                job_id,
                job.status.as_str()
            )));
        }
        let cancel_requested: i64 = tx
            .query_row(
                "SELECT cancel_requested FROM jobs WHERE job_id = ?1",
                params![job_id.as_str()],
                |r| r.get(0),
            )
            .map_err(|e| storage_err(e.to_string()))?;

        let effective_outcome = if cancel_requested != 0 && outcome != AttemptOutcome::TimedOut {
            AttemptOutcome::Cancelled
        } else {
            outcome
        };

        // P0B-06-A10 (K-56): generic `finish_attempt` cannot succeed a RunEwmacStrategy job
        // without the dedicated Option B strategy commit carrying verified SyntheticOriginProof.
        if job.job_type == JobType::RunEwmacStrategy
            && effective_outcome == AttemptOutcome::Succeeded
        {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: RunEwmacStrategy jobs cannot succeed via generic finish_attempt; must use commit_strategy_run_and_succeed_job with verified SyntheticOriginProof or PreregisteredForwardOriginProof (K-56, P0B-06-A10, P0B-05)"
            )));
        }

        let finish = complete_job_attempt_in_tx(
            &tx,
            &job,
            attempt_number,
            effective_outcome,
            error_class,
            error_message.clone(),
            result_ref,
            report,
            now,
        )?;
        if job.job_type == JobType::RunEwmacStrategy
            && effective_outcome != AttemptOutcome::Succeeded
        {
            let fail_reason = error_message
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| {
                    format!("job attempt ended with {}", effective_outcome.as_str())
                });
            crate::ewmac::record_failed_strategy_run_outcome_if_open_in_tx(
                &tx,
                job_id,
                attempt_number,
                &fail_reason,
                now,
            )?;
        }
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(finish)
    }

    /// Inserts an append-only report without changing its content. The database triggers
    /// reject any later UPDATE or DELETE.
    pub fn insert_report(&mut self, report: &ReportContract) -> DomainResult<()> {
        report.validate()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| storage_err(e.to_string()))?;
        insert_report_in_tx(&tx, report)?;
        tx.commit().map_err(|e| storage_err(e.to_string()))?;
        Ok(())
    }

    pub fn load_report(&self, report_id: &str) -> DomainResult<Option<ReportContract>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT report_json FROM job_reports WHERE report_id = ?1",
                params![report_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| storage_err(e.to_string()))?;
        raw.map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| storage_err(format!("invalid stored report JSON: {e}")))
        })
        .transpose()
    }

    /// Returns the exact stored JSON text of a report (proves it is recorded unmodified).
    pub fn load_report_json(&self, report_id: &str) -> DomainResult<Option<String>> {
        self.conn
            .query_row(
                "SELECT report_json FROM job_reports WHERE report_id = ?1",
                params![report_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| storage_err(e.to_string()))
    }

    pub fn load_reports_for_job(&self, job_id: &JobId) -> DomainResult<Vec<ReportContract>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT report_json FROM job_reports WHERE job_id = ?1
                 ORDER BY generated_at ASC, report_id ASC",
            )
            .map_err(|e| storage_err(e.to_string()))?;
        let rows = stmt
            .query_map(params![job_id.as_str()], |r| r.get::<_, String>(0))
            .map_err(|e| storage_err(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            let json = row.map_err(|e| storage_err(e.to_string()))?;
            out.push(
                serde_json::from_str(&json)
                    .map_err(|e| storage_err(format!("invalid stored report JSON: {e}")))?,
            );
        }
        Ok(out)
    }

    pub fn load_job_attempts(&self, job_id: &JobId) -> DomainResult<Vec<JobAttempt>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT job_id, attempt_number, started_at, finished_at, outcome, error_class,
                        error_message, result_ref
                 FROM job_attempts WHERE job_id = ?1 ORDER BY attempt_number ASC",
            )
            .map_err(|e| storage_err(e.to_string()))?;
        let rows = stmt
            .query_map(params![job_id.as_str()], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                ))
            })
            .map_err(|e| storage_err(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            let (
                job_id,
                attempt_number,
                started_at,
                finished_at,
                outcome,
                error_class,
                error_message,
                result_ref,
            ) = row.map_err(|e| storage_err(e.to_string()))?;
            out.push(JobAttempt {
                job_id: JobId::new(&job_id)?,
                attempt_number,
                started_at: parse_ts(&started_at)?,
                finished_at: parse_opt_ts(finished_at)?,
                outcome: parse_opt_outcome(outcome)?,
                error_class: parse_opt_error_class(error_class)?,
                error_message,
                result_ref,
            });
        }
        Ok(out)
    }

    /// Creates a brand-new schema-0009 database at a non-existent `path` containing one
    /// `job-contract-v1` row (prior to migration `0010`, so `jobs.team_id` does not exist yet).
    /// Refuses if `path` already exists so it can never bypass admission on a live database.
    /// Used by upgrade/legacy-queue integration tests in `aiges-worker`.
    pub fn seed_pre_0010_database_with_legacy_job(
        path: &std::path::Path,
        legacy_job: &NewJob,
        now: DateTime<Utc>,
    ) -> DomainResult<JobId> {
        if path.exists() {
            return Err(DomainError::ValidationError(format!(
                "refusing to seed pre-0010 fixture over existing database '{}'",
                path.display()
            )));
        }
        legacy_job.validate()?;
        let job_id = job_id_for_idempotency_key(&legacy_job.idempotency_key)?;
        let payload = legacy_job.payload();
        let payload_json = payload.canonical_json()?;
        let payload_hash_v1 = payload.payload_hash_sha256()?;
        let scope_json = serde_json::to_string(&legacy_job.scope)
            .map_err(|e| storage_err(format!("scope encoding failed: {e}")))?;
        let input_refs_json = serde_json::to_string(&legacy_job.input_refs)
            .map_err(|e| storage_err(format!("input_refs encoding failed: {e}")))?;

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| DomainError::IoError(e.to_string()))?;
            }
        }
        let mut conn = Connection::open(path).map_err(|e| storage_err(e.to_string()))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .map_err(|e| storage_err(e.to_string()))?;
        crate::migrations::migrate(&mut conn, &crate::migrations::MIGRATIONS[..9])
            .map_err(|e| storage_err(e.to_string()))?;
        conn.execute(
            "INSERT INTO jobs
             (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
              idempotency_key, payload_hash_sha256, payload_json, created_at, scheduled_at,
              started_at, finished_at, deadline, timeout_seconds, max_attempts, attempt_count,
              last_heartbeat_at, cancel_requested, status, result_ref, error_class, error_message)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, NULL, ?12, ?13, ?14, 0, NULL, 0, 'QUEUED', NULL, NULL, NULL)",
            params![
                job_id.as_str(),
                legacy_job.job_type.as_str(),
                JOB_CONTRACT_VERSION_V1,
                scope_json,
                i64::from(legacy_job.scope.priority),
                input_refs_json,
                legacy_job.idempotency_key,
                payload_hash_v1,
                payload_json,
                utc_to_text(&now),
                opt_ts(&legacy_job.scheduled_at),
                opt_ts(&legacy_job.deadline),
                i64::from(legacy_job.timeout_seconds),
                i64::from(legacy_job.max_attempts),
            ],
        )
        .map_err(|e| storage_err(e.to_string()))?;
        Ok(job_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{
        Clock, ErrorClass, FixedClock, JobScope, JobType, NewJob, ReportContract,
        REPORT_SCHEMA_VERSION,
    };
    use chrono::TimeZone;
    use serde_json::json;

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_800_000_000 + secs, 0).unwrap()
    }

    fn scope(priority: u32) -> JobScope {
        JobScope {
            market: "idx_equity".to_string(),
            instruments: vec![],
            team: "research".to_string(),
            role: "research-baseline".to_string(),
            priority,
            priority_reason: "test priority".to_string(),
            requester: "unit-test".to_string(),
        }
    }

    fn new_job(key: &str, payload: serde_json::Value, max_attempts: u32) -> NewJob {
        NewJob {
            job_type: JobType::VerifyReproducibility,
            scope: scope(0),
            input_refs: vec!["input:test".to_string()],
            idempotency_key: key.to_string(),
            payload,
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts,
        }
    }

    fn sample_report(job: &JobContract, report_id: &str) -> ReportContract {
        ReportContract {
            report_id: report_id.to_string(),
            job_id: job.job_id.clone(),
            producer: "aiges-worker:research:research-baseline".to_string(),
            schema_version: REPORT_SCHEMA_VERSION.to_string(),
            scope: job.scope.clone(),
            generated_at: ts(1),
            decision_time: ts(1),
            findings: vec!["instruments_evaluated=1".to_string()],
            supporting_evidence: vec!["digest:abc".to_string()],
            opposing_evidence: vec!["exploratory sample".to_string()],
            limitations: vec!["not statistical pass".to_string()],
            source_refs: vec!["file:config/master_rules.idx_exploratory_p0.toml".to_string()],
            reason: "test run".to_string(),
            payload_hash_sha256: String::new(),
            supersedes: None,
        }
        .with_computed_payload_hash()
        .unwrap()
    }

    #[test]
    fn submit_same_key_same_payload_returns_existing_job_and_different_payload_is_rejected() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let job = new_job("key-a", json!({"date": "2021-02-05"}), 1);
        let first = store.submit_job(&job, ts(0)).unwrap();
        assert!(first.created);
        assert_eq!(first.job.status, JobStatus::Queued);
        assert_eq!(first.job.contract_version, JOB_CONTRACT_VERSION);

        let again = store.submit_job(&job, ts(5)).unwrap();
        assert!(!again.created);
        assert_eq!(again.job.job_id, first.job.job_id);
        assert_eq!(again.job.created_at, first.job.created_at);
        assert_eq!(store.list_jobs().unwrap().len(), 1);

        let conflicting = new_job("key-a", json!({"date": "2021-02-08"}), 1);
        let err = store.submit_job(&conflicting, ts(6)).unwrap_err();
        assert!(
            matches!(err, DomainError::IdempotencyConflict { .. }),
            "expected IdempotencyConflict, got {err:?}"
        );
        assert_eq!(store.list_jobs().unwrap().len(), 1);
    }

    #[test]
    fn claim_is_priority_fifo_and_records_attempt_on_same_job() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let mut low = new_job("low", json!({"n": 1}), 3);
        low.scope.priority = 1;
        let mut high = new_job("high", json!({"n": 2}), 3);
        high.scope.priority = 9;
        let first_low = store.submit_job(&low, ts(0)).unwrap();
        let high_job = store.submit_job(&high, ts(1)).unwrap();

        let claimed = store.claim_next_job(ts(2)).unwrap().unwrap();
        assert_eq!(claimed.job_id, high_job.job.job_id);
        assert_eq!(claimed.status, JobStatus::Running);
        assert_eq!(claimed.attempt_count, 1);
        assert_eq!(claimed.started_at, Some(ts(2)));
        assert_eq!(claimed.last_heartbeat_at, Some(ts(2)));

        let claimed2 = store.claim_next_job(ts(3)).unwrap().unwrap();
        assert_eq!(claimed2.job_id, first_low.job.job_id);
        assert_eq!(claimed2.attempt_count, 1);

        let attempts = store.load_job_attempts(&claimed.job_id).unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].attempt_number, 1);
        assert!(attempts[0].finished_at.is_none());
    }

    #[test]
    fn scheduled_job_is_not_claimed_before_its_time() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let mut job = new_job("scheduled", json!({}), 1);
        job.scheduled_at = Some(ts(100));
        let submitted = store.submit_job(&job, ts(0)).unwrap();
        assert!(store.claim_next_job(ts(50)).unwrap().is_none());
        let claimed = store.claim_next_job(ts(100)).unwrap().unwrap();
        assert_eq!(claimed.job_id, submitted.job.job_id);
    }

    #[test]
    fn attempt_outcome_and_error_class_must_agree() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let job = new_job("class-mismatch", json!({}), 3);
        let submitted = store.submit_job(&job, ts(0)).unwrap();
        let job_id = submitted.job.job_id.clone();
        store.claim_next_job(ts(1)).unwrap().unwrap();
        for (outcome, class) in [
            (AttemptOutcome::FailedTransient, Some(ErrorClass::Permanent)),
            (AttemptOutcome::FailedTransient, None),
            (AttemptOutcome::FailedPermanent, Some(ErrorClass::Transient)),
            (AttemptOutcome::FailedPermanent, None),
        ] {
            assert!(
                store
                    .finish_attempt(
                        &job_id,
                        1,
                        outcome,
                        class,
                        Some("x".into()),
                        None,
                        None,
                        ts(2)
                    )
                    .is_err(),
                "{outcome:?} with {class:?} must be rejected"
            );
        }
        // Rejected calls must not have changed the job.
        let still = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(still.status, JobStatus::Running);
        assert_eq!(still.attempt_count, 1);
    }

    #[test]
    fn transient_failure_retries_bounded_as_new_attempt_on_same_job_id() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let job = new_job("retry", json!({"x": 1}), 2);
        let submitted = store.submit_job(&job, ts(0)).unwrap();
        let job_id = submitted.job.job_id.clone();

        let a1 = store.claim_next_job(ts(1)).unwrap().unwrap();
        assert_eq!(a1.attempt_count, 1);
        let out = store
            .finish_attempt(
                &job_id,
                a1.attempt_count,
                AttemptOutcome::FailedTransient,
                Some(ErrorClass::Transient),
                Some("database is locked".to_string()),
                None,
                None,
                ts(2),
            )
            .unwrap();
        assert_eq!(out, FinishOutcome::Recorded);
        let requeued = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(requeued.status, JobStatus::Queued);
        assert_eq!(requeued.attempt_count, 1);
        assert!(requeued.finished_at.is_none());
        assert_eq!(requeued.error_class, Some(ErrorClass::Transient));

        let a2 = store.claim_next_job(ts(3)).unwrap().unwrap();
        assert_eq!(a2.job_id, job_id);
        assert_eq!(a2.attempt_count, 2);
        let out = store
            .finish_attempt(
                &job_id,
                a2.attempt_count,
                AttemptOutcome::FailedTransient,
                Some(ErrorClass::Transient),
                Some("database is locked".to_string()),
                None,
                None,
                ts(4),
            )
            .unwrap();
        assert_eq!(out, FinishOutcome::Recorded);
        let failed = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(failed.status, JobStatus::Failed);
        assert_eq!(failed.attempt_count, 2);
        assert_eq!(failed.finished_at, Some(ts(4)));
        assert!(store.claim_next_job(ts(5)).unwrap().is_none());

        let attempts = store.load_job_attempts(&job_id).unwrap();
        assert_eq!(attempts.len(), 2);
        assert!(attempts
            .iter()
            .all(|a| a.outcome == Some(AttemptOutcome::FailedTransient)));
        assert_eq!(attempts[0].attempt_number, 1);
        assert_eq!(attempts[1].attempt_number, 2);
    }

    #[test]
    fn permanent_failure_is_not_retried() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let job = new_job("permanent", json!({}), 5);
        let job_id = store.submit_job(&job, ts(0)).unwrap().job.job_id;
        store.claim_next_job(ts(1)).unwrap().unwrap();
        store
            .finish_attempt(
                &job_id,
                1,
                AttemptOutcome::FailedPermanent,
                Some(ErrorClass::Permanent),
                Some("missing config".to_string()),
                None,
                None,
                ts(2),
            )
            .unwrap();
        let failed = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(failed.status, JobStatus::Failed);
        assert_eq!(failed.attempt_count, 1);
        assert_eq!(failed.error_class, Some(ErrorClass::Permanent));
        assert!(store.claim_next_job(ts(3)).unwrap().is_none());
    }

    #[test]
    fn late_result_does_not_change_terminal_status_or_insert_report() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let job = new_job("late", json!({}), 1);
        let submitted = store.submit_job(&job, ts(0)).unwrap();
        let job_id = submitted.job.job_id.clone();
        store.claim_next_job(ts(1)).unwrap().unwrap();
        let report = sample_report(&submitted.job, "report-late-1");
        store
            .finish_attempt(
                &job_id,
                1,
                AttemptOutcome::Succeeded,
                None,
                None,
                Some("report-late-1".to_string()),
                Some(&report),
                ts(2),
            )
            .unwrap();
        let succeeded = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(succeeded.status, JobStatus::Succeeded);
        assert_eq!(succeeded.finished_at, Some(ts(2)));

        let late_report = sample_report(&submitted.job, "report-late-2");
        let late = store
            .finish_attempt(
                &job_id,
                1,
                AttemptOutcome::FailedPermanent,
                Some(ErrorClass::Permanent),
                Some("late error".to_string()),
                Some("late-result".to_string()),
                None,
                ts(50),
            )
            .unwrap();
        assert_eq!(late, FinishOutcome::IgnoredLate);
        let late_success_report = store
            .finish_attempt(
                &job_id,
                1,
                AttemptOutcome::Succeeded,
                None,
                None,
                Some("late-success".to_string()),
                Some(&late_report),
                ts(60),
            )
            .unwrap();
        assert_eq!(late_success_report, FinishOutcome::IgnoredLate);

        let after = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(after.status, JobStatus::Succeeded);
        assert_eq!(after.result_ref.as_deref(), Some("report-late-1"));
        assert_eq!(after.finished_at, Some(ts(2)));
        assert!(store.load_report("report-late-2").unwrap().is_none());
        assert_eq!(store.load_job_attempts(&job_id).unwrap().len(), 1);

        // A late cancel request on a terminal job is also ignored.
        assert_eq!(
            store.request_cancel(&job_id, ts(70)).unwrap(),
            CancelOutcome::AlreadyTerminal
        );
        assert_eq!(
            store.get_job(&job_id).unwrap().unwrap().status,
            JobStatus::Succeeded
        );
    }

    #[test]
    fn cooperative_cancellation_cancels_queued_and_marks_running_until_acknowledged() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let queued = store
            .submit_job(&new_job("q-cancel", json!({"q": 1}), 1), ts(0))
            .unwrap()
            .job;
        assert_eq!(
            store.request_cancel(&queued.job_id, ts(1)).unwrap(),
            CancelOutcome::CancelledQueued
        );
        let cancelled = store.get_job(&queued.job_id).unwrap().unwrap();
        assert_eq!(cancelled.status, JobStatus::Cancelled);
        assert_eq!(cancelled.finished_at, Some(ts(1)));

        let running = store
            .submit_job(&new_job("r-cancel", json!({"r": 1}), 1), ts(2))
            .unwrap()
            .job;
        let claimed = store.claim_next_job(ts(3)).unwrap().unwrap();
        assert_eq!(claimed.job_id, running.job_id);
        assert_eq!(
            store.request_cancel(&running.job_id, ts(4)).unwrap(),
            CancelOutcome::CancelRequestedRunning
        );
        assert!(store.is_cancel_requested(&running.job_id).unwrap());
        let still_running = store.get_job(&running.job_id).unwrap().unwrap();
        assert_eq!(still_running.status, JobStatus::Running);

        // Even if the runner reports success after a cancellation request, the
        // cooperative cancellation wins and no report is recorded.
        let report = sample_report(&running, "report-cancel");
        store
            .finish_attempt(
                &running.job_id,
                1,
                AttemptOutcome::Succeeded,
                None,
                None,
                Some("report-cancel".to_string()),
                Some(&report),
                ts(5),
            )
            .unwrap();
        let done = store.get_job(&running.job_id).unwrap().unwrap();
        assert_eq!(done.status, JobStatus::Cancelled);
        assert_eq!(done.finished_at, Some(ts(5)));
        assert!(store.load_report("report-cancel").unwrap().is_none());
        let attempts = store.load_job_attempts(&running.job_id).unwrap();
        assert_eq!(attempts[0].outcome, Some(AttemptOutcome::Cancelled));
    }

    #[test]
    fn heartbeat_and_reaper_mark_stale_running_job_timed_out() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let mut job = new_job("timeout", json!({}), 1);
        job.timeout_seconds = 10;
        let job_id = store.submit_job(&job, ts(0)).unwrap().job.job_id;
        store.claim_next_job(ts(0)).unwrap().unwrap();

        assert_eq!(store.reap_stale_jobs(ts(10)).unwrap(), Vec::<JobId>::new());
        assert!(store.heartbeat_job(&job_id, 1, ts(5)).unwrap());
        assert!(!store
            .heartbeat_job(&JobId::new("job-missing").unwrap(), 1, ts(5))
            .unwrap());
        // last heartbeat at ts(5) + 10s => stale only strictly after ts(15).
        assert_eq!(store.reap_stale_jobs(ts(15)).unwrap(), Vec::<JobId>::new());
        let reaped = store.reap_stale_jobs(ts(16)).unwrap();
        assert_eq!(reaped, vec![job_id.clone()]);
        let timed_out = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(timed_out.status, JobStatus::TimedOut);
        assert_eq!(timed_out.finished_at, Some(ts(16)));
        let attempts = store.load_job_attempts(&job_id).unwrap();
        assert_eq!(attempts[0].outcome, Some(AttemptOutcome::TimedOut));
        assert_eq!(attempts[0].finished_at, Some(ts(16)));
        // Reaping is idempotent and terminal status cannot be overwritten.
        assert_eq!(store.reap_stale_jobs(ts(100)).unwrap(), Vec::<JobId>::new());
        assert!(!store.heartbeat_job(&job_id, 1, ts(101)).unwrap());
    }

    #[test]
    fn deadline_expiry_times_out_queued_and_running_jobs() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let mut queued = new_job("deadline-q", json!({"q": 2}), 1);
        queued.deadline = Some(ts(5));
        let queued_id = store.submit_job(&queued, ts(0)).unwrap().job.job_id;
        assert_eq!(store.reap_stale_jobs(ts(5)).unwrap(), Vec::<JobId>::new());
        assert_eq!(
            store.reap_stale_jobs(ts(6)).unwrap(),
            vec![queued_id.clone()]
        );
        assert_eq!(
            store.get_job(&queued_id).unwrap().unwrap().status,
            JobStatus::TimedOut
        );

        let mut running = new_job("deadline-r", json!({"r": 2}), 1);
        running.deadline = Some(ts(20));
        running.timeout_seconds = 3600;
        let running_id = store.submit_job(&running, ts(10)).unwrap().job.job_id;
        store.claim_next_job(ts(10)).unwrap().unwrap();
        assert_eq!(store.reap_stale_jobs(ts(20)).unwrap(), Vec::<JobId>::new());
        assert_eq!(store.reap_stale_jobs(ts(21)).unwrap(), vec![running_id]);
    }

    #[test]
    fn report_is_recorded_unmodified_and_database_refuses_update_or_delete() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let job = store
            .submit_job(&new_job("report-job", json!({}), 1), ts(0))
            .unwrap()
            .job;
        store.claim_next_job(ts(1)).unwrap().unwrap();
        let report = sample_report(&job, "report-1");
        store
            .finish_attempt(
                &job.job_id,
                1,
                AttemptOutcome::Succeeded,
                None,
                None,
                Some("report-1".to_string()),
                Some(&report),
                ts(2),
            )
            .unwrap();

        let loaded = store.load_report("report-1").unwrap().unwrap();
        assert_eq!(loaded, report);
        let raw = store.load_report_json("report-1").unwrap().unwrap();
        assert_eq!(raw, serde_json::to_string(&report).unwrap());
        assert_eq!(
            store.load_reports_for_job(&job.job_id).unwrap(),
            vec![report.clone()]
        );

        let update = store.conn.execute(
            "UPDATE job_reports SET reason = 'tampered' WHERE report_id = 'report-1'",
            [],
        );
        assert!(
            update.is_err(),
            "UPDATE on job_reports must be refused by trigger"
        );
        let delete = store
            .conn
            .execute("DELETE FROM job_reports WHERE report_id = 'report-1'", []);
        assert!(
            delete.is_err(),
            "DELETE on job_reports must be refused by trigger"
        );
        assert_eq!(store.load_report("report-1").unwrap().unwrap(), report);
    }

    #[test]
    fn report_without_reason_source_or_valid_hash_is_rejected() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let job = store
            .submit_job(&new_job("bad-report", json!({}), 1), ts(0))
            .unwrap()
            .job;
        store.claim_next_job(ts(1)).unwrap().unwrap();

        let good = sample_report(&job, "report-good");
        let mut no_reason = good.clone();
        no_reason.report_id = "report-no-reason".to_string();
        no_reason.reason = " ".to_string();
        no_reason.payload_hash_sha256 = no_reason.compute_payload_hash().unwrap();
        assert!(matches!(
            store.insert_report(&no_reason).unwrap_err(),
            DomainError::ValidationError(_)
        ));

        let mut no_source = good.clone();
        no_source.report_id = "report-no-source".to_string();
        no_source.source_refs.clear();
        no_source.payload_hash_sha256 = no_source.compute_payload_hash().unwrap();
        assert!(store.insert_report(&no_source).is_err());

        let mut bad_hash = good.clone();
        bad_hash.report_id = "report-bad-hash".to_string();
        bad_hash.payload_hash_sha256 = "0".repeat(64);
        assert!(store.insert_report(&bad_hash).is_err());

        // Duplicate report id is rejected (append-only, no overwrite).
        store.insert_report(&good).unwrap();
        let err = store.insert_report(&good).unwrap_err();
        assert!(matches!(err, DomainError::StorageError(_)));
        assert_eq!(store.load_reports_for_job(&job.job_id).unwrap().len(), 1);
    }

    #[test]
    fn fixed_clock_returns_its_instant_without_system_clock() {
        let clock = FixedClock::new(ts(42));
        assert_eq!(clock.now(), ts(42));
    }

    #[test]
    fn submit_job_rejects_research_job_types_to_prevent_bypass() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        for jt in [JobType::RunResearchBaseline, JobType::RunSaksiShadow] {
            let mut j = new_job("research-shortcut", json!({}), 1);
            j.job_type = jt;
            let err = store.submit_job(&j, ts(0)).unwrap_err();
            assert!(
                matches!(err, DomainError::ValidationError(_)),
                "submit_job must reject {} with ValidationError, got {err:?}",
                jt.as_str()
            );
        }
        assert!(store.list_jobs().unwrap().is_empty());
    }

    #[test]
    fn submit_job_v2_conflicts_on_different_market_instruments_or_input_refs_and_ignores_order() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let base = NewJob {
            job_type: JobType::BackfillProviderBars,
            scope: JobScope {
                market: "forex".to_string(),
                instruments: vec!["GBPUSD".to_string(), "EURUSD".to_string()],
                team: "research".to_string(),
                role: "backfill".to_string(),
                priority: 1,
                priority_reason: "r1".to_string(),
                requester: "alice".to_string(),
            },
            input_refs: vec!["ref:b".to_string(), "ref:a".to_string()],
            idempotency_key: "backfill-k1".to_string(),
            payload: json!({"b": 2, "a": {"y": 1, "x": 2}}),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 1,
        };
        let first = store.submit_job(&base, ts(0)).unwrap();
        assert!(first.created);
        assert_eq!(first.job.contract_version, JOB_CONTRACT_VERSION);
        assert_eq!(first.job.team_id, None);

        // Different JSON key order, instrument order, input_refs order, requester/role/priority -> same job.
        let mut same = base.clone();
        same.payload = json!({"a": {"x": 2, "y": 1}, "b": 2});
        same.scope.instruments = vec!["EURUSD".to_string(), "GBPUSD".to_string()];
        same.input_refs = vec!["ref:a".to_string(), "ref:b".to_string()];
        same.scope.requester = "bob".to_string();
        same.scope.role = "other-role".to_string();
        same.scope.priority = 9;
        let again = store.submit_job(&same, ts(1)).unwrap();
        assert!(!again.created);
        assert_eq!(again.job.job_id, first.job.job_id);
        assert_eq!(store.list_jobs().unwrap().len(), 1);

        // Different market -> IdempotencyConflict.
        let mut diff_market = base.clone();
        diff_market.scope.market = "crypto".to_string();
        assert!(matches!(
            store.submit_job(&diff_market, ts(2)).unwrap_err(),
            DomainError::IdempotencyConflict { .. }
        ));

        // Different instruments -> IdempotencyConflict (non-research BackfillProviderBars).
        let mut diff_inst = base.clone();
        diff_inst.scope.instruments = vec!["USDJPY".to_string()];
        assert!(matches!(
            store.submit_job(&diff_inst, ts(3)).unwrap_err(),
            DomainError::IdempotencyConflict { .. }
        ));

        // Different input_refs -> IdempotencyConflict.
        let mut diff_refs = base.clone();
        diff_refs.input_refs = vec!["ref:a".to_string(), "ref:c".to_string()];
        assert!(matches!(
            store.submit_job(&diff_refs, ts(4)).unwrap_err(),
            DomainError::IdempotencyConflict { .. }
        ));

        // Existing job must remain untouched.
        assert_eq!(store.list_jobs().unwrap().len(), 1);
        assert_eq!(
            store.get_job(&first.job.job_id).unwrap().unwrap(),
            first.job
        );
    }

    #[test]
    fn submit_job_recognizes_legacy_v1_row_and_conflicts_on_different_input_refs() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let legacy = NewJob {
            job_type: JobType::BackfillProviderBars,
            scope: JobScope {
                market: "idx_equity".to_string(),
                instruments: vec![],
                team: "research".to_string(),
                role: "operator-submitted".to_string(),
                priority: 0,
                priority_reason: "legacy".to_string(),
                requester: "old-cli".to_string(),
            },
            input_refs: vec!["ref:b".to_string(), "ref:a".to_string()],
            idempotency_key: "legacy-v1-key".to_string(),
            payload: json!({"provider": "exness", "instrument": "EURUSD"}),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 1,
        };
        let job_id = job_id_for_idempotency_key(&legacy.idempotency_key).unwrap();
        let v1_hash = legacy.payload().payload_hash_sha256().unwrap();
        let v1_json = legacy.payload().canonical_json().unwrap();
        let legacy_contract = JobContract {
            job_id: job_id.clone(),
            job_type: legacy.job_type,
            contract_version: JOB_CONTRACT_VERSION_V1.to_string(),
            scope: legacy.scope.clone(),
            team_id: None,
            input_refs: legacy.input_refs.clone(),
            idempotency_key: legacy.idempotency_key.clone(),
            payload_hash_sha256: v1_hash.clone(),
            payload_json: v1_json,
            created_at: ts(0),
            scheduled_at: None,
            started_at: None,
            finished_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 1,
            attempt_count: 0,
            last_heartbeat_at: None,
            status: JobStatus::Queued,
            result_ref: None,
            error_class: None,
            error_message: None,
        };
        insert_job_row(&store.conn, &legacy_contract).unwrap();

        // Resubmitting with derived v2 scope (forex, ["EURUSD"]) and reordered input_refs -> matches v1!
        let mut resend_same = legacy.clone();
        resend_same.scope.market = "forex".to_string();
        resend_same.scope.instruments = vec!["EURUSD".to_string()];
        resend_same.input_refs = vec!["ref:a".to_string(), "ref:b".to_string()];
        let out = store.submit_job(&resend_same, ts(1)).unwrap();
        assert!(!out.created);
        assert_eq!(out.job.job_id, job_id);
        assert_eq!(out.job.contract_version, JOB_CONTRACT_VERSION_V1);
        assert_eq!(out.job.payload_hash_sha256, v1_hash);

        // Resubmitting with different input_refs -> IdempotencyConflict with two distinct hashes, v1 row unchanged.
        let mut resend_diff_refs = resend_same;
        resend_diff_refs.input_refs = vec!["ref:c".to_string()];
        let err = store.submit_job(&resend_diff_refs, ts(2)).unwrap_err();
        match err {
            DomainError::IdempotencyConflict {
                existing_payload_hash,
                incoming_payload_hash,
                ..
            } => {
                assert_ne!(existing_payload_hash, incoming_payload_hash);
            }
            other => panic!("expected IdempotencyConflict, got {other:?}"),
        }
        let stored = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(stored.contract_version, JOB_CONTRACT_VERSION_V1);
        assert_eq!(stored.payload_hash_sha256, v1_hash);
    }

    #[test]
    fn submit_job_rejects_unknown_contract_version_even_when_hash_matches_v2() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let j = new_job("unknown-ver", json!({"dir": "x"}), 1);
        let first = store.submit_job(&j, ts(0)).unwrap();
        store
            .conn
            .execute(
                "UPDATE jobs SET contract_version = 'job-contract-v99' WHERE job_id = ?1",
                params![first.job.job_id.as_str()],
            )
            .unwrap();
        let err = store.submit_job(&j, ts(1)).unwrap_err();
        assert!(
            !matches!(err, DomainError::IdempotencyConflict { .. }),
            "unknown contract_version must not be reported as IdempotencyConflict, got {err:?}"
        );
        assert!(
            err.to_string().contains("job-contract-v99"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn p13_stale_attempt_must_not_finish_newer_attempt() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let id = store
            .submit_job(&new_job("p13-key", json!({"x": 1}), 3), ts(0))
            .unwrap()
            .job
            .job_id;
        let a1 = store.claim_next_job(ts(1)).unwrap().unwrap();
        assert_eq!(a1.attempt_count, 1);
        store.recover_interrupted_running_jobs(ts(2)).unwrap();
        let a2 = store.claim_next_job(ts(3)).unwrap().unwrap();
        assert_eq!(a2.attempt_count, 2);

        let late_report = sample_report(&a1, "report-p13-a1");
        let late = store
            .finish_attempt(
                &id,
                a1.attempt_count,
                AttemptOutcome::Succeeded,
                None,
                None,
                Some("result-of-attempt-1".to_string()),
                Some(&late_report),
                ts(4),
            )
            .unwrap();
        assert_eq!(late, FinishOutcome::IgnoredLate);
        let job = store.get_job(&id).unwrap().unwrap();
        assert_eq!(job.status, JobStatus::Running);
        assert_eq!(job.attempt_count, 2);
        assert!(store.load_report("report-p13-a1").unwrap().is_none());
        let attempts = store.load_job_attempts(&id).unwrap();
        assert_eq!(attempts[1].outcome, None);
        assert_eq!(attempts[1].result_ref, None);
    }

    #[test]
    fn p15_unreadable_queued_row_must_not_block_queue() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let bad = store
            .submit_job(&new_job("p15-bad", json!({"bad": 1}), 1), ts(0))
            .unwrap()
            .job
            .job_id;
        let good = store
            .submit_job(&new_job("p15-good", json!({"good": 1}), 1), ts(1))
            .unwrap()
            .job
            .job_id;
        store
            .conn
            .execute(
                "UPDATE jobs SET job_type = 'future_job_type' WHERE job_id = ?1",
                params![bad.as_str()],
            )
            .unwrap();

        let reaped = store.reap_stale_jobs(ts(2)).unwrap();
        assert!(reaped.is_empty());
        let claimed = store.claim_next_job(ts(2)).unwrap().unwrap();
        assert_eq!(claimed.job_id, good);
        let (status, error_class, error_message): (String, Option<String>, Option<String>) = store
            .conn
            .query_row(
                "SELECT status, error_class, error_message FROM jobs WHERE job_id = ?1",
                params![bad.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(status, "FAILED");
        assert_eq!(error_class.as_deref(), Some("PERMANENT"));
        assert!(error_message
            .as_deref()
            .unwrap_or("")
            .starts_with("unreadable_job_row: "));
    }

    #[test]
    fn p13_stale_attempt_heartbeat_and_queued_finish_are_ignored() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let id = store
            .submit_job(&new_job("p13-hb-q", json!({"x": 2}), 3), ts(0))
            .unwrap()
            .job
            .job_id;

        // Never-claimed QUEUED job (attempt_count = 0): finish_attempt still returns an error.
        let never_claimed = store.finish_attempt(
            &id,
            1,
            AttemptOutcome::Succeeded,
            None,
            None,
            None,
            None,
            ts(1),
        );
        assert!(
            never_claimed.is_err(),
            "finish_attempt on never-claimed QUEUED job must error"
        );

        // Claim attempt 1, then recover back to QUEUED (attempt_count remains 1).
        let a1 = store.claim_next_job(ts(2)).unwrap().unwrap();
        assert_eq!(a1.attempt_count, 1);
        store.recover_interrupted_running_jobs(ts(3)).unwrap();
        assert_eq!(
            store.get_job(&id).unwrap().unwrap().status,
            JobStatus::Queued
        );

        // Stale result from attempt 1 arriving while job is QUEUED must be IgnoredLate (not Err)
        // and must not save any report or alter status (catches M7).
        let stale_report = sample_report(&a1, "report-stale-queued");
        let stale_while_queued = store
            .finish_attempt(
                &id,
                1,
                AttemptOutcome::Succeeded,
                None,
                None,
                Some("report-stale-queued".to_string()),
                Some(&stale_report),
                ts(4),
            )
            .unwrap();
        assert_eq!(stale_while_queued, FinishOutcome::IgnoredLate);
        assert_eq!(
            store.get_job(&id).unwrap().unwrap().status,
            JobStatus::Queued
        );
        assert!(store.load_report("report-stale-queued").unwrap().is_none());

        // Stale heartbeat while QUEUED returns false.
        assert!(!store.heartbeat_job(&id, 1, ts(5)).unwrap());
        assert_eq!(store.get_job(&id).unwrap().unwrap().last_heartbeat_at, None);

        // Claim attempt 2 (RUNNING, last_heartbeat_at = ts(6)).
        let a2 = store.claim_next_job(ts(6)).unwrap().unwrap();
        assert_eq!(a2.attempt_count, 2);
        assert_eq!(a2.last_heartbeat_at, Some(ts(6)));

        // Heartbeat from stale attempt 1 must return false and not change last_heartbeat_at (catches M2).
        assert!(!store.heartbeat_job(&id, 1, ts(50)).unwrap());
        assert_eq!(
            store.get_job(&id).unwrap().unwrap().last_heartbeat_at,
            Some(ts(6))
        );
        assert!(!store.heartbeat_job(&id, 0, ts(51)).unwrap());
        assert!(!store.heartbeat_job(&id, 3, ts(52)).unwrap());
        assert_eq!(
            store.get_job(&id).unwrap().unwrap().last_heartbeat_at,
            Some(ts(6))
        );

        // Heartbeat from current attempt 2 succeeds.
        assert!(store.heartbeat_job(&id, 2, ts(55)).unwrap());
        assert_eq!(
            store.get_job(&id).unwrap().unwrap().last_heartbeat_at,
            Some(ts(55))
        );

        // Transient failure on attempt 2 requeues (attempt_count = 2, QUEUED).
        assert_eq!(
            store
                .finish_attempt(
                    &id,
                    2,
                    AttemptOutcome::FailedTransient,
                    Some(ErrorClass::Transient),
                    Some("transient".to_string()),
                    None,
                    None,
                    ts(56),
                )
                .unwrap(),
            FinishOutcome::Recorded
        );
        // Late result from attempt 1 or 2 while back in QUEUED is ignored, not error.
        assert_eq!(
            store
                .finish_attempt(
                    &id,
                    1,
                    AttemptOutcome::FailedPermanent,
                    Some(ErrorClass::Permanent),
                    Some("late-err".to_string()),
                    None,
                    None,
                    ts(57),
                )
                .unwrap(),
            FinishOutcome::IgnoredLate
        );
        assert_eq!(
            store
                .finish_attempt(
                    &id,
                    2,
                    AttemptOutcome::Succeeded,
                    None,
                    None,
                    None,
                    None,
                    ts(58),
                )
                .unwrap(),
            FinishOutcome::IgnoredLate
        );
        assert_eq!(
            store.get_job(&id).unwrap().unwrap().status,
            JobStatus::Queued
        );
    }

    #[test]
    fn p15_all_corruption_kinds_quarantined_and_other_columns_preserved_byte_for_byte() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();

        // 1. Corrupt QUEUED: unknown job_type.
        let bad_type = store
            .submit_job(&new_job("bad-type", json!({"kind": "type"}), 2), ts(0))
            .unwrap()
            .job
            .job_id;
        store
            .conn
            .execute(
                "UPDATE jobs SET job_type = 'unknown_future_job' WHERE job_id = ?1",
                params![bad_type.as_str()],
            )
            .unwrap();

        // 2. Corrupt RUNNING: invalid scope_json, with an open attempt row (catches M8 & M9).
        let bad_scope_running = store
            .submit_job(
                &new_job("bad-scope-run", json!({"kind": "scope"}), 2),
                ts(1),
            )
            .unwrap()
            .job
            .job_id;
        store.claim_job(&bad_scope_running, ts(2)).unwrap().unwrap();
        store
            .conn
            .execute(
                "UPDATE jobs SET scope_json = '{not-valid-json' WHERE job_id = ?1",
                params![bad_scope_running.as_str()],
            )
            .unwrap();

        // 3. Corrupt QUEUED: invalid timestamp.
        let bad_ts = store
            .submit_job(&new_job("bad-ts", json!({"kind": "ts"}), 2), ts(3))
            .unwrap()
            .job
            .job_id;
        store
            .conn
            .execute(
                "UPDATE jobs SET created_at = 'not-a-utc-timestamp' WHERE job_id = ?1",
                params![bad_ts.as_str()],
            )
            .unwrap();

        // 4. Corrupt QUEUED: wrong column type (TEXT in integer timeout_seconds).
        let bad_col_type = store
            .submit_job(&new_job("bad-col-type", json!({"kind": "col"}), 2), ts(4))
            .unwrap()
            .job
            .job_id;
        store
            .conn
            .execute(
                "UPDATE jobs SET timeout_seconds = 'sixty' WHERE job_id = ?1",
                params![bad_col_type.as_str()],
            )
            .unwrap();

        // 5. Corrupt QUEUED: exhausted attempt_count >= max_attempts (catches M14).
        let bad_attempts = store
            .submit_job(
                &new_job("bad-attempts", json!({"kind": "exhausted"}), 2),
                ts(5),
            )
            .unwrap()
            .job
            .job_id;
        store
            .conn
            .execute(
                "UPDATE jobs SET attempt_count = 2 WHERE job_id = ?1",
                params![bad_attempts.as_str()],
            )
            .unwrap();

        // 6. Corrupt QUEUED: job_id is NULL (must be addressed by rowid).
        store
            .conn
            .execute(
                "INSERT INTO jobs
                 (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
                  idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
                  max_attempts, attempt_count, cancel_requested, status)
                 VALUES (NULL, 'verify_reproducibility', 'job-contract-v2', '{}', 0, '[]',
                         'null-id-key', '00', '{\"k\":1}', '2026-12-20T00:00:00Z', 60, 1, 0, 1,
                         'QUEUED')",
                [],
            )
            .unwrap();
        let null_rowid: i64 = store
            .conn
            .query_row(
                "SELECT rowid FROM jobs WHERE idempotency_key = 'null-id-key'",
                [],
                |r| r.get(0),
            )
            .unwrap();

        // Healthy QUEUED job that must still be claimable.
        let healthy = store
            .submit_job(&new_job("healthy-job", json!({"ok": true}), 2), ts(6))
            .unwrap()
            .job
            .job_id;

        // Snapshot all 19 non-transition columns of every corrupt row BEFORE quarantine.
        let snapshot_row = |conn: &Connection, rowid: i64| -> Vec<rusqlite::types::Value> {
            conn.query_row(
                "SELECT job_id, job_type, contract_version, scope_json, priority, input_refs_json,
                        idempotency_key, payload_hash_sha256, payload_json, created_at,
                        scheduled_at, started_at, deadline, timeout_seconds, max_attempts,
                        attempt_count, last_heartbeat_at, result_ref, team_id
                 FROM jobs WHERE rowid = ?1",
                params![rowid],
                |r| {
                    let mut vals = Vec::with_capacity(19);
                    for i in 0..19 {
                        vals.push(rusqlite::types::Value::from(r.get_ref(i)?));
                    }
                    Ok(vals)
                },
            )
            .unwrap()
        };

        let mut corrupt_rowids = vec![null_rowid];
        for id in [
            &bad_type,
            &bad_scope_running,
            &bad_ts,
            &bad_col_type,
            &bad_attempts,
        ] {
            let rid: i64 = store
                .conn
                .query_row(
                    "SELECT rowid FROM jobs WHERE job_id = ?1",
                    params![id.as_str()],
                    |r| r.get(0),
                )
                .unwrap();
            corrupt_rowids.push(rid);
        }
        let before: Vec<(i64, Vec<rusqlite::types::Value>)> = corrupt_rowids
            .iter()
            .map(|&rid| (rid, snapshot_row(&store.conn, rid)))
            .collect();

        let marked = store.quarantine_unreadable_active_jobs(ts(10)).unwrap();
        assert_eq!(
            marked.len(),
            6,
            "all 6 corrupt rows must be marked: {marked:?}"
        );
        assert!(marked.iter().any(|(_, st, _)| st == "RUNNING"));
        assert!(marked.iter().any(|(id, _, _)| id.contains("NULL")));

        // Calling again is idempotent (no newly marked rows).
        assert!(store
            .quarantine_unreadable_active_jobs(ts(11))
            .unwrap()
            .is_empty());

        for (rid, before_vals) in before {
            let after_vals = snapshot_row(&store.conn, rid);
            assert_eq!(
                before_vals, after_vals,
                "other columns of rowid {rid} must stay identical byte-for-byte"
            );
            let (status, error_class, error_message, finished_at, cancel_req): (
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                i64,
            ) = store
                .conn
                .query_row(
                    "SELECT status, error_class, error_message, finished_at, cancel_requested
                     FROM jobs WHERE rowid = ?1",
                    params![rid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .unwrap();
            assert_eq!(status, "FAILED");
            assert_eq!(error_class.as_deref(), Some("PERMANENT"));
            assert!(
                error_message
                    .as_deref()
                    .unwrap_or("")
                    .starts_with("unreadable_job_row: "),
                "unexpected error_message: {error_message:?}"
            );
            assert_eq!(finished_at.as_deref(), Some(utc_to_text(&ts(10)).as_str()));
            assert_eq!(cancel_req, 0);
        }

        // Open attempt of corrupt RUNNING row must be closed as FAILED_PERMANENT (catches M9).
        let attempts = store.load_job_attempts(&bad_scope_running).unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].outcome, Some(AttemptOutcome::FailedPermanent));
        assert_eq!(attempts[0].error_class, Some(ErrorClass::Permanent));
        assert_eq!(attempts[0].finished_at, Some(ts(10)));
        assert!(attempts[0]
            .error_message
            .as_deref()
            .unwrap_or("")
            .starts_with("unreadable_job_row: "));

        // Healthy job is still claimable.
        let claimed = store.claim_next_job(ts(12)).unwrap().unwrap();
        assert_eq!(claimed.job_id, healthy);

        // `list_jobs` MUST still fail on corrupt rows (even after they are marked FAILED).
        assert!(
            store.list_jobs().is_err(),
            "list_jobs must still fail when corrupt rows exist"
        );
    }

    #[test]
    fn p15_claim_reap_and_recover_each_handle_corrupt_running_and_queued_rows() {
        // Test claim_next_job, reap_stale_jobs, and recover_interrupted_running_jobs directly
        // without calling quarantine_unreadable_active_jobs first (catches M3, M4, M8).
        for mode in ["claim", "reap", "recover"] {
            let mut store = SqliteMarketStore::open_in_memory().unwrap();
            let bad_run = store
                .submit_job(&new_job("bad-run", json!({"m": mode}), 2), ts(0))
                .unwrap()
                .job
                .job_id;
            store.claim_job(&bad_run, ts(1)).unwrap().unwrap();
            store
                .conn
                .execute(
                    "UPDATE jobs SET scope_json = 'not-json' WHERE job_id = ?1",
                    params![bad_run.as_str()],
                )
                .unwrap();

            let bad_q = store
                .submit_job(&new_job("bad-q", json!({"m": mode}), 1), ts(2))
                .unwrap()
                .job
                .job_id;
            store
                .conn
                .execute(
                    "UPDATE jobs SET attempt_count = 1 WHERE job_id = ?1",
                    params![bad_q.as_str()],
                )
                .unwrap();

            let good_q = store
                .submit_job(&new_job("good-q", json!({"m": mode}), 2), ts(3))
                .unwrap()
                .job
                .job_id;

            match mode {
                "claim" => {
                    let c = store.claim_next_job(ts(4)).unwrap().unwrap();
                    assert_eq!(c.job_id, good_q);
                }
                "reap" => {
                    let r = store.reap_stale_jobs(ts(4)).unwrap();
                    assert!(r.is_empty());
                }
                "recover" => {
                    let good_run = store
                        .submit_job(&new_job("good-run", json!({"m": mode}), 2), ts(3))
                        .unwrap()
                        .job
                        .job_id;
                    store.claim_job(&good_run, ts(4)).unwrap().unwrap();
                    let n = store.recover_interrupted_running_jobs(ts(5)).unwrap();
                    assert_eq!(n, 1);
                    assert_eq!(
                        store.get_job(&good_run).unwrap().unwrap().status,
                        JobStatus::Queued
                    );
                }
                _ => unreachable!(),
            }

            for bad_id in [&bad_run, &bad_q] {
                let status: String = store
                    .conn
                    .query_row(
                        "SELECT status FROM jobs WHERE job_id = ?1",
                        params![bad_id.as_str()],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(status, "FAILED", "mode={mode} bad_id={bad_id}");
            }
            let att = store.load_job_attempts(&bad_run).unwrap();
            assert_eq!(att[0].outcome, Some(AttemptOutcome::FailedPermanent));
        }
    }

    #[test]
    fn cancel_queued_jobs_with_key_prefix_is_case_sensitive_and_ignores_corrupt_terminal_rows() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let cli_lower = store
            .submit_job(&new_job("cli-one", json!({"a": 1}), 1), ts(0))
            .unwrap()
            .job
            .job_id;
        let cli_upper = store
            .submit_job(&new_job("CLI-upper", json!({"a": 2}), 1), ts(1))
            .unwrap()
            .job
            .job_id;
        let user_job = store
            .submit_job(&new_job("operator-key", json!({"a": 3}), 1), ts(2))
            .unwrap()
            .job
            .job_id;
        // Corrupt terminal SUCCEEDED row must not break cancel_queued_jobs_with_key_prefix.
        store
            .conn
            .execute(
                "INSERT INTO jobs
                 (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
                  idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
                  max_attempts, attempt_count, cancel_requested, status)
                 VALUES ('job-bad-term', 'future_type', 'job-contract-v2', '{bad', 0, '[]',
                         'cli-terminal', '00', '{}', 'bad-ts', 60, 1, 1, 0, 'SUCCEEDED')",
                [],
            )
            .unwrap();

        let cancelled = store
            .cancel_queued_jobs_with_key_prefix("cli-", ts(5))
            .unwrap();
        assert_eq!(cancelled, 1);
        assert_eq!(
            store.get_job(&cli_lower).unwrap().unwrap().status,
            JobStatus::Cancelled
        );
        assert_eq!(
            store.get_job(&cli_upper).unwrap().unwrap().status,
            JobStatus::Queued,
            "prefix matching must be case-sensitive (not SQLite LIKE)"
        );
        assert_eq!(
            store.get_job(&user_job).unwrap().unwrap().status,
            JobStatus::Queued
        );
    }

    #[test]
    fn quarantine_propagates_genuine_sqlite_lock_errors() {
        let dir = std::env::temp_dir().join(format!(
            "aiges-p0b13-lock-err-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("locked.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        store
            .conn
            .busy_timeout(std::time::Duration::from_millis(0))
            .unwrap();

        let blocker = Connection::open(&db).unwrap();
        blocker.execute_batch("BEGIN EXCLUSIVE;").unwrap();

        let err = store.quarantine_unreadable_active_jobs(ts(1)).unwrap_err();
        assert!(
            matches!(err, DomainError::StorageError(_)),
            "expected StorageError on locked DB, got {err:?}"
        );

        blocker.execute_batch("ROLLBACK;").unwrap();
        drop(blocker);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P0B-13-A1: `job_id` itself may hold bytes that are not UTF-8. The row must be marked
    /// `FAILED` like any other unreadable row, not panic and stop the daemon on every start.
    #[test]
    fn job_id_with_invalid_utf8_is_quarantined_without_panic() {
        type Entry = fn(&mut SqliteMarketStore) -> DomainResult<()>;
        let entries: [(&str, Entry); 3] = [
            ("claim", |s| s.claim_next_job(ts(5)).map(|_| ())),
            ("reap", |s| s.reap_stale_jobs(ts(5)).map(|_| ())),
            ("recover", |s| {
                s.recover_interrupted_running_jobs(ts(5)).map(|_| ())
            }),
        ];
        for status in ["QUEUED", "RUNNING"] {
            for (entry, call) in entries {
                let mut store = SqliteMarketStore::open_in_memory().unwrap();
                let bad = store
                    .submit_job(&new_job("bad-id", json!({"x": 1}), 2), ts(0))
                    .unwrap()
                    .job
                    .job_id;
                let good = store
                    .submit_job(&new_job("good-id", json!({"x": 2}), 2), ts(1))
                    .unwrap()
                    .job
                    .job_id;
                if status == "RUNNING" {
                    store.claim_job(&bad, ts(2)).unwrap().unwrap();
                }
                store
                    .conn
                    .execute_batch(
                        "PRAGMA foreign_keys = OFF;
                         UPDATE job_attempts SET job_id = CAST(x'6a6f62ff' AS TEXT);
                         UPDATE jobs SET job_id = CAST(x'6a6f62ff' AS TEXT)
                         WHERE idempotency_key = 'bad-id';
                         PRAGMA foreign_keys = ON;",
                    )
                    .unwrap();

                call(&mut store).unwrap_or_else(|e| panic!("{status}/{entry}: {e}"));

                let (row_status, message, id_hex): (String, String, String) = store
                    .conn
                    .query_row(
                        "SELECT status, error_message, hex(job_id) FROM jobs
                         WHERE idempotency_key = 'bad-id'",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .unwrap();
                assert_eq!(row_status, "FAILED", "{status}/{entry}");
                assert!(
                    message.starts_with("unreadable_job_row: "),
                    "{status}/{entry}: {message}"
                );
                assert_eq!(id_hex, "6A6F62FF", "job_id bytes must stay untouched");
                let open_attempts: i64 = store
                    .conn
                    .query_row(
                        "SELECT COUNT(*) FROM job_attempts
                         WHERE finished_at IS NULL AND job_id = CAST(x'6a6f62ff' AS TEXT)",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(open_attempts, 0, "{status}/{entry}");
                if entry != "claim" {
                    let next = store.claim_next_job(ts(6)).unwrap().unwrap();
                    assert_eq!(next.job_id, good, "{status}/{entry}");
                }
            }
        }
    }

    /// Quarantine closes only the open attempt: the outcome of an earlier attempt is history and
    /// must survive, and the stored message must carry the reason, not only its prefix.
    #[test]
    fn quarantine_keeps_closed_attempts_and_stores_the_reason() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let id = store
            .submit_job(&new_job("two-attempts", json!({"x": 1}), 3), ts(0))
            .unwrap()
            .job
            .job_id;
        store.claim_next_job(ts(1)).unwrap().unwrap();
        store.recover_interrupted_running_jobs(ts(2)).unwrap();
        store.claim_next_job(ts(3)).unwrap().unwrap();
        let before = store.load_job_attempts(&id).unwrap();
        store
            .conn
            .execute("UPDATE jobs SET job_type = 'future_type'", [])
            .unwrap();

        assert_eq!(
            store
                .quarantine_unreadable_active_jobs(ts(4))
                .unwrap()
                .len(),
            1
        );
        let after = store.load_job_attempts(&id).unwrap();
        assert_eq!(after.len(), 2);
        assert_eq!(after[0], before[0], "closed attempt 1 must not change");
        assert_eq!(after[1].outcome, Some(AttemptOutcome::FailedPermanent));
        let message: String = store
            .conn
            .query_row("SELECT error_message FROM jobs", [], |r| r.get(0))
            .unwrap();
        assert!(message.contains("future_type"), "{message}");
    }
}
