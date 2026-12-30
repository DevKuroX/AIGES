//! Option B general append-only strategy storage (K-56, P0B-16, migration `0016`,
//! `FR-RESEARCH-22`, `FR-RESEARCH-23`, `SP-03`, `ADR-031`, `ADR-037`).
//!
//! Replaces Option A (`job_reports` persistence) completely. All strategy state lives in the
//! 8 append-only tables (`strategy_trials`, `strategy_runs`, `strategy_run_outcomes`,
//! `strategy_decisions`, `strategy_account_decisions`, `strategy_exit_events`,
//! `strategy_exit_event_journal`, `strategy_exit_event_failures`).
//! Never writes to `evaluated_research_records`, `research_decision_records`, `exit_events`,
//! `exit_event_journal`, or `saksi_evidence_ledger`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use aiges_domain::{
    canonical_json_string, compute_ewmac_decisions_digest, decimal_from_canonical_text,
    decimal_to_canonical_text, utc_from_text, utc_to_text, validate_exit_event, AttemptOutcome,
    AuditedValue, BarPriceBasis, DataOriginClass, DataQuality, Decimal, DomainError, DomainResult,
    ErrorClass, EwmacAccountDecisionRecord, EwmacDataPurpose, EwmacDecisionKind,
    EwmacDecisionRecord, EwmacReportCounts, ExitEvent, ExitEventDisposition,
    ExitEventFailureRecord, ExitEventRejection, ExitEventSequenceState, JobId, JobStatus, JobType,
    ListingId, PositionState, PreregisteredForwardOriginProof, RealForwardAuditInput,
    RealProvenanceAuditInput, ReportContract, RiskDecision, StrategyOriginProof, SwapMode,
    SyntheticOriginProof, SyntheticProvenanceAuditInput, VolumeKind, DECISION_ROLE_FORWARD,
    DECISION_ROLE_PRE_ACTIVATION_REPLAY, REASON_MIXED_OR_INVALID_REAL_ORIGIN,
    REASON_NON_SYNTHETIC_INPUT, SWAP_ZERO_EXPLORATORY_LABEL,
};
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};

use crate::exit_events::ExitEventJournalEntry;
use crate::jobs::{
    complete_job_attempt_in_tx, load_job_for_tx, reject_legacy_option_a_report, FinishOutcome,
};
use crate::{opt_ts, parse_opt_ts, parse_ts, SqliteMarketStore, StoredDerivedDailyBar};

/// Opens an existing database read-only for `validate-signals` (`P0B-07`). Unlike
/// `open_existing_read_only`, this accepts a schema older than the latest binary migrations as
/// long as the strategy/data tables required by the validator exist (minimum migration 16,
/// `strategy_storage`); databases missing those tables are rejected fail-closed. The file is
/// never modified (SQLite may leave `-wal`/`-shm` beside it).
impl SqliteMarketStore {
    pub fn open_existing_read_only_for_validation(path: &Path) -> DomainResult<SqliteMarketStore> {
        if !path.is_file() {
            return Err(DomainError::StorageError(format!(
                "database '{}' does not exist",
                path.display()
            )));
        }
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(storage_err)?;
        conn.busy_timeout(std::time::Duration::from_millis(5_000))
            .map_err(storage_err)?;
        conn.execute_batch("BEGIN").map_err(storage_err)?;
        let has_table = |name: &str| -> DomainResult<bool> {
            let mut stmt = conn
                .prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1")
                .map_err(storage_err)?;
            stmt.query_row(params![name], |_| Ok(()))
                .optional()
                .map(|v| v.is_some())
                .map_err(storage_err)
        };
        for table in [
            "schema_migrations",
            "strategy_decisions",
            "strategy_runs",
            "strategy_trials",
            "jobs",
            "intraday_bars",
            "derived_daily_bars",
            "derived_daily_bar_inputs",
            "raw_artifacts",
            "raw_payload_pages",
        ] {
            if !has_table(table)? {
                return Err(DomainError::StorageError(format!(
                "cannot read database '{}': missing required table '{table}' (schema older than migration 16 or not an AIGES database)",
                path.display()
            )));
            }
        }
        let version: Option<i64> = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .map_err(storage_err)?;
        if version.unwrap_or(0) < 16 {
            return Err(DomainError::StorageError(format!(
                "cannot read database '{}': schema version {} is older than required minimum 16",
                path.display(),
                version.unwrap_or(0)
            )));
        }
        let data_dir = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        };
        Ok(SqliteMarketStore {
            conn,
            data_dir: Some(data_dir),
            h1_read_queries: std::cell::Cell::new(0),
            pending_strategy_commits: BTreeMap::new(),
        })
    }
}

fn storage_err(e: impl std::fmt::Display) -> DomainError {
    DomainError::StorageError(e.to_string())
}

type ProvenanceMetadataRows = (
    Vec<(String, String, Option<DataOriginClass>)>,
    Vec<(i64, Option<DataOriginClass>)>,
);

type StrategyRunCoreCols = (
    String,
    String,
    String,
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
);

type StrategyRunRangeCols = (Option<String>, String, String, String, String);

type StrategyRunOutcomeCols = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
);

type StrategyRunJoinRow = (
    StrategyRunCoreCols,
    StrategyRunRangeCols,
    StrategyRunOutcomeCols,
);

fn canonical_sha256_of_serializable<T: serde::Serialize>(
    value: &T,
) -> DomainResult<(String, String)> {
    let val = serde_json::to_value(value)
        .map_err(|e| DomainError::ValidationError(format!("serialization failed: {e}")))?;
    let json = canonical_json_string(&val)?;
    let hash = hex::encode(Sha256::digest(json.as_bytes()));
    Ok((json, hash))
}

fn audited_dec_cols(
    v: &AuditedValue<Decimal>,
) -> DomainResult<(Option<String>, &'static str, Option<String>)> {
    v.validate()?;
    let val_txt = v.value.as_ref().map(decimal_to_canonical_text);
    Ok((val_txt, v.status.as_str(), v.reason.clone()))
}

/// One `intraday_bars` row joined with its `raw_artifacts.origin_class` (`Bab 4.1`, `M2`, `M33`, `A9`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIntradayBarWithOrigin {
    pub observation_id: i64,
    pub corrects: Option<i64>,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub data_quality: DataQuality,
    pub received_at: DateTime<Utc>,
    pub available_at: Option<DateTime<Utc>>,
    pub raw_run_id: String,
    pub raw_artifact_id: String,
    pub origin_class: Option<DataOriginClass>,
}

/// In-memory H1 cache loaded ONCE per strategy run (`P0B-06-A9`), providing exact `K-27`
/// point-in-time `as_of` filtering and `observation_id` lookup without re-querying SQLite.
#[derive(Debug, Clone)]
pub struct IntradayH1RunCache {
    listing_id: ListingId,
    by_observation_id: BTreeMap<i64, StoredIntradayBarWithOrigin>,
    /// Keyed by `(period_start, price_basis.as_str())` so iteration order matches SQLite
    /// `ORDER BY b.period_start ASC, b.price_basis ASC`. Each `Vec` is ordered by
    /// `observation_id ASC`.
    by_slot: BTreeMap<(DateTime<Utc>, String), Vec<StoredIntradayBarWithOrigin>>,
}

impl IntradayH1RunCache {
    pub fn listing_id(&self) -> &ListingId {
        &self.listing_id
    }

    pub fn len(&self) -> usize {
        self.by_observation_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_observation_id.is_empty()
    }

    pub fn get_by_observation_id(&self, obs_id: i64) -> Option<&StoredIntradayBarWithOrigin> {
        self.by_observation_id.get(&obs_id)
    }

    pub fn all_observation_ids(&self) -> Vec<i64> {
        self.by_observation_id.keys().copied().collect()
    }

    /// Exact in-memory equivalent of `SqliteMarketStore::load_intraday_bars_as_of_with_origin`
    /// (`K-27`, `P0A-24` Bab 4.3, `P0B-06-A9`): for each `(period_start, price_basis)` slot,
    /// selects the row with maximum `observation_id` satisfying:
    /// - `period_end <= as_of`
    /// - `available_at IS NULL OR available_at <= as_of`
    /// - `corrects IS NULL OR received_at <= as_of`
    ///
    /// Returned in `(period_start ASC, price_basis ASC)` order.
    pub fn bars_as_of(&self, as_of: DateTime<Utc>) -> Vec<&StoredIntradayBarWithOrigin> {
        let mut out = Vec::new();
        for versions in self.by_slot.values() {
            if let Some(best) = versions.iter().rev().find(|v| {
                v.period_end <= as_of
                    && v.available_at.is_none_or(|a| a <= as_of)
                    && (v.corrects.is_none() || v.received_at <= as_of)
            }) {
                out.push(best);
            }
        }
        out
    }
}

type IntradayOriginRow = (
    (i64, Option<i64>, String, String, String),
    (Option<String>, Option<String>, Option<String>, String),
    (
        String,
        String,
        Option<String>,
        String,
        String,
        Option<String>,
    ),
);

fn map_intraday_with_origin(r: &rusqlite::Row<'_>) -> rusqlite::Result<IntradayOriginRow> {
    Ok((
        (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?),
        (r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?),
        (
            r.get(9)?,
            r.get(10)?,
            r.get(11)?,
            r.get(12)?,
            r.get(13)?,
            r.get(14)?,
        ),
    ))
}

fn decode_intraday_with_origin(
    raw: IntradayOriginRow,
) -> DomainResult<StoredIntradayBarWithOrigin> {
    let (
        (obs_id, corrects, ps_s, pe_s, basis_s),
        (o_s, h_s, l_s, c_s),
        (dq_s, rec_s, av_s, run_id, art_id, orig_s),
    ) = raw;
    let price_basis = BarPriceBasis::parse(&basis_s).ok_or_else(|| {
        DomainError::StorageError(format!("unknown price_basis '{basis_s}' on obs {obs_id}"))
    })?;
    let data_quality = DataQuality::parse(&dq_s).ok_or_else(|| {
        DomainError::StorageError(format!("unknown data_quality '{dq_s}' on obs {obs_id}"))
    })?;
    Ok(StoredIntradayBarWithOrigin {
        observation_id: obs_id,
        corrects,
        period_start: parse_ts(&ps_s)?,
        period_end: parse_ts(&pe_s)?,
        price_basis,
        open: o_s
            .as_deref()
            .map(decimal_from_canonical_text)
            .transpose()?,
        high: h_s
            .as_deref()
            .map(decimal_from_canonical_text)
            .transpose()?,
        low: l_s
            .as_deref()
            .map(decimal_from_canonical_text)
            .transpose()?,
        close: decimal_from_canonical_text(&c_s)?,
        data_quality,
        received_at: parse_ts(&rec_s)?,
        available_at: parse_opt_ts(av_s)?,
        raw_run_id: run_id,
        raw_artifact_id: art_id,
        origin_class: orig_s.as_deref().and_then(DataOriginClass::parse),
    })
}

/// Authoritative single-calendar check for one `(strategy_id, instrument)` inside a DB (`M23`, `K-46`).
pub fn validate_single_calendar_sha(
    strategy_id: &str,
    instrument: &str,
    existing_sha: &str,
    requested_sha: &str,
) -> DomainResult<()> {
    if existing_sha != requested_sha {
        return Err(DomainError::ValidationError(format!(
            "calendar conflict for ({strategy_id}, {instrument}): existing calendar_sha256={existing_sha}, got {requested_sha} (M23, K-46)"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Option B general strategy storage contracts (`P0B-16`, `K-56`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewStrategyTrial {
    pub trial_hash_sha256: String,
    pub strategy_id: String,
    pub strategy_version: String,
    pub identity_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStrategyTrial {
    pub trial_hash_sha256: String,
    pub strategy_id: String,
    pub strategy_version: String,
    pub identity_json: String,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewStrategyRun {
    pub run_id: String,
    pub trial_hash_sha256: String,
    pub job_id: JobId,
    pub attempt_number: u32,
    pub strategy_id: String,
    pub strategy_version: String,
    pub engine_version: String,
    pub instrument: String,
    pub data_origin: DataOriginClass,
    pub calendar_version: String,
    pub calendar_sha256: String,
    pub config_versions_json: String,
    pub range_start_utc: Option<DateTime<Utc>>,
    pub range_end_utc: DateTime<Utc>,
    pub warm_up_status: String,
    pub provenance_digest_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStrategyRunOutcome {
    pub run_id: String,
    pub status: String,
    pub reason: String,
    pub decisions_digest_sha256: Option<String>,
    pub new_decisions_count: usize,
    pub new_account_decisions_count: usize,
    pub counts_json: String,
    pub final_provenance_digest_sha256: Option<String>,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStrategyRun {
    pub run_id: String,
    pub trial_hash_sha256: String,
    pub job_id: JobId,
    pub attempt_number: u32,
    pub strategy_id: String,
    pub strategy_version: String,
    pub engine_version: String,
    pub instrument: String,
    pub data_origin: DataOriginClass,
    pub calendar_version: String,
    pub calendar_sha256: String,
    pub config_versions_json: String,
    pub range_start_utc: Option<DateTime<Utc>>,
    pub range_end_utc: DateTime<Utc>,
    pub warm_up_status: String,
    pub provenance_digest_sha256: String,
    pub started_at: DateTime<Utc>,
    /// `None` means the run was interrupted before finishing (no `UPDATE` ever performed).
    pub outcome: Option<StoredStrategyRunOutcome>,
}

/// Complete, validated batch of synthetic strategy outputs to commit atomically with
/// `jobs.status = 'SUCCEEDED'`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyRunCommit {
    pub run_id: String,
    pub strategy_id: String,
    pub instrument: String,
    pub calendar_sha256: String,
    pub trial_hash_sha256: String,
    pub data_origin: DataOriginClass,
    pub provenance_digest_sha256: String,
    pub decisions: Vec<EwmacDecisionRecord>,
    pub account_decisions: Vec<EwmacAccountDecisionRecord>,
    pub counts: EwmacReportCounts,
    pub decisions_digest_sha256: String,
    pub summary_reason: String,
    pub proof: SyntheticOriginProof,
}

/// Complete, validated batch of preregistered real forward-only strategy outputs (`P0B-05`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealForwardStrategyRunCommit {
    pub run_id: String,
    pub strategy_id: String,
    pub instrument: String,
    pub calendar_sha256: String,
    pub trial_hash_sha256: String,
    pub data_origin: DataOriginClass,
    pub provenance_digest_sha256: String,
    pub decisions: Vec<EwmacDecisionRecord>,
    pub account_decisions: Vec<EwmacAccountDecisionRecord>,
    pub counts: EwmacReportCounts,
    pub decisions_digest_sha256: String,
    pub summary_reason: String,
    pub proof: PreregisteredForwardOriginProof,
    /// Map `signal_id -> "pre_activation_replay" | "forward"`, persisted in `strategy_decisions.payload_json`
    /// without altering `EwmacDecisionRecord` (so `crates/research/` stays untouched).
    pub activation_roles: BTreeMap<String, String>,
}

/// Unified staged strategy commit stored in memory between `execute_job` and `finish_job_result`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum StagedStrategyCommit {
    Synthetic(StrategyRunCommit),
    RealForward(RealForwardStrategyRunCommit),
}

fn verify_real_db_metadata_against_proof_in_tx(
    tx: &Connection,
    proof: &PreregisteredForwardOriginProof,
) -> DomainResult<()> {
    let is_real = |raw: &str| {
        matches!(
            DataOriginClass::parse(raw),
            Some(DataOriginClass::ReconstructedHistorical | DataOriginClass::ForwardRecorded)
        )
    };
    let mut art_count = 0usize;
    {
        let mut stmt = tx
            .prepare("SELECT run_id, artifact_id, origin_class FROM raw_artifacts ORDER BY run_id, artifact_id")
            .map_err(storage_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(storage_err)?;
        for item in rows {
            let (run_id, art_id, orig_s) = item.map_err(storage_err)?;
            if !is_real(&orig_s) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_artifact ({run_id}, {art_id}) has origin '{orig_s}', expected reconstructed_historical or forward_recorded"
                )));
            }
            art_count += 1;
        }
    }
    if art_count == 0 {
        return Err(DomainError::ValidationError(format!(
            "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_artifacts table is empty"
        )));
    }
    if art_count != proof.verified_artifact_count() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_artifacts count changed or does not match proof ({art_count} != {})",
            proof.verified_artifact_count()
        )));
    }

    let mut page_count = 0usize;
    {
        let mut stmt = tx
            .prepare("SELECT page_id, origin_class FROM raw_payload_pages ORDER BY page_id")
            .map_err(storage_err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(storage_err)?;
        for item in rows {
            let (page_id, orig_s) = item.map_err(storage_err)?;
            if !is_real(&orig_s) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_payload_pages row {page_id} has origin '{orig_s}', expected reconstructed_historical or forward_recorded"
                )));
            }
            page_count += 1;
        }
    }
    if page_count != proof.verified_raw_page_count() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: raw_payload_pages count changed or does not match proof ({page_count} != {})",
            proof.verified_raw_page_count()
        )));
    }
    Ok(())
}

struct StrategyCommitView<'a> {
    run_id: &'a str,
    strategy_id: &'a str,
    instrument: &'a str,
    calendar_sha256: &'a str,
    trial_hash_sha256: &'a str,
    data_origin: DataOriginClass,
    provenance_digest_sha256: &'a str,
    decisions: &'a [EwmacDecisionRecord],
    account_decisions: &'a [EwmacAccountDecisionRecord],
    counts: &'a EwmacReportCounts,
    decisions_digest_sha256: &'a str,
    summary_reason: &'a str,
    activation_roles: Option<&'a BTreeMap<String, String>>,
}

fn verify_synthetic_db_metadata_against_proof_in_tx(
    tx: &Connection,
    proof: &SyntheticOriginProof,
) -> DomainResult<()> {
    let mut art_count = 0usize;
    {
        let mut stmt = tx
            .prepare("SELECT run_id, artifact_id, origin_class FROM raw_artifacts ORDER BY run_id, artifact_id")
            .map_err(storage_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(storage_err)?;
        for item in rows {
            let (run_id, art_id, orig_s) = item.map_err(storage_err)?;
            if DataOriginClass::parse(&orig_s) != Some(DataOriginClass::SyntheticFixture) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: raw_artifact ({run_id}, {art_id}) has origin '{orig_s}', expected synthetic_fixture"
                )));
            }
            art_count += 1;
        }
    }
    if art_count == 0 {
        return Err(DomainError::ValidationError(format!(
            "{REASON_NON_SYNTHETIC_INPUT}: raw_artifacts table is empty"
        )));
    }
    if art_count != proof.verified_artifact_count() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_NON_SYNTHETIC_INPUT}: raw_artifacts count changed or does not match proof ({art_count} != {})",
            proof.verified_artifact_count()
        )));
    }

    let mut page_count = 0usize;
    {
        let mut stmt = tx
            .prepare("SELECT page_id, origin_class FROM raw_payload_pages ORDER BY page_id")
            .map_err(storage_err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(storage_err)?;
        for item in rows {
            let (page_id, orig_s) = item.map_err(storage_err)?;
            if DataOriginClass::parse(&orig_s) != Some(DataOriginClass::SyntheticFixture) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: raw_payload_pages row {page_id} has origin '{orig_s}', expected synthetic_fixture"
                )));
            }
            page_count += 1;
        }
    }
    if page_count != proof.verified_raw_page_count() {
        return Err(DomainError::ValidationError(format!(
            "{REASON_NON_SYNTHETIC_INPUT}: raw_payload_pages count changed or does not match proof ({page_count} != {})",
            proof.verified_raw_page_count()
        )));
    }
    Ok(())
}

fn load_strategy_exit_state_in_tx(
    conn: &Connection,
    signal_id: &str,
) -> DomainResult<Option<ExitEventSequenceState>> {
    let decision: Option<String> = conn
        .query_row(
            "SELECT decision FROM strategy_decisions WHERE signal_id = ?1",
            params![signal_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_err)?;
    let Some(decision_str) = decision else {
        return Ok(None);
    };
    let last_applied_seq: Option<i64> = conn
        .query_row(
            "SELECT MAX(event_seq) FROM strategy_exit_events WHERE signal_id = ?1",
            params![signal_id],
            |r| r.get(0),
        )
        .map_err(storage_err)?;
    let position = if decision_str == EwmacDecisionKind::SignalCandidate.as_str() {
        PositionState::Open
    } else {
        PositionState::NeverOpened
    };
    Ok(Some(ExitEventSequenceState {
        last_applied_seq: last_applied_seq.map(|v| v as u64),
        position,
    }))
}

fn load_applied_strategy_exit_same_seq_in_tx(
    conn: &Connection,
    signal_id: &str,
    seq: u64,
) -> DomainResult<Option<ExitEvent>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT event_json FROM strategy_exit_events WHERE signal_id = ?1 AND event_seq = ?2",
            params![signal_id, seq as i64],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_err)?;
    raw.map(|text| {
        serde_json::from_str(&text)
            .map_err(|e| storage_err(format!("corrupt strategy_exit_events row: {e}")))
    })
    .transpose()
}

fn record_strategy_exit_event_in_tx(
    tx: &Connection,
    run_id: Option<&str>,
    event: &ExitEvent,
    received_at: DateTime<Utc>,
) -> DomainResult<crate::ExitEventRecordOutcome> {
    event.validate_shape().map_err(|e| {
        DomainError::ValidationError(format!(
            "strategy exit event rejected before recording: {e}"
        ))
    })?;
    let payload_hash = event.payload_hash_sha256()?;
    let event_json = serde_json::to_string(event).map_err(storage_err)?;
    let received_at_text = utc_to_text(&received_at);

    let disposition = match load_strategy_exit_state_in_tx(tx, &event.signal_id)? {
        None => ExitEventDisposition::Rejected(ExitEventRejection::UnknownSignal),
        Some(state) => {
            let applied_same_seq =
                load_applied_strategy_exit_same_seq_in_tx(tx, &event.signal_id, event.seq)?;
            let event_id_used: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM strategy_exit_events WHERE event_id = ?1)",
                    params![event.event_id],
                    |r| r.get(0),
                )
                .map_err(storage_err)?;
            if applied_same_seq.is_none() && event_id_used {
                ExitEventDisposition::Rejected(ExitEventRejection::EventIdConflict)
            } else {
                validate_exit_event(event, &state, applied_same_seq.as_ref(), received_at)
            }
        }
    };

    if disposition == ExitEventDisposition::Applied {
        tx.execute(
            "INSERT INTO strategy_exit_events
             (signal_id, event_seq, event_id, first_run_id, contract_version, issued_at,
              valid_until, reason, event_json, payload_hash_sha256, received_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                event.signal_id,
                event.seq as i64,
                event.event_id,
                run_id,
                event.contract_version,
                utc_to_text(&event.issued_at),
                utc_to_text(&event.valid_until),
                event.reason,
                event_json,
                payload_hash,
                received_at_text,
            ],
        )
        .map_err(storage_err)?;
    }

    let (rejection_reason, rejection_expected, rejection_actual) = match &disposition {
        ExitEventDisposition::Rejected(rejection) => match rejection {
            ExitEventRejection::Expired => (Some("expired"), None, None),
            ExitEventRejection::OutOfSequence { expected, actual } => (
                Some("out_of_sequence"),
                Some(*expected as i64),
                Some(*actual as i64),
            ),
            ExitEventRejection::SequenceConflict => (Some("sequence_conflict"), None, None),
            ExitEventRejection::UnknownSignal
            | ExitEventRejection::NotYetValid
            | ExitEventRejection::NoPosition
            | ExitEventRejection::EventIdConflict => (Some(rejection.as_str()), None, None),
        },
        _ => (None, None, None),
    };
    tx.execute(
        "INSERT INTO strategy_exit_event_journal
         (run_id, signal_id, event_id, event_seq, contract_version, event_json,
          payload_hash_sha256, disposition, rejection_reason, rejection_expected,
          rejection_actual, detail, received_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            run_id,
            event.signal_id,
            event.event_id,
            event.seq as i64,
            event.contract_version,
            event_json,
            payload_hash,
            disposition.as_str(),
            rejection_reason,
            rejection_expected,
            rejection_actual,
            disposition.detail(),
            received_at_text,
        ],
    )
    .map_err(storage_err)?;
    let journal_seq: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(journal_seq), 0) FROM strategy_exit_event_journal",
            [],
            |r| r.get(0),
        )
        .map_err(storage_err)?;
    Ok(crate::ExitEventRecordOutcome {
        disposition,
        journal_seq,
    })
}

pub(crate) fn record_failed_strategy_run_outcome_if_open_in_tx(
    tx: &Connection,
    job_id: &JobId,
    attempt_number: u32,
    reason: &str,
    now: DateTime<Utc>,
) -> DomainResult<()> {
    let run_id: Option<String> = tx
        .query_row(
            "SELECT r.run_id
             FROM strategy_runs AS r
             LEFT JOIN strategy_run_outcomes AS o ON o.run_id = r.run_id
             WHERE r.job_id = ?1 AND r.attempt_number = ?2 AND o.run_id IS NULL",
            params![job_id.as_str(), i64::from(attempt_number)],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_err)?;
    if let Some(run_id) = run_id {
        let trimmed = reason.trim();
        let effective_reason = if trimmed.is_empty() {
            "strategy run failed"
        } else {
            trimmed
        };
        tx.execute(
            "INSERT INTO strategy_run_outcomes
             (run_id, status, reason, decisions_digest_sha256, new_decisions_count,
              new_account_decisions_count, counts_json, final_provenance_digest_sha256, recorded_at)
             VALUES (?1, 'failed', ?2, NULL, 0, 0, '{}', NULL, ?3)",
            params![run_id, effective_reason, utc_to_text(&now)],
        )
        .map_err(storage_err)?;
    }
    Ok(())
}

fn parse_strategy_journal_disposition(
    disposition: &str,
    rejection_reason: Option<&str>,
    rejection_expected: Option<i64>,
    rejection_actual: Option<i64>,
) -> DomainResult<ExitEventDisposition> {
    let bad = |msg: String| storage_err(format!("corrupt strategy_exit_event_journal: {msg}"));
    let rejection = match rejection_reason {
        None => None,
        Some("expired") => Some(ExitEventRejection::Expired),
        Some("out_of_sequence") => match (rejection_expected, rejection_actual) {
            (Some(expected), Some(actual)) => Some(ExitEventRejection::OutOfSequence {
                expected: expected as u64,
                actual: actual as u64,
            }),
            _ => {
                return Err(bad(
                    "out_of_sequence row without expected/actual".to_string()
                ))
            }
        },
        Some("sequence_conflict") => Some(ExitEventRejection::SequenceConflict),
        Some("unknown_signal") => Some(ExitEventRejection::UnknownSignal),
        Some("not_yet_valid") => Some(ExitEventRejection::NotYetValid),
        Some("no_position") => Some(ExitEventRejection::NoPosition),
        Some("event_id_conflict") => Some(ExitEventRejection::EventIdConflict),
        Some(other) => return Err(bad(format!("rejection_reason '{other}'"))),
    };
    Ok(match disposition {
        "applied" => ExitEventDisposition::Applied,
        "ignored_duplicate" => ExitEventDisposition::IgnoredDuplicate,
        "not_applicable_position_closed" => ExitEventDisposition::NotApplicablePositionClosed,
        "rejected" => ExitEventDisposition::Rejected(
            rejection.ok_or_else(|| bad("rejected row without rejection_reason".to_string()))?,
        ),
        other => return Err(bad(format!("disposition '{other}'"))),
    })
}

impl SqliteMarketStore {
    /// Stages an in-memory [`StrategyRunCommit`] for `(job_id, attempt_number)` so `finish_job_result`
    /// commits it atomically with `jobs.status = 'SUCCEEDED'` without altering `JobRunOutput`.
    pub fn stage_strategy_commit(
        &mut self,
        job_id: JobId,
        attempt_number: u32,
        commit: StrategyRunCommit,
    ) {
        self.pending_strategy_commits.insert(
            (job_id, attempt_number),
            StagedStrategyCommit::Synthetic(commit),
        );
    }

    pub fn stage_real_forward_strategy_commit(
        &mut self,
        job_id: JobId,
        attempt_number: u32,
        commit: RealForwardStrategyRunCommit,
    ) {
        self.pending_strategy_commits.insert(
            (job_id, attempt_number),
            StagedStrategyCommit::RealForward(commit),
        );
    }

    pub fn take_staged_strategy_commit(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
    ) -> Option<StrategyRunCommit> {
        match self
            .pending_strategy_commits
            .remove(&(job_id.clone(), attempt_number))
        {
            Some(StagedStrategyCommit::Synthetic(c)) => Some(c),
            Some(other) => {
                self.pending_strategy_commits
                    .insert((job_id.clone(), attempt_number), other);
                None
            }
            None => None,
        }
    }

    pub fn take_staged_strategy_commit_any(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
    ) -> Option<StagedStrategyCommit> {
        self.pending_strategy_commits
            .remove(&(job_id.clone(), attempt_number))
    }

    pub fn clear_staged_strategy_commit(&mut self, job_id: &JobId, attempt_number: u32) {
        self.pending_strategy_commits
            .remove(&(job_id.clone(), attempt_number));
    }

    /// Loads ALL H1 bar versions for `listing_id` in ONE SQL query, joined with
    /// `raw_artifacts.origin_class`, for in-memory `K-27` `as_of` filtering (`P0B-06-A9`).
    pub fn load_intraday_h1_run_cache(
        &self,
        listing_id: &ListingId,
    ) -> DomainResult<IntradayH1RunCache> {
        self.record_h1_read_query();
        let mut stmt = self
            .conn
            .prepare(
                "SELECT b.observation_id, b.corrects, b.period_start, b.period_end, b.price_basis,
                        b.open, b.high, b.low, b.close, b.data_quality, b.received_at, b.available_at,
                        b.raw_run_id, b.raw_artifact_id, a.origin_class
                 FROM intraday_bars AS b
                 LEFT JOIN raw_artifacts AS a
                   ON b.raw_run_id = a.run_id AND b.raw_artifact_id = a.artifact_id
                 WHERE b.listing_id = ?1 AND b.timeframe = 'H1'
                 ORDER BY b.observation_id ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![listing_id.as_str()], map_intraday_with_origin)
            .map_err(storage_err)?;

        let mut by_observation_id = BTreeMap::new();
        let mut by_slot: BTreeMap<(DateTime<Utc>, String), Vec<StoredIntradayBarWithOrigin>> =
            BTreeMap::new();
        for item in rows {
            let raw = item.map_err(storage_err)?;
            let decoded = decode_intraday_with_origin(raw)?;
            by_slot
                .entry((
                    decoded.period_start,
                    decoded.price_basis.as_str().to_string(),
                ))
                .or_default()
                .push(decoded.clone());
            by_observation_id.insert(decoded.observation_id, decoded);
        }
        Ok(IntradayH1RunCache {
            listing_id: listing_id.clone(),
            by_observation_id,
            by_slot,
        })
    }

    /// Loads exact H1 observations by `observation_id` joined with `raw_artifacts.origin_class`.
    pub fn load_intraday_bars_by_observation_ids(
        &self,
        obs_ids: &[i64],
    ) -> DomainResult<BTreeMap<i64, StoredIntradayBarWithOrigin>> {
        let unique: Vec<i64> = obs_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut out = BTreeMap::new();
        for chunk in unique.chunks(500) {
            self.record_h1_read_query();
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT b.observation_id, b.corrects, b.period_start, b.period_end, b.price_basis,
                        b.open, b.high, b.low, b.close, b.data_quality, b.received_at, b.available_at,
                        b.raw_run_id, b.raw_artifact_id, a.origin_class
                 FROM intraday_bars AS b
                 LEFT JOIN raw_artifacts AS a
                   ON b.raw_run_id = a.run_id AND b.raw_artifact_id = a.artifact_id
                 WHERE b.observation_id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql).map_err(storage_err)?;
            let params_vec: Vec<&dyn rusqlite::ToSql> =
                chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
            let rows = stmt
                .query_map(params_vec.as_slice(), map_intraday_with_origin)
                .map_err(storage_err)?;
            for item in rows {
                let raw = item.map_err(storage_err)?;
                let decoded = decode_intraday_with_origin(raw)?;
                out.insert(decoded.observation_id, decoded);
            }
        }
        Ok(out)
    }

    /// Loads `K-27` `as_of` intraday bars WITH `observation_id` and `raw_artifacts.origin_class`.
    pub fn load_intraday_bars_as_of_with_origin(
        &self,
        listing_id: &ListingId,
        timeframe: &str,
        as_of: DateTime<Utc>,
    ) -> DomainResult<Vec<StoredIntradayBarWithOrigin>> {
        if timeframe == "H1" {
            self.record_h1_read_query();
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT b.observation_id, b.corrects, b.period_start, b.period_end, b.price_basis,
                        b.open, b.high, b.low, b.close, b.data_quality, b.received_at, b.available_at,
                        b.raw_run_id, b.raw_artifact_id, a.origin_class
                 FROM intraday_bars AS b
                 LEFT JOIN raw_artifacts AS a
                   ON b.raw_run_id = a.run_id AND b.raw_artifact_id = a.artifact_id
                 WHERE b.listing_id = ?1 AND b.timeframe = ?2 AND b.observation_id = (
                     SELECT MAX(v.observation_id) FROM intraday_bars AS v
                     WHERE v.listing_id = b.listing_id AND v.timeframe = b.timeframe
                       AND v.period_start = b.period_start AND v.price_basis = b.price_basis
                       AND v.period_end <= ?3
                       AND (v.available_at IS NULL OR v.available_at <= ?3)
                       AND (v.corrects IS NULL OR v.received_at <= ?3)
                 )
                 ORDER BY b.period_start ASC, b.price_basis ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(
                params![listing_id.as_str(), timeframe, opt_ts(&Some(as_of))],
                map_intraday_with_origin,
            )
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let raw = item.map_err(storage_err)?;
            out.push(decode_intraday_with_origin(raw)?);
        }
        Ok(out)
    }

    fn load_provenance_metadata_rows(&self) -> DomainResult<ProvenanceMetadataRows> {
        let mut raw_artifacts = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT run_id, artifact_id, origin_class FROM raw_artifacts ORDER BY run_id, artifact_id")
                .map_err(storage_err)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(storage_err)?;
            for item in rows {
                let (run_id, art_id, orig_s) = item.map_err(storage_err)?;
                raw_artifacts.push((run_id, art_id, DataOriginClass::parse(&orig_s)));
            }
        }

        let mut raw_payload_pages = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT page_id, origin_class FROM raw_payload_pages ORDER BY page_id")
                .map_err(storage_err)?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(storage_err)?;
            for item in rows {
                let (page_id, orig_s) = item.map_err(storage_err)?;
                raw_payload_pages.push((page_id, DataOriginClass::parse(&orig_s)));
            }
        }
        Ok((raw_artifacts, raw_payload_pages))
    }

    /// Inspects ALL `raw_artifacts`, ALL `raw_payload_pages`, and ALL read H1 bars using the
    /// already-loaded [`IntradayH1RunCache`] without issuing any additional `intraday_bars` query.
    pub fn verify_synthetic_only_db_with_h1_cache(
        &self,
        cache: &IntradayH1RunCache,
        read_h1_observation_ids: &[i64],
    ) -> DomainResult<SyntheticOriginProof> {
        let (raw_artifacts, raw_payload_pages) = self.load_provenance_metadata_rows()?;
        let unique_ids: BTreeSet<i64> = read_h1_observation_ids.iter().copied().collect();
        let mut read_h1_bars = Vec::with_capacity(unique_ids.len());
        for id in unique_ids {
            let Some(b) = cache.get_by_observation_id(id) else {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: H1 observation_id={id} not found in run cache for provenance check"
                )));
            };
            read_h1_bars.push((
                b.observation_id,
                b.raw_run_id.clone(),
                b.raw_artifact_id.clone(),
                b.origin_class,
            ));
        }
        SyntheticOriginProof::from_verified_db_audit(&SyntheticProvenanceAuditInput {
            raw_artifacts,
            raw_payload_pages,
            read_h1_bars,
        })
    }

    /// Inspects ALL rows of `raw_artifacts`, ALL rows of `raw_payload_pages` (even unread), and
    /// ALL read H1 bars (`read_h1_observation_ids`). Returns [`SyntheticOriginProof`] or fails
    /// closed with `non_synthetic_input` (`K-56`, `M31`, `M33`, `M36`).
    pub fn verify_synthetic_only_db_and_h1_bars(
        &self,
        read_h1_observation_ids: &[i64],
    ) -> DomainResult<SyntheticOriginProof> {
        let (raw_artifacts, raw_payload_pages) = self.load_provenance_metadata_rows()?;
        let unique_ids: BTreeSet<i64> = read_h1_observation_ids.iter().copied().collect();
        let loaded_h1 = self.load_intraday_bars_by_observation_ids(read_h1_observation_ids)?;
        for id in &unique_ids {
            if !loaded_h1.contains_key(id) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: H1 observation_id={id} not found for provenance check"
                )));
            }
        }
        let read_h1_bars = loaded_h1
            .into_values()
            .map(|b| {
                (
                    b.observation_id,
                    b.raw_run_id,
                    b.raw_artifact_id,
                    b.origin_class,
                )
            })
            .collect();

        SyntheticOriginProof::from_verified_db_audit(&SyntheticProvenanceAuditInput {
            raw_artifacts,
            raw_payload_pages,
            read_h1_bars,
        })
    }

    /// Inspects ALL `raw_artifacts`, ALL `raw_payload_pages`, and ALL read H1 bars using the
    /// already-loaded [`IntradayH1RunCache`] and verifies them against the compile-time locked
    /// EWMAC v1 preregistration (`P0B-05`).
    pub fn verify_preregistered_real_forward_with_h1_cache(
        &self,
        preregistration_toml: &str,
        cache: &IntradayH1RunCache,
        read_h1_observation_ids: &[i64],
        build_input: impl FnOnce(RealProvenanceAuditInput) -> RealForwardAuditInput,
    ) -> DomainResult<PreregisteredForwardOriginProof> {
        let provenance = self.build_real_provenance_audit(cache, read_h1_observation_ids)?;
        let input = build_input(provenance);
        PreregisteredForwardOriginProof::verify_locked_ewmac_v1(preregistration_toml, &input)
    }

    /// Test-only helper calling the exact same verifier core with a caller-pinned test
    /// preregistration SHA-256 while `P0A-25` calendar hash is pending merge.
    /// Compiled ONLY when the non-default `test-support` feature is enabled.
    #[cfg(feature = "test-support")]
    pub fn verify_preregistered_real_forward_with_h1_cache_for_test(
        &self,
        preregistration_toml: &str,
        expected_sha256: &str,
        cache: &IntradayH1RunCache,
        read_h1_observation_ids: &[i64],
        build_input: impl FnOnce(RealProvenanceAuditInput) -> RealForwardAuditInput,
    ) -> DomainResult<PreregisteredForwardOriginProof> {
        let provenance = self.build_real_provenance_audit(cache, read_h1_observation_ids)?;
        let input = build_input(provenance);
        PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
            preregistration_toml,
            expected_sha256,
            &input,
        )
    }

    fn build_real_provenance_audit(
        &self,
        cache: &IntradayH1RunCache,
        read_h1_observation_ids: &[i64],
    ) -> DomainResult<RealProvenanceAuditInput> {
        let (raw_artifacts, raw_payload_pages) = self.load_provenance_metadata_rows()?;
        let unique_ids: BTreeSet<i64> = read_h1_observation_ids.iter().copied().collect();
        let mut read_h1_bars = Vec::with_capacity(unique_ids.len());
        for id in unique_ids {
            let Some(b) = cache.get_by_observation_id(id) else {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: H1 observation_id={id} not found in run cache for provenance check"
                )));
            };
            read_h1_bars.push((
                b.observation_id,
                b.raw_run_id.clone(),
                b.raw_artifact_id.clone(),
                b.origin_class,
            ));
        }
        Ok(RealProvenanceAuditInput {
            raw_artifacts,
            raw_payload_pages,
            read_h1_bars,
        })
    }

    /// Commits `strategy_trials` (idempotent on identical `trial_hash_sha256`) and `strategy_runs`
    /// in one `IMMEDIATE` transaction BEFORE the first decision is computed (`FR-RESEARCH-23`, `P0B-16`).
    ///
    /// Enforces synthetic boundary (`K-56`): refuses `None` proof, non-synthetic `data_origin`,
    /// or mismatched provenance metadata.
    pub fn begin_strategy_run(
        &mut self,
        trial: &NewStrategyTrial,
        run: &NewStrategyRun,
        provenance: Option<&SyntheticOriginProof>,
        now: DateTime<Utc>,
    ) -> DomainResult<()> {
        let wrapped = provenance.cloned().map(StrategyOriginProof::Synthetic);
        self.begin_strategy_run_with_proof(trial, run, wrapped.as_ref(), now)
    }

    /// General Option B `begin_strategy_run` accepting either [`StrategyOriginProof::Synthetic`]
    /// or [`StrategyOriginProof::RealForward`] (`P0B-16`, `P0B-05`).
    pub fn begin_strategy_run_with_proof(
        &mut self,
        trial: &NewStrategyTrial,
        run: &NewStrategyRun,
        provenance: Option<&StrategyOriginProof>,
        now: DateTime<Utc>,
    ) -> DomainResult<()> {
        let Some(proof) = provenance else {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: begin_strategy_run requires verified SyntheticOriginProof or PreregisteredForwardOriginProof (K-56, P0B-05)"
            )));
        };
        let expected_prov_hex = match proof {
            StrategyOriginProof::Synthetic(p) => {
                if run.data_origin != DataOriginClass::SyntheticFixture {
                    return Err(DomainError::ValidationError(format!(
                        "{REASON_NON_SYNTHETIC_INPUT}: strategy run '{}' has data_origin '{}', expected synthetic_fixture (K-56)",
                        run.run_id,
                        run.data_origin.as_str()
                    )));
                }
                p.digest_hex()
            }
            StrategyOriginProof::RealForward(p) => {
                if p.purpose() != EwmacDataPurpose::Forward {
                    return Err(DomainError::ValidationError(format!(
                        "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: strategy run '{}' proof purpose is not forward",
                        run.run_id
                    )));
                }
                if run.data_origin != p.effective_data_origin()
                    || !matches!(
                        run.data_origin,
                        DataOriginClass::ReconstructedHistorical | DataOriginClass::ForwardRecorded
                    )
                {
                    return Err(DomainError::ValidationError(format!(
                        "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: strategy run '{}' has data_origin '{}', expected '{}'",
                        run.run_id,
                        run.data_origin.as_str(),
                        p.effective_data_origin().as_str()
                    )));
                }
                if !run.instrument.eq_ignore_ascii_case(p.instrument())
                    || run.calendar_version != p.calendar_version()
                    || run.calendar_sha256 != p.calendar_sha256()
                {
                    return Err(DomainError::ValidationError(format!(
                        "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: strategy run '{}' metadata does not match PreregisteredForwardOriginProof",
                        run.run_id
                    )));
                }
                p.provenance_digest_hex()
            }
        };
        if run.provenance_digest_sha256 != expected_prov_hex {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: strategy run '{}' provenance_digest_sha256 does not match origin proof (P0B-06-A10)",
                run.run_id
            )));
        }
        if trial.trial_hash_sha256 != run.trial_hash_sha256 {
            return Err(DomainError::ValidationError(
                "strategy trial_hash_sha256 does not match strategy run".to_string(),
            ));
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;

        match proof {
            StrategyOriginProof::Synthetic(p) => {
                verify_synthetic_db_metadata_against_proof_in_tx(&tx, p)?;
            }
            StrategyOriginProof::RealForward(p) => {
                verify_real_db_metadata_against_proof_in_tx(&tx, p)?;
            }
        }

        // Enforce single calendar SHA per (strategy_id, instrument) across runs & decisions (K-46).
        let existing_cal: Option<String> = tx
            .query_row(
                "SELECT calendar_sha256 FROM strategy_runs
                 WHERE strategy_id = ?1 AND instrument = ?2
                 ORDER BY started_at ASC, run_id ASC LIMIT 1",
                params![run.strategy_id, run.instrument],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        if let Some(prev_sha) = existing_cal {
            validate_single_calendar_sha(
                &run.strategy_id,
                &run.instrument,
                &prev_sha,
                &run.calendar_sha256,
            )?;
        }

        // Insert trial if absent; reject if same trial_hash_sha256 carries conflicting identity.
        let existing_trial: Option<(String, String, String)> = tx
            .query_row(
                "SELECT strategy_id, strategy_version, identity_json
                 FROM strategy_trials WHERE trial_hash_sha256 = ?1",
                params![trial.trial_hash_sha256],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(storage_err)?;
        match existing_trial {
            Some((sid, sver, id_json)) => {
                if sid != trial.strategy_id
                    || sver != trial.strategy_version
                    || id_json != trial.identity_json
                {
                    return Err(DomainError::ValidationError(format!(
                        "conflicting strategy_trials entry for trial_hash_sha256 '{}'",
                        trial.trial_hash_sha256
                    )));
                }
            }
            None => {
                tx.execute(
                    "INSERT INTO strategy_trials
                     (trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        trial.trial_hash_sha256,
                        trial.strategy_id,
                        trial.strategy_version,
                        trial.identity_json,
                        utc_to_text(&now),
                    ],
                )
                .map_err(storage_err)?;
            }
        }

        tx.execute(
            "INSERT INTO strategy_runs
             (run_id, trial_hash_sha256, job_id, attempt_number, strategy_id, strategy_version,
              engine_version, instrument, data_origin, calendar_version, calendar_sha256,
              config_versions_json, range_start_utc, range_end_utc, warm_up_status,
              provenance_digest_sha256, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                run.run_id,
                run.trial_hash_sha256,
                run.job_id.as_str(),
                i64::from(run.attempt_number),
                run.strategy_id,
                run.strategy_version,
                run.engine_version,
                run.instrument,
                run.data_origin.as_str(),
                run.calendar_version,
                run.calendar_sha256,
                run.config_versions_json,
                opt_ts(&run.range_start_utc),
                utc_to_text(&run.range_end_utc),
                run.warm_up_status,
                run.provenance_digest_sha256,
                utc_to_text(&now),
            ],
        )
        .map_err(storage_err)?;

        tx.commit().map_err(storage_err)?;
        Ok(())
    }

    /// Atomically commits strategy decisions, exit events + journal, exit event failures,
    /// account decisions, `strategy_run_outcomes` (`succeeded`), summary `job_reports`, and
    /// `jobs.status = 'SUCCEEDED'` inside ONE `IMMEDIATE` transaction (`K-56`, `P0B-16`).
    ///
    /// On any conflict or validation error, rolls back completely leaving 0 partial rows.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_strategy_run_and_succeed_job(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
        commit: &StrategyRunCommit,
        provenance: Option<&SyntheticOriginProof>,
        result_ref: Option<String>,
        report: &ReportContract,
        now: DateTime<Utc>,
    ) -> DomainResult<FinishOutcome> {
        let wrapped = provenance.cloned().map(StrategyOriginProof::Synthetic);
        self.commit_strategy_run_and_succeed_job_with_proof(
            job_id,
            attempt_number,
            &commit.run_id,
            &commit.strategy_id,
            &commit.instrument,
            &commit.calendar_sha256,
            &commit.trial_hash_sha256,
            commit.data_origin,
            &commit.provenance_digest_sha256,
            &commit.decisions,
            &commit.account_decisions,
            &commit.counts,
            &commit.decisions_digest_sha256,
            &commit.summary_reason,
            &commit.proof.digest_hex(),
            None,
            wrapped.as_ref(),
            result_ref,
            report,
            now,
        )
    }

    /// Commits a preregistered real forward-only strategy run atomically with
    /// `jobs.status = 'SUCCEEDED'` (`P0B-05`, `K-41`, `K-56`).
    #[allow(clippy::too_many_arguments)]
    pub fn commit_real_forward_strategy_run_and_succeed_job(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
        commit: &RealForwardStrategyRunCommit,
        provenance: Option<&PreregisteredForwardOriginProof>,
        result_ref: Option<String>,
        report: &ReportContract,
        now: DateTime<Utc>,
    ) -> DomainResult<FinishOutcome> {
        let wrapped = provenance.cloned().map(StrategyOriginProof::RealForward);
        self.commit_strategy_run_and_succeed_job_with_proof(
            job_id,
            attempt_number,
            &commit.run_id,
            &commit.strategy_id,
            &commit.instrument,
            &commit.calendar_sha256,
            &commit.trial_hash_sha256,
            commit.data_origin,
            &commit.provenance_digest_sha256,
            &commit.decisions,
            &commit.account_decisions,
            &commit.counts,
            &commit.decisions_digest_sha256,
            &commit.summary_reason,
            &commit.proof.provenance_digest_hex(),
            Some(&commit.activation_roles),
            wrapped.as_ref(),
            result_ref,
            report,
            now,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_strategy_run_and_succeed_job_with_proof(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
        commit_run_id: &str,
        commit_strategy_id: &str,
        commit_instrument: &str,
        commit_calendar_sha256: &str,
        commit_trial_hash_sha256: &str,
        commit_data_origin: DataOriginClass,
        commit_provenance_digest_sha256: &str,
        commit_decisions: &[EwmacDecisionRecord],
        commit_account_decisions: &[EwmacAccountDecisionRecord],
        commit_counts: &EwmacReportCounts,
        commit_decisions_digest_sha256: &str,
        commit_summary_reason: &str,
        embedded_proof_digest_hex: &str,
        commit_activation_roles: Option<&BTreeMap<String, String>>,
        provenance: Option<&StrategyOriginProof>,
        result_ref: Option<String>,
        report: &ReportContract,
        now: DateTime<Utc>,
    ) -> DomainResult<FinishOutcome> {
        let commit = StrategyCommitView {
            run_id: commit_run_id,
            strategy_id: commit_strategy_id,
            instrument: commit_instrument,
            calendar_sha256: commit_calendar_sha256,
            trial_hash_sha256: commit_trial_hash_sha256,
            data_origin: commit_data_origin,
            provenance_digest_sha256: commit_provenance_digest_sha256,
            decisions: commit_decisions,
            account_decisions: commit_account_decisions,
            counts: commit_counts,
            decisions_digest_sha256: commit_decisions_digest_sha256,
            summary_reason: commit_summary_reason,
            activation_roles: commit_activation_roles,
        };
        let Some(proof) = provenance else {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: strategy commit requires verified SyntheticOriginProof or PreregisteredForwardOriginProof (K-56, P0B-06-A10, P0B-05)"
            )));
        };
        let proof_digest_hex = match proof {
            StrategyOriginProof::Synthetic(p) => {
                if commit.data_origin != DataOriginClass::SyntheticFixture {
                    return Err(DomainError::ValidationError(format!(
                        "{REASON_NON_SYNTHETIC_INPUT}: strategy commit '{}' has data_origin '{}'",
                        commit.run_id,
                        commit.data_origin.as_str()
                    )));
                }
                p.digest_hex()
            }
            StrategyOriginProof::RealForward(p) => {
                if p.purpose() != EwmacDataPurpose::Forward {
                    return Err(DomainError::ValidationError(format!(
                        "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: commit '{}' proof purpose is not forward",
                        commit.run_id
                    )));
                }
                if commit.data_origin != p.effective_data_origin()
                    || !matches!(
                        commit.data_origin,
                        DataOriginClass::ReconstructedHistorical | DataOriginClass::ForwardRecorded
                    )
                {
                    return Err(DomainError::ValidationError(format!(
                        "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: strategy commit '{}' has data_origin '{}', expected '{}'",
                        commit.run_id,
                        commit.data_origin.as_str(),
                        p.effective_data_origin().as_str()
                    )));
                }
                p.provenance_digest_hex()
            }
        };
        if commit.provenance_digest_sha256 != proof_digest_hex
            || embedded_proof_digest_hex != proof_digest_hex
        {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: provenance digest in commit does not match origin proof (P0B-06-A10)"
            )));
        }
        if report.job_id != *job_id {
            return Err(DomainError::ValidationError(format!(
                "report job_id '{}' does not match job '{}'",
                report.job_id, job_id
            )));
        }
        report.validate()?;
        reject_legacy_option_a_report(report)?;

        let mut replay_signal_ids = BTreeSet::new();
        for dec in commit.decisions {
            dec.validate()?;
            match proof {
                StrategyOriginProof::Synthetic(_) => {
                    if dec.data_origin != DataOriginClass::SyntheticFixture {
                        return Err(DomainError::ValidationError(format!(
                            "{REASON_NON_SYNTHETIC_INPUT}: decision '{}' has non-synthetic data_origin",
                            dec.signal_id
                        )));
                    }
                }
                StrategyOriginProof::RealForward(p) => {
                    if dec.data_origin != p.effective_data_origin() {
                        return Err(DomainError::ValidationError(format!(
                            "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: decision '{}' has data_origin '{}', expected '{}'",
                            dec.signal_id,
                            dec.data_origin.as_str(),
                            p.effective_data_origin().as_str()
                        )));
                    }
                    let role = commit
                        .activation_roles
                        .and_then(|m| m.get(&dec.signal_id))
                        .map(String::as_str);
                    if dec.decision_time < p.forward_start() {
                        if role != Some(DECISION_ROLE_PRE_ACTIVATION_REPLAY) {
                            return Err(DomainError::ValidationError(format!(
                                "decision '{}' before forward_start must carry activation_role='{DECISION_ROLE_PRE_ACTIVATION_REPLAY}' (P0B-05)",
                                dec.signal_id
                            )));
                        }
                        replay_signal_ids.insert(dec.signal_id.as_str());
                    } else if role != Some(DECISION_ROLE_FORWARD) {
                        return Err(DomainError::ValidationError(format!(
                            "decision '{}' at/after forward_start must carry activation_role='{DECISION_ROLE_FORWARD}' (P0B-05)",
                            dec.signal_id
                        )));
                    }
                }
            }
            if dec.strategy_id != commit.strategy_id
                || !dec.instrument.eq_ignore_ascii_case(commit.instrument)
            {
                return Err(DomainError::ValidationError(format!(
                    "decision '{}' does not match run ({}, {})",
                    dec.signal_id, commit.strategy_id, commit.instrument
                )));
            }
            validate_single_calendar_sha(
                commit.strategy_id,
                commit.instrument,
                commit.calendar_sha256,
                &dec.calendar_sha256,
            )?;
        }
        for acct in commit.account_decisions {
            acct.validate()?;
            match proof {
                StrategyOriginProof::Synthetic(_) => {
                    if acct.data_origin != DataOriginClass::SyntheticFixture {
                        return Err(DomainError::ValidationError(format!(
                            "{REASON_NON_SYNTHETIC_INPUT}: account decision '{}'/'{}' has non-synthetic data_origin",
                            acct.signal_id, acct.account_id
                        )));
                    }
                }
                StrategyOriginProof::RealForward(p) => {
                    if acct.data_origin != p.effective_data_origin() {
                        return Err(DomainError::ValidationError(format!(
                            "{REASON_MIXED_OR_INVALID_REAL_ORIGIN}: account decision '{}'/'{}' has data_origin '{}', expected '{}'",
                            acct.signal_id,
                            acct.account_id,
                            acct.data_origin.as_str(),
                            p.effective_data_origin().as_str()
                        )));
                    }
                    if replay_signal_ids.contains(acct.signal_id.as_str()) {
                        return Err(DomainError::ValidationError(format!(
                            "pre_activation_replay decision '{}' must not have account decision for '{}' (P0B-05)",
                            acct.signal_id, acct.account_id
                        )));
                    }
                    match p.swap_mode() {
                        SwapMode::Zero => {
                            if acct.exploratory_label.as_deref()
                                != Some(SWAP_ZERO_EXPLORATORY_LABEL)
                            {
                                return Err(DomainError::ValidationError(format!(
                                    "real forward swap_mode=zero account decision '{}'/'{}' must carry exploratory_label='{SWAP_ZERO_EXPLORATORY_LABEL}' (P0B-05)",
                                    acct.signal_id, acct.account_id
                                )));
                            }
                        }
                        SwapMode::Full => {
                            if acct.decision != RiskDecision::Reject {
                                return Err(DomainError::ValidationError(format!(
                                    "real forward swap_mode=full account decision '{}'/'{}' must be REJECT while swap unit is unverified (P0B-05)",
                                    acct.signal_id, acct.account_id
                                )));
                            }
                        }
                    }
                }
            }
            if acct.trial_hash_sha256 != commit.trial_hash_sha256 {
                return Err(DomainError::ValidationError(format!(
                    "account decision '{}'/'{}' trial_hash_sha256 '{}' does not match run trial '{}'",
                    acct.signal_id, acct.account_id, acct.trial_hash_sha256, commit.trial_hash_sha256
                )));
            }
        }
        let expected_digest =
            compute_ewmac_decisions_digest(commit.decisions, commit.account_decisions)?;
        if commit.decisions_digest_sha256 != expected_digest {
            return Err(DomainError::ValidationError(format!(
                "decisions_digest_sha256 mismatch: declared {} != computed {}",
                commit.decisions_digest_sha256, expected_digest
            )));
        }

        let counts_json = serde_json::to_string(&commit.counts).map_err(|e| {
            DomainError::ValidationError(format!("counts serialization failed: {e}"))
        })?;
        let now_txt = utc_to_text(&now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;

        let Some(job) = load_job_for_tx(&tx, job_id)? else {
            return Err(storage_err(format!("job '{job_id}' not found")));
        };
        if job.job_type != JobType::RunEwmacStrategy {
            return Err(DomainError::ValidationError(format!(
                "commit_strategy_run_and_succeed_job cannot commit job_type '{}'",
                job.job_type.as_str()
            )));
        }
        if job.status.is_terminal() {
            tx.commit().map_err(storage_err)?;
            return Ok(FinishOutcome::IgnoredLate);
        }
        let is_stale_attempt = match job.status {
            JobStatus::Running => attempt_number != job.attempt_count,
            JobStatus::Queued => attempt_number > 0 && attempt_number <= job.attempt_count,
            _ => false,
        };
        if is_stale_attempt {
            tx.commit().map_err(storage_err)?;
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
            .map_err(storage_err)?;
        if cancel_requested != 0 {
            let finish = complete_job_attempt_in_tx(
                &tx,
                &job,
                attempt_number,
                AttemptOutcome::Cancelled,
                None,
                Some("cancelled cooperatively".to_string()),
                None,
                None,
                now,
            )?;
            record_failed_strategy_run_outcome_if_open_in_tx(
                &tx,
                job_id,
                attempt_number,
                "cancelled cooperatively",
                now,
            )?;
            tx.commit().map_err(storage_err)?;
            return Ok(finish);
        }

        // Verify the pre-committed strategy_runs row matches this job attempt and proof (A10).
        let run_meta: Option<(String, String, String, String, String, String, String)> = tx
            .query_row(
                "SELECT trial_hash_sha256, job_id, strategy_id, instrument, data_origin,
                        calendar_sha256, provenance_digest_sha256
                 FROM strategy_runs
                 WHERE run_id = ?1 AND attempt_number = ?2",
                params![commit.run_id, i64::from(attempt_number)],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()
            .map_err(storage_err)?;
        let Some((run_trial, run_job_id, run_sid, run_inst, run_origin, run_cal_sha, run_prov_sha)) =
            run_meta
        else {
            return Err(DomainError::ValidationError(format!(
                "strategy_runs row '{}' for ({}, attempt {}) was not committed before commit",
                commit.run_id, job_id, attempt_number
            )));
        };
        let expected_run_origin = match proof {
            StrategyOriginProof::Synthetic(_) => DataOriginClass::SyntheticFixture,
            StrategyOriginProof::RealForward(p) => p.effective_data_origin(),
        };
        if run_job_id != job_id.as_str()
            || run_trial != commit.trial_hash_sha256
            || run_sid != commit.strategy_id
            || !run_inst.eq_ignore_ascii_case(commit.instrument)
            || run_origin != expected_run_origin.as_str()
            || run_cal_sha != commit.calendar_sha256
        {
            return Err(DomainError::ValidationError(format!(
                "strategy commit metadata does not match pre-committed strategy_runs '{}'",
                commit.run_id
            )));
        }
        if run_prov_sha != proof_digest_hex {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: provenance digest mismatch between run start ({run_prov_sha}) and commit ({proof_digest_hex}) (P0B-06-A10)"
            )));
        }

        // Re-verify DB provenance metadata inside the commit IMMEDIATE transaction (A10, P0B-05).
        match proof {
            StrategyOriginProof::Synthetic(p) => {
                verify_synthetic_db_metadata_against_proof_in_tx(&tx, p)?;
            }
            StrategyOriginProof::RealForward(p) => {
                verify_real_db_metadata_against_proof_in_tx(&tx, p)?;
            }
        }

        // For RealForward commits, ensure no account decision attaches to an already-stored
        // pre_activation_replay decision either.
        if let StrategyOriginProof::RealForward(p) = proof {
            for acct in commit.account_decisions {
                let dec_time_raw: Option<String> = tx
                    .query_row(
                        "SELECT decision_time FROM strategy_decisions WHERE signal_id = ?1",
                        params![acct.signal_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(storage_err)?;
                if let Some(raw_dt) = dec_time_raw {
                    let dt = utc_from_text(&raw_dt)?;
                    if dt < p.forward_start() {
                        return Err(DomainError::ValidationError(format!(
                            "pre_activation_replay decision '{}' ({raw_dt}) must not receive account decision for '{}' (P0B-05)",
                            acct.signal_id, acct.account_id
                        )));
                    }
                }
            }
        }

        // Single calendar SHA check across any existing stored decisions (K-46).
        let existing_dec_cal: Option<String> = tx
            .query_row(
                "SELECT calendar_sha256 FROM strategy_decisions
                 WHERE strategy_id = ?1 AND instrument = ?2
                 LIMIT 1",
                params![commit.strategy_id, commit.instrument],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        if let Some(prev_sha) = existing_dec_cal {
            validate_single_calendar_sha(
                commit.strategy_id,
                commit.instrument,
                &prev_sha,
                commit.calendar_sha256,
            )?;
        }

        // 1. Insert strategy_decisions (same key + same content = 0 new rows; different = error & rollback).
        let mut inserted_decisions = 0usize;
        for dec in commit.decisions {
            let (payload_json, payload_hash) = match commit
                .activation_roles
                .and_then(|m| m.get(&dec.signal_id))
            {
                None => canonical_sha256_of_serializable(dec)?,
                Some(role) => {
                    let mut v = serde_json::to_value(dec).map_err(|e| {
                        DomainError::ValidationError(format!("decision serialization failed: {e}"))
                    })?;
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert(
                            "activation_role".to_string(),
                            serde_json::Value::String(role.clone()),
                        );
                    }
                    let json = canonical_json_string(&v)?;
                    let hash = hex::encode(Sha256::digest(json.as_bytes()));
                    (json, hash)
                }
            };
            let existing: Option<(String, String)> = tx
                .query_row(
                    "SELECT payload_hash_sha256, payload_json
                     FROM strategy_decisions WHERE signal_id = ?1",
                    params![dec.signal_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(storage_err)?;
            if let Some((prev_hash, prev_json)) = existing {
                if prev_hash == payload_hash && prev_json == payload_json {
                    continue;
                }
                return Err(DomainError::ValidationError(format!(
                    "conflicting strategy decision content for signal_id '{}'",
                    dec.signal_id
                )));
            }

            let config_versions_json = serde_json::to_string(&dec.config_versions_sha256)
                .map_err(|e| DomainError::ValidationError(e.to_string()))?;
            let (fc_v, fc_s, fc_r) = audited_dec_cols(&dec.forecast)?;
            let (vol_v, vol_s, vol_r) = audited_dec_cols(&dec.volatility)?;
            let (atr_v, atr_s, atr_r) = audited_dec_cols(&dec.atr20)?;
            let tp_av: AuditedValue<Decimal> = if dec.candidate.is_some() {
                AuditedValue::not_applicable("signal_reversal_no_tp")
            } else {
                AuditedValue::not_applicable("abstain_no_candidate")
            };
            let (tp_v, tp_s, tp_r) = audited_dec_cols(&tp_av)?;
            let signal_quote_json = dec
                .signal_quote
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|e| DomainError::ValidationError(e.to_string()))?;
            let candidate_json = dec
                .candidate
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|e| DomainError::ValidationError(e.to_string()))?;

            let cand = dec.candidate.as_ref();
            tx.execute(
                "INSERT INTO strategy_decisions
                 (signal_id, first_run_id, decision_time, strategy_id, strategy_version,
                  engine_version, instrument, calendar_version, calendar_sha256,
                  config_versions_json, decision, reason, eligible_bar_count,
                  forecast_value, forecast_status, forecast_reason,
                  volatility_value, volatility_status, volatility_reason,
                  atr_value, atr_status, atr_reason,
                  take_profit_value, take_profit_status, take_profit_reason,
                  direction_before, direction_after, direction, reversal_id, exit_kind,
                  mid_signal, entry_limit_price, entry_zone_low, entry_zone_high, stop_loss,
                  expiry_utc, timeout_utc, prior_signal_exit_status, data_origin,
                  event_status, warm_up_status, signal_quote_json, candidate_json,
                  payload_json, payload_hash_sha256, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                         ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25,
                         ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37,
                         ?38, ?39, ?40, ?41, ?42, ?43, ?44, ?45, ?46)",
                params![
                    dec.signal_id,
                    commit.run_id,
                    utc_to_text(&dec.decision_time),
                    dec.strategy_id,
                    dec.strategy_version,
                    dec.engine_version,
                    dec.instrument,
                    dec.calendar_version,
                    dec.calendar_sha256,
                    config_versions_json,
                    dec.decision.as_str(),
                    dec.reason,
                    dec.eligible_bar_count as i64,
                    fc_v,
                    fc_s,
                    fc_r,
                    vol_v,
                    vol_s,
                    vol_r,
                    atr_v,
                    atr_s,
                    atr_r,
                    tp_v,
                    tp_s,
                    tp_r,
                    dec.direction_before.map(|d| d.as_str()),
                    dec.direction_after.map(|d| d.as_str()),
                    cand.map(|c| c.direction.as_str()),
                    cand.map(|c| c.reversal_id.as_str()),
                    cand.map(|c| c.exit_kind.as_str()),
                    cand.map(|c| decimal_to_canonical_text(&c.mid_signal)),
                    cand.map(|c| decimal_to_canonical_text(&c.entry_limit_price)),
                    cand.map(|c| decimal_to_canonical_text(&c.entry_zone_low)),
                    cand.map(|c| decimal_to_canonical_text(&c.entry_zone_high)),
                    cand.map(|c| decimal_to_canonical_text(&c.stop_loss)),
                    cand.map(|c| utc_to_text(&c.expiry_utc)),
                    cand.map(|c| utc_to_text(&c.timeout_utc)),
                    dec.prior_signal_exit_status.as_str(),
                    dec.data_origin.as_str(),
                    dec.event_status.as_str(),
                    dec.warm_up_status,
                    signal_quote_json,
                    candidate_json,
                    payload_json,
                    payload_hash,
                    now_txt,
                ],
            )
            .map_err(storage_err)?;
            inserted_decisions += 1;
        }

        // 2. Record strategy exit events (via domain validate_exit_event) & failure records.
        for dec in commit.decisions {
            if let Some(ev) = &dec.exit_event {
                let outcome =
                    record_strategy_exit_event_in_tx(&tx, Some(commit.run_id), ev, ev.issued_at)?;
                match outcome.disposition {
                    ExitEventDisposition::Applied | ExitEventDisposition::IgnoredDuplicate => {}
                    other => {
                        return Err(DomainError::ValidationError(format!(
                            "strategy exit event '{}' rejected during commit: {}",
                            ev.event_id,
                            other.detail()
                        )));
                    }
                }
            }
            if let Some(fail) = &dec.exit_event_failure {
                let (fail_json, fail_hash) = canonical_sha256_of_serializable(fail)?;
                let existing: Option<(String, String)> = tx
                    .query_row(
                        "SELECT payload_hash_sha256, payload_json
                         FROM strategy_exit_event_failures
                         WHERE prior_signal_id = ?1 AND new_signal_id = ?2",
                        params![fail.prior_signal_id, fail.new_signal_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(storage_err)?;
                if let Some((prev_hash, prev_json)) = existing {
                    if prev_hash == fail_hash && prev_json == fail_json {
                        continue;
                    }
                    return Err(DomainError::ValidationError(format!(
                        "conflicting strategy_exit_event_failures for ({}, {})",
                        fail.prior_signal_id, fail.new_signal_id
                    )));
                }
                tx.execute(
                    "INSERT INTO strategy_exit_event_failures
                     (prior_signal_id, new_signal_id, first_run_id, reason, prior_timeout_utc,
                      remaining_seconds_at_issue, issued_at, payload_json, payload_hash_sha256,
                      recorded_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        fail.prior_signal_id,
                        fail.new_signal_id,
                        commit.run_id,
                        fail.reason.as_str(),
                        utc_to_text(&fail.prior_timeout_utc),
                        fail.remaining_seconds_at_issue,
                        utc_to_text(&fail.issued_at),
                        fail_json,
                        fail_hash,
                        now_txt,
                    ],
                )
                .map_err(storage_err)?;
            }
        }

        // 3. Insert strategy_account_decisions (idempotent on identical content; conflict = error & rollback).
        let mut inserted_accounts = 0usize;
        for acct in commit.account_decisions {
            let (payload_json, payload_hash) = canonical_sha256_of_serializable(acct)?;
            let existing: Option<(String, String)> = tx
                .query_row(
                    "SELECT payload_hash_sha256, payload_json
                     FROM strategy_account_decisions
                     WHERE signal_id = ?1 AND account_id = ?2 AND trial_hash_sha256 = ?3",
                    params![acct.signal_id, acct.account_id, acct.trial_hash_sha256],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(storage_err)?;
            if let Some((prev_hash, prev_json)) = existing {
                if prev_hash == payload_hash && prev_json == payload_json {
                    continue;
                }
                return Err(DomainError::ValidationError(format!(
                    "conflicting strategy account decision content for ({}, {}, {})",
                    acct.signal_id, acct.account_id, acct.trial_hash_sha256
                )));
            }

            let (sp_v, sp_s, sp_r) = audited_dec_cols(&acct.spread_cost)?;
            let (sl_v, sl_s, sl_r) = audited_dec_cols(&acct.slippage_cost)?;
            let (cm_v, cm_s, cm_r) = audited_dec_cols(&acct.commission_cost)?;
            let (sw_v, sw_s, sw_r) = audited_dec_cols(&acct.swap_cost)?;
            let (tc_v, tc_s, tc_r) = audited_dec_cols(&acct.total_cost)?;
            let (cr_v, cr_s, cr_r) = audited_dec_cols(&acct.cost_atr_ratio)?;
            let (lot_v, lot_s, lot_r) = audited_dec_cols(&acct.lot_size)?;
            let (mgn_v, mgn_s, mgn_r) = audited_dec_cols(&acct.margin_required)?;
            let (pr_v, pr_s, pr_r) = audited_dec_cols(&acct.planned_risk)?;
            let (sr_v, sr_s, sr_r) = audited_dec_cols(&acct.stressed_risk)?;
            let (pf_v, pf_s, pf_r) = audited_dec_cols(&acct.portfolio_risk)?;
            let na_tp: AuditedValue<Decimal> =
                AuditedValue::not_applicable("signal_reversal_no_tp");
            let (ntp_v, ntp_s, ntp_r) = audited_dec_cols(&na_tp)?;
            let (nrr_v, nrr_s, nrr_r) = audited_dec_cols(&na_tp)?;

            let reason_codes_json = serde_json::to_string(&acct.reason_codes)
                .map_err(|e| DomainError::ValidationError(e.to_string()))?;
            let reasons_json = serde_json::to_string(&acct.reasons)
                .map_err(|e| DomainError::ValidationError(e.to_string()))?;
            let account_quote_json = acct
                .account_quote
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|e| DomainError::ValidationError(e.to_string()))?;
            let fx_quote_json = acct
                .fx_conversion_quote
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|e| DomainError::ValidationError(e.to_string()))?;

            tx.execute(
                "INSERT INTO strategy_account_decisions
                 (signal_id, account_id, trial_hash_sha256, first_run_id, reversal_id,
                  account_currency, account_eval_time, requires_closed_signal_id, data_origin,
                  event_decision, risk_decision, cost_accepted,
                  spread_cost, spread_cost_status, spread_cost_reason,
                  slippage_cost, slippage_cost_status, slippage_cost_reason,
                  commission_cost, commission_cost_status, commission_cost_reason,
                  swap_cost, swap_cost_status, swap_cost_reason,
                  total_cost, total_cost_status, total_cost_reason,
                  cost_atr_ratio, cost_atr_ratio_status, cost_atr_ratio_reason,
                  lot_size, lot_size_status, lot_size_reason,
                  margin_required, margin_required_status, margin_required_reason,
                  planned_risk, planned_risk_status, planned_risk_reason,
                  stressed_risk, stressed_risk_status, stressed_risk_reason,
                  portfolio_risk, portfolio_risk_status, portfolio_risk_reason,
                  net_tp, net_tp_status, net_tp_reason,
                  net_rr, net_rr_status, net_rr_reason,
                  reason_codes_json, reasons_json, account_quote_json, fx_conversion_quote_json,
                  signal_card_json, proposal_json, payload_json, payload_hash_sha256, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                         ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24,
                         ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36,
                         ?37, ?38, ?39, ?40, ?41, ?42, ?43, ?44, ?45, ?46, ?47, ?48,
                         ?49, ?50, ?51, ?52, ?53, ?54, ?55, ?56, ?57, ?58, ?59, ?60)",
                params![
                    acct.signal_id,
                    acct.account_id,
                    acct.trial_hash_sha256,
                    commit.run_id,
                    acct.reversal_id,
                    acct.account_currency,
                    utc_to_text(&acct.account_eval_time),
                    acct.requires_closed_signal_id,
                    acct.data_origin.as_str(),
                    acct.event_decision.as_str(),
                    acct.decision.as_str(),
                    acct.cost_accepted.map(i64::from),
                    sp_v,
                    sp_s,
                    sp_r,
                    sl_v,
                    sl_s,
                    sl_r,
                    cm_v,
                    cm_s,
                    cm_r,
                    sw_v,
                    sw_s,
                    sw_r,
                    tc_v,
                    tc_s,
                    tc_r,
                    cr_v,
                    cr_s,
                    cr_r,
                    lot_v,
                    lot_s,
                    lot_r,
                    mgn_v,
                    mgn_s,
                    mgn_r,
                    pr_v,
                    pr_s,
                    pr_r,
                    sr_v,
                    sr_s,
                    sr_r,
                    pf_v,
                    pf_s,
                    pf_r,
                    ntp_v,
                    ntp_s,
                    ntp_r,
                    nrr_v,
                    nrr_s,
                    nrr_r,
                    reason_codes_json,
                    reasons_json,
                    account_quote_json,
                    fx_quote_json,
                    acct.signal_card_json,
                    acct.proposal_json,
                    payload_json,
                    payload_hash,
                    now_txt,
                ],
            )
            .map_err(storage_err)?;
            inserted_accounts += 1;
        }

        // 4. Append strategy_run_outcomes (succeeded) + summary job_reports + jobs SUCCEEDED.
        tx.execute(
            "INSERT INTO strategy_run_outcomes
             (run_id, status, reason, decisions_digest_sha256, new_decisions_count,
              new_account_decisions_count, counts_json, final_provenance_digest_sha256, recorded_at)
             VALUES (?1, 'succeeded', ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                commit.run_id,
                commit.summary_reason,
                commit.decisions_digest_sha256,
                inserted_decisions as i64,
                inserted_accounts as i64,
                counts_json,
                proof_digest_hex,
                now_txt,
            ],
        )
        .map_err(storage_err)?;

        let finish = complete_job_attempt_in_tx(
            &tx,
            &job,
            attempt_number,
            AttemptOutcome::Succeeded,
            None,
            None,
            result_ref,
            Some(report),
            now,
        )?;
        tx.commit().map_err(storage_err)?;
        Ok(finish)
    }

    /// Marks a failed strategy job attempt as `FAILED_PERMANENT` and appends a `'failed'`
    /// `strategy_run_outcomes` row (if the run exists without an outcome), in one atomic
    /// transaction so the job is NEVER left `RUNNING` (`P0B-06-A8`).
    pub fn fail_strategy_run_permanently(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
        reason: String,
        now: DateTime<Utc>,
    ) -> DomainResult<FinishOutcome> {
        self.clear_staged_strategy_commit(job_id, attempt_number);
        self.finish_attempt(
            job_id,
            attempt_number,
            AttemptOutcome::FailedPermanent,
            Some(ErrorClass::Permanent),
            Some(reason),
            None,
            None,
            now,
        )
    }

    /// Standalone validator + append-only recorder for `strategy_exit_events` &
    /// `strategy_exit_event_journal` using the exact same `aiges_domain::validate_exit_event`
    /// contract as `record_exit_event` (`FR-RESEARCH-22`, `AUD-P0-RESEARCH-26`).
    pub fn record_strategy_exit_event(
        &mut self,
        run_id: Option<&str>,
        event: &ExitEvent,
        received_at: DateTime<Utc>,
    ) -> DomainResult<crate::ExitEventRecordOutcome> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        let out = record_strategy_exit_event_in_tx(&tx, run_id, event, received_at)?;
        tx.commit().map_err(storage_err)?;
        Ok(out)
    }

    /// Current exit-event sequence state for a `signal_id` in `strategy_decisions`.
    pub fn strategy_exit_event_sequence_state(
        &self,
        signal_id: &str,
    ) -> DomainResult<Option<ExitEventSequenceState>> {
        load_strategy_exit_state_in_tx(&self.conn, signal_id)
    }

    // -----------------------------------------------------------------------
    // Read APIs for Option B strategy tables
    // -----------------------------------------------------------------------

    /// Counts unique trial configurations for multiple-testing correction (`SP-03`, `FR-RESEARCH-23`):
    /// ONLY configurations that have at least one run with `data_origin <> 'synthetic_fixture'`.
    /// Synthetic trials stay stored in `strategy_trials` but are NOT counted here.
    pub fn count_sp03_unique_trials(&self, strategy_id: Option<&str>) -> DomainResult<usize> {
        let n: i64 = match strategy_id {
            Some(sid) => self
                .conn
                .query_row(
                    "SELECT COUNT(DISTINCT trial_hash_sha256)
                     FROM strategy_runs
                     WHERE data_origin <> 'synthetic_fixture' AND strategy_id = ?1",
                    params![sid],
                    |r| r.get(0),
                )
                .map_err(storage_err)?,
            None => self
                .conn
                .query_row(
                    "SELECT COUNT(DISTINCT trial_hash_sha256)
                     FROM strategy_runs
                     WHERE data_origin <> 'synthetic_fixture'",
                    [],
                    |r| r.get(0),
                )
                .map_err(storage_err)?,
        };
        Ok(n.max(0) as usize)
    }

    pub fn load_strategy_trials(
        &self,
        strategy_id: Option<&str>,
    ) -> DomainResult<Vec<StoredStrategyTrial>> {
        let sql = match strategy_id {
            Some(_) => {
                "SELECT trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at
                 FROM strategy_trials WHERE strategy_id = ?1 ORDER BY rowid ASC"
            }
            None => {
                "SELECT trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at
                 FROM strategy_trials ORDER BY rowid ASC"
            }
        };
        let mut stmt = self.conn.prepare(sql).map_err(storage_err)?;
        let mapper = |r: &rusqlite::Row<'_>| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        };
        let rows = match strategy_id {
            Some(sid) => stmt
                .query_map(params![sid], mapper)
                .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
                .map_err(storage_err)?,
            None => stmt
                .query_map([], mapper)
                .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
                .map_err(storage_err)?,
        };
        let mut out = Vec::with_capacity(rows.len());
        for (hash, sid, sver, id_json, rec_s) in rows {
            out.push(StoredStrategyTrial {
                trial_hash_sha256: hash,
                strategy_id: sid,
                strategy_version: sver,
                identity_json: id_json,
                recorded_at: parse_ts(&rec_s)?,
            });
        }
        Ok(out)
    }

    fn decode_strategy_run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<StrategyRunJoinRow> {
        Ok((
            (
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
                r.get(11)?,
            ),
            (r.get(12)?, r.get(13)?, r.get(14)?, r.get(15)?, r.get(16)?),
            (
                r.get(17)?,
                r.get(18)?,
                r.get(19)?,
                r.get(20)?,
                r.get(21)?,
                r.get(22)?,
                r.get(23)?,
                r.get(24)?,
            ),
        ))
    }

    #[allow(clippy::type_complexity)]
    fn build_stored_strategy_run(
        raw: (
            (
                String,
                String,
                String,
                i64,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
            ),
            (Option<String>, String, String, String, String),
            (
                Option<String>,
                Option<String>,
                Option<String>,
                Option<i64>,
                Option<i64>,
                Option<String>,
                Option<String>,
                Option<String>,
            ),
        ),
    ) -> DomainResult<StoredStrategyRun> {
        let (
            (
                run_id,
                trial_hash_sha256,
                job_id_s,
                attempt_number,
                strategy_id,
                strategy_version,
                engine_version,
                instrument,
                origin_s,
                calendar_version,
                calendar_sha256,
                config_versions_json,
            ),
            (range_start_s, range_end_s, warm_up_status, provenance_digest_sha256, started_at_s),
            (
                out_status,
                out_reason,
                out_digest,
                out_new_decs,
                out_new_accts,
                out_counts_json,
                out_final_prov,
                out_rec_s,
            ),
        ) = raw;
        let data_origin = DataOriginClass::parse(&origin_s).ok_or_else(|| {
            storage_err(format!(
                "unknown data_origin '{origin_s}' on run '{run_id}'"
            ))
        })?;
        let outcome = match out_status {
            Some(status) => Some(StoredStrategyRunOutcome {
                run_id: run_id.clone(),
                status,
                reason: out_reason.unwrap_or_default(),
                decisions_digest_sha256: out_digest,
                new_decisions_count: out_new_decs.unwrap_or(0).max(0) as usize,
                new_account_decisions_count: out_new_accts.unwrap_or(0).max(0) as usize,
                counts_json: out_counts_json.unwrap_or_else(|| "{}".to_string()),
                final_provenance_digest_sha256: out_final_prov,
                recorded_at: parse_ts(out_rec_s.as_deref().unwrap_or(""))?,
            }),
            None => None,
        };
        Ok(StoredStrategyRun {
            run_id,
            trial_hash_sha256,
            job_id: JobId::new(&job_id_s)?,
            attempt_number: attempt_number.max(0) as u32,
            strategy_id,
            strategy_version,
            engine_version,
            instrument,
            data_origin,
            calendar_version,
            calendar_sha256,
            config_versions_json,
            range_start_utc: parse_opt_ts(range_start_s)?,
            range_end_utc: parse_ts(&range_end_s)?,
            warm_up_status,
            provenance_digest_sha256,
            started_at: parse_ts(&started_at_s)?,
            outcome,
        })
    }

    pub fn load_strategy_runs(
        &self,
        strategy_id: &str,
        instrument: &str,
    ) -> DomainResult<Vec<StoredStrategyRun>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.run_id, r.trial_hash_sha256, r.job_id, r.attempt_number,
                        r.strategy_id, r.strategy_version, r.engine_version, r.instrument,
                        r.data_origin, r.calendar_version, r.calendar_sha256, r.config_versions_json,
                        r.range_start_utc, r.range_end_utc, r.warm_up_status,
                        r.provenance_digest_sha256, r.started_at,
                        o.status, o.reason, o.decisions_digest_sha256, o.new_decisions_count,
                        o.new_account_decisions_count, o.counts_json,
                        o.final_provenance_digest_sha256, o.recorded_at
                 FROM strategy_runs AS r
                 LEFT JOIN strategy_run_outcomes AS o ON o.run_id = r.run_id
                 WHERE r.strategy_id = ?1 AND UPPER(r.instrument) = UPPER(?2)
                 ORDER BY r.rowid ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(
                params![strategy_id, instrument],
                Self::decode_strategy_run_row,
            )
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            out.push(Self::build_stored_strategy_run(item.map_err(storage_err)?)?);
        }
        Ok(out)
    }

    pub fn load_strategy_run(&self, run_id: &str) -> DomainResult<Option<StoredStrategyRun>> {
        let raw = self
            .conn
            .query_row(
                "SELECT r.run_id, r.trial_hash_sha256, r.job_id, r.attempt_number,
                        r.strategy_id, r.strategy_version, r.engine_version, r.instrument,
                        r.data_origin, r.calendar_version, r.calendar_sha256, r.config_versions_json,
                        r.range_start_utc, r.range_end_utc, r.warm_up_status,
                        r.provenance_digest_sha256, r.started_at,
                        o.status, o.reason, o.decisions_digest_sha256, o.new_decisions_count,
                        o.new_account_decisions_count, o.counts_json,
                        o.final_provenance_digest_sha256, o.recorded_at
                 FROM strategy_runs AS r
                 LEFT JOIN strategy_run_outcomes AS o ON o.run_id = r.run_id
                 WHERE r.run_id = ?1",
                params![run_id],
                Self::decode_strategy_run_row,
            )
            .optional()
            .map_err(storage_err)?;
        raw.map(Self::build_stored_strategy_run).transpose()
    }

    /// Loads all stored strategy decisions for `(strategy_id, instrument)` in `decision_time ASC`
    /// order from `strategy_decisions` (NEVER from `job_reports`).
    /// Reads `activation_role` (`pre_activation_replay` / `forward`) recorded in
    /// `strategy_decisions.payload_json` for real forward-only runs (`P0B-05`).
    pub fn load_strategy_decision_activation_roles(
        &self,
        strategy_id: &str,
        instrument: &str,
    ) -> DomainResult<BTreeMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT signal_id, payload_json FROM strategy_decisions
                 WHERE strategy_id = ?1 AND instrument = ?2
                 ORDER BY decision_time ASC, signal_id ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![strategy_id, instrument], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(storage_err)?;
        let mut out = BTreeMap::new();
        for item in rows {
            let (signal_id, json_s) = item.map_err(storage_err)?;
            let v: serde_json::Value = serde_json::from_str(&json_s).map_err(|e| {
                storage_err(format!("invalid strategy_decisions payload_json: {e}"))
            })?;
            if let Some(role) = v.get("activation_role").and_then(|x| x.as_str()) {
                out.insert(signal_id, role.to_string());
            }
        }
        Ok(out)
    }

    /// Lists instruments that have stored decisions for `strategy_id` (`P0B-07` read-only
    /// validator enumeration).
    pub fn list_strategy_decision_instruments(
        &self,
        strategy_id: &str,
    ) -> DomainResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT instrument FROM strategy_decisions
                 WHERE strategy_id = ?1 ORDER BY instrument ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![strategy_id], |r| r.get::<_, String>(0))
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(storage_err)?);
        }
        Ok(out)
    }

    /// Maps `signal_id -> first_run_id` for stored decisions of `(strategy_id, instrument)`
    /// (`P0B-07` read-only validator helper to locate the producing run/job flags).
    pub fn load_strategy_decision_first_run_ids(
        &self,
        strategy_id: &str,
        instrument: &str,
    ) -> DomainResult<BTreeMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT signal_id, first_run_id FROM strategy_decisions
                 WHERE strategy_id = ?1 AND UPPER(instrument) = UPPER(?2)
                 ORDER BY decision_time ASC, signal_id ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![strategy_id, instrument], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(storage_err)?;
        let mut out = BTreeMap::new();
        for item in rows {
            let (signal_id, run_id) = item.map_err(storage_err)?;
            out.insert(signal_id, run_id);
        }
        Ok(out)
    }

    pub fn load_strategy_decisions(
        &self,
        strategy_id: &str,
        instrument: &str,
    ) -> DomainResult<Vec<EwmacDecisionRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT payload_json FROM strategy_decisions
                 WHERE strategy_id = ?1 AND UPPER(instrument) = UPPER(?2)
                 ORDER BY decision_time ASC, signal_id ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![strategy_id, instrument], |r| r.get::<_, String>(0))
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let text = item.map_err(storage_err)?;
            let dec: EwmacDecisionRecord = serde_json::from_str(&text)
                .map_err(|e| storage_err(format!("corrupt strategy_decisions row: {e}")))?;
            dec.validate()?;
            out.push(dec);
        }
        Ok(out)
    }

    /// Loads strategy decisions first written by `run_id`, in exact insertion order.
    pub fn load_strategy_decisions_for_run(
        &self,
        run_id: &str,
    ) -> DomainResult<Vec<EwmacDecisionRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT payload_json FROM strategy_decisions
                 WHERE first_run_id = ?1
                 ORDER BY rowid ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![run_id], |r| r.get::<_, String>(0))
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let text = item.map_err(storage_err)?;
            let dec: EwmacDecisionRecord = serde_json::from_str(&text)
                .map_err(|e| storage_err(format!("corrupt strategy_decisions row: {e}")))?;
            dec.validate()?;
            out.push(dec);
        }
        Ok(out)
    }

    /// Read-only raw reader for `validate-signals`: every version of derived daily bars for
    /// `(listing_id, day_boundary_utc, weekend_rule, algorithm_version)` with all calendar
    /// identities, ordered by `derived_bar_id ASC`. Deliberately does NOT apply `as_of`
    /// selection or `MAX(derived_bar_id)` collapsing; the validator selects versions itself.
    pub fn load_derived_daily_bar_versions_for_validation(
        &self,
        listing_id: &ListingId,
        day_boundary_utc: &str,
        weekend_rule: &str,
        algorithm_version: &str,
    ) -> DomainResult<Vec<StoredDerivedDailyBar>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT derived_bar_id, corrects, listing_id, trade_date, period_start, period_end,
                        price_basis, day_boundary_utc, weekend_rule, algorithm_version,
                        calendar_version, calendar_sha256,
                        open, high, low, close, volume, volume_kind, null_reasons_json,
                        data_quality, quality_reason, input_bar_count, expected_slot_count,
                        missing_hours_json, gap_basis, input_hash_sha256, received_at,
                        available_at, recorded_at
                 FROM derived_daily_bars
                 WHERE listing_id = ?1
                   AND day_boundary_utc = ?2
                   AND weekend_rule = ?3
                   AND algorithm_version = ?4
                 ORDER BY derived_bar_id ASC",
            )
            .map_err(storage_err)?;
        let raw_rows = stmt
            .query_map(
                params![
                    listing_id.as_str(),
                    day_boundary_utc,
                    weekend_rule,
                    algorithm_version
                ],
                |r| {
                    Ok((
                        (
                            r.get::<_, i64>(0)?,
                            r.get::<_, Option<i64>>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, String>(7)?,
                            r.get::<_, String>(8)?,
                            r.get::<_, String>(9)?,
                            r.get::<_, String>(10)?,
                            r.get::<_, String>(11)?,
                        ),
                        (
                            r.get::<_, Option<String>>(12)?,
                            r.get::<_, Option<String>>(13)?,
                            r.get::<_, Option<String>>(14)?,
                            r.get::<_, Option<String>>(15)?,
                            r.get::<_, Option<String>>(16)?,
                            r.get::<_, Option<String>>(17)?,
                            r.get::<_, String>(18)?,
                            r.get::<_, String>(19)?,
                            r.get::<_, Option<String>>(20)?,
                        ),
                        (
                            r.get::<_, i64>(21)?,
                            r.get::<_, i64>(22)?,
                            r.get::<_, String>(23)?,
                            r.get::<_, Option<String>>(24)?,
                            r.get::<_, String>(25)?,
                            r.get::<_, String>(26)?,
                            r.get::<_, String>(27)?,
                            r.get::<_, String>(28)?,
                        ),
                    ))
                },
            )
            .map_err(storage_err)?;
        let mut inputs_stmt = self
            .conn
            .prepare(
                "SELECT input_observation_id FROM derived_daily_bar_inputs
                 WHERE derived_bar_id = ?1
                 ORDER BY input_observation_id ASC",
            )
            .map_err(storage_err)?;

        let mut out = Vec::new();
        for item in raw_rows {
            let (
                (
                    id,
                    corrects,
                    lid,
                    td_s,
                    ps_s,
                    pe_s,
                    basis_s,
                    boundary,
                    rule,
                    alg,
                    cal_ver,
                    cal_sha,
                ),
                (o_s, h_s, l_s, c_s, v_s, vk_s, null_json, dq_s, quality_reason),
                (in_cnt, exp_cnt, miss_json, gap_basis, hash, rec_s, av_s, recd_s),
            ) = item.map_err(storage_err)?;
            let trade_date = NaiveDate::parse_from_str(&td_s, "%Y-%m-%d")
                .map_err(|e| storage_err(format!("invalid trade_date '{td_s}': {e}")))?;
            let price_basis = BarPriceBasis::parse(&basis_s)
                .ok_or_else(|| storage_err(format!("unknown price_basis '{basis_s}'")))?;
            let volume_kind = vk_s
                .as_deref()
                .map(|s| {
                    VolumeKind::parse(s)
                        .ok_or_else(|| storage_err(format!("unknown volume_kind '{s}'")))
                })
                .transpose()?;
            let data_quality = DataQuality::parse(&dq_s)
                .ok_or_else(|| storage_err(format!("unknown data_quality '{dq_s}'")))?;
            let null_reasons: Vec<String> = serde_json::from_str(&null_json)
                .map_err(|e| storage_err(format!("invalid null_reasons_json: {e}")))?;
            let missing_raw: Vec<String> = serde_json::from_str(&miss_json)
                .map_err(|e| storage_err(format!("invalid missing_hours_json: {e}")))?;
            let mut missing_hours_utc = Vec::with_capacity(missing_raw.len());
            for s in missing_raw {
                missing_hours_utc.push(parse_ts(&s)?);
            }
            let input_observation_ids: Vec<i64> = inputs_stmt
                .query_map(params![id], |r| r.get(0))
                .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                .map_err(storage_err)?;
            out.push(StoredDerivedDailyBar {
                derived_bar_id: id,
                corrects,
                listing_id: lid,
                trade_date,
                period_start: parse_ts(&ps_s)?,
                period_end: parse_ts(&pe_s)?,
                price_basis,
                day_boundary_utc: boundary,
                weekend_rule: rule,
                algorithm_version: alg,
                calendar_version: cal_ver,
                calendar_sha256: cal_sha,
                open: o_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                high: h_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                low: l_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                close: c_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                volume: v_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                volume_kind,
                null_reasons,
                data_quality,
                quality_reason,
                input_bar_count: in_cnt.max(0) as usize,
                expected_slot_count: exp_cnt.max(0) as usize,
                missing_hours_utc,
                gap_basis,
                input_hash_sha256: hash,
                input_observation_ids,
                received_at: parse_ts(&rec_s)?,
                available_at: parse_ts(&av_s)?,
                recorded_at: parse_ts(&recd_s)?,
            });
        }
        Ok(out)
    }

    /// Counts rows whose `available_at` is NULL (`P0B-07` point C: data with unknown time).
    /// Returns `(intraday_all, intraday_h1, derived_daily)`.
    pub fn count_null_available_at_rows(&self) -> DomainResult<(i64, i64, i64)> {
        let intraday_all: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM intraday_bars WHERE available_at IS NULL",
                [],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        let intraday_h1: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM intraday_bars
                 WHERE timeframe = 'H1' AND available_at IS NULL",
                [],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        let derived_daily: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM derived_daily_bars WHERE available_at IS NULL",
                [],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        Ok((intraday_all, intraday_h1, derived_daily))
    }

    /// Loads account decisions for `(strategy_id, instrument)` optionally filtered by `trial_hash_sha256`.
    pub fn load_strategy_account_decisions(
        &self,
        strategy_id: &str,
        instrument: &str,
        trial_hash_sha256: Option<&str>,
    ) -> DomainResult<Vec<EwmacAccountDecisionRecord>> {
        let sql = match trial_hash_sha256 {
            Some(_) => {
                "SELECT a.payload_json
                 FROM strategy_account_decisions AS a
                 JOIN strategy_decisions AS d ON d.signal_id = a.signal_id
                 WHERE d.strategy_id = ?1 AND UPPER(d.instrument) = UPPER(?2)
                   AND a.trial_hash_sha256 = ?3
                 ORDER BY a.rowid ASC"
            }
            None => {
                "SELECT a.payload_json
                 FROM strategy_account_decisions AS a
                 JOIN strategy_decisions AS d ON d.signal_id = a.signal_id
                 WHERE d.strategy_id = ?1 AND UPPER(d.instrument) = UPPER(?2)
                 ORDER BY a.rowid ASC"
            }
        };
        let mut stmt = self.conn.prepare(sql).map_err(storage_err)?;
        let rows = match trial_hash_sha256 {
            Some(th) => stmt
                .query_map(params![strategy_id, instrument, th], |r| {
                    r.get::<_, String>(0)
                })
                .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
                .map_err(storage_err)?,
            None => stmt
                .query_map(params![strategy_id, instrument], |r| r.get::<_, String>(0))
                .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
                .map_err(storage_err)?,
        };
        let mut out = Vec::with_capacity(rows.len());
        for text in rows {
            let rec: EwmacAccountDecisionRecord = serde_json::from_str(&text)
                .map_err(|e| storage_err(format!("corrupt strategy_account_decisions row: {e}")))?;
            rec.validate()?;
            out.push(rec);
        }
        Ok(out)
    }

    /// Loads account decisions first written by `run_id`, in exact insertion order.
    pub fn load_strategy_account_decisions_for_run(
        &self,
        run_id: &str,
    ) -> DomainResult<Vec<EwmacAccountDecisionRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT payload_json FROM strategy_account_decisions
                 WHERE first_run_id = ?1
                 ORDER BY rowid ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![run_id], |r| r.get::<_, String>(0))
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let text = item.map_err(storage_err)?;
            let rec: EwmacAccountDecisionRecord = serde_json::from_str(&text)
                .map_err(|e| storage_err(format!("corrupt strategy_account_decisions row: {e}")))?;
            rec.validate()?;
            out.push(rec);
        }
        Ok(out)
    }

    pub fn load_strategy_exit_events(&self, signal_id: &str) -> DomainResult<Vec<ExitEvent>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT event_json FROM strategy_exit_events
                 WHERE signal_id = ?1 ORDER BY event_seq ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![signal_id], |r| r.get::<_, String>(0))
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let text = item.map_err(storage_err)?;
            out.push(
                serde_json::from_str(&text)
                    .map_err(|e| storage_err(format!("corrupt strategy_exit_events row: {e}")))?,
            );
        }
        Ok(out)
    }

    pub fn load_strategy_exit_event_journal(
        &self,
        signal_id: &str,
    ) -> DomainResult<Vec<ExitEventJournalEntry>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT journal_seq, event_id, event_seq, contract_version, event_json,
                        payload_hash_sha256, disposition, rejection_reason, rejection_expected,
                        rejection_actual, detail, received_at
                 FROM strategy_exit_event_journal
                 WHERE signal_id = ?1 ORDER BY journal_seq ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![signal_id], |r| {
                Ok((
                    (
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ),
                    (
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, Option<i64>>(8)?,
                        r.get::<_, Option<i64>>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, String>(11)?,
                    ),
                ))
            })
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let (
                (journal_seq, event_id, event_seq, contract_version, event_json, payload_hash),
                (disp_s, rej_s, rej_exp, rej_act, detail, rec_s),
            ) = item.map_err(storage_err)?;
            let disposition =
                parse_strategy_journal_disposition(&disp_s, rej_s.as_deref(), rej_exp, rej_act)?;
            out.push(ExitEventJournalEntry {
                journal_seq,
                signal_id: signal_id.to_string(),
                event_id,
                event_seq: event_seq as u64,
                contract_version,
                event_json,
                payload_hash_sha256: payload_hash,
                disposition,
                detail,
                received_at: utc_from_text(&rec_s).map_err(storage_err)?,
            });
        }
        Ok(out)
    }

    pub fn load_strategy_exit_event_failures(
        &self,
        prior_signal_id: &str,
    ) -> DomainResult<Vec<ExitEventFailureRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT payload_json FROM strategy_exit_event_failures
                 WHERE prior_signal_id = ?1 ORDER BY rowid ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![prior_signal_id], |r| r.get::<_, String>(0))
            .map_err(storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let text = item.map_err(storage_err)?;
            let rec: ExitEventFailureRecord = serde_json::from_str(&text).map_err(|e| {
                storage_err(format!("corrupt strategy_exit_event_failures row: {e}"))
            })?;
            rec.validate()?;
            out.push(rec);
        }
        Ok(out)
    }

    /// Read-only counts of legacy tables that Option B strategy storage must never write to (`M39`).
    pub fn ewmac_legacy_table_counts(&self) -> DomainResult<BTreeMap<String, i64>> {
        let mut out = BTreeMap::new();
        for table in [
            "evaluated_research_records",
            "research_decision_records",
            "exit_events",
            "exit_event_journal",
            "saksi_evidence_ledger",
        ] {
            let count: i64 = self
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .map_err(storage_err)?;
            out.insert(table.to_string(), count);
        }
        Ok(out)
    }

    /// Current applied SQLite schema version (`schema_migrations`).
    pub fn current_schema_version(&self) -> DomainResult<i64> {
        self.conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .map_err(storage_err)
    }
}

/// Test-only helper (mirrors `seed_pre_0010_database_with_legacy_job`): creates a brand-new
/// schema-v15 database containing a legacy Option A `job_reports` row (`demo_synthetic_v1`) so
/// integration tests can prove v15 -> v16 upgrade and non-reading of Option A reports as state.
/// Refuses any existing file.
#[doc(hidden)]
pub fn seed_legacy_v15_option_a_db_for_test(path: &std::path::Path) -> DomainResult<()> {
    if path.exists() {
        return Err(DomainError::ValidationError(format!(
            "refusing to seed existing database '{}'",
            path.display()
        )));
    }
    let mut conn = Connection::open(path).map_err(storage_err)?;
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
        .map_err(storage_err)?;
    crate::migrations::migrate(&mut conn, &crate::migrations::MIGRATIONS[..15])
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    let h64 = "a".repeat(64);
    let legacy_finding = serde_json::json!([
        "EWMAC_REPORT_PAYLOAD_V1:{\"storage_profile\":\"demo_synthetic_v1\",\"calendar_sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"decisions\":[{\"signal_id\":\"fake-opt-a-sig\",\"decision_time\":\"2025-01-24T00:00:00Z\"}]}"
    ])
    .to_string();
    let legacy_report_json = serde_json::json!({
        "report_id": "rep-legacy-opt-a",
        "job_id": "job-legacy-option-a-report",
        "producer": "aiges-worker-ewmac-v0.1.0",
        "schema_version": "report-v1",
        "scope": {
            "market": "forex",
            "instruments": ["*"],
            "team": "demo-research",
            "role": "run-ewmac",
            "priority": 0,
            "priority_reason": "legacy",
            "requester": "cli:owner"
        },
        "generated_at": "2026-12-28T00:00:00.000000Z",
        "decision_time": "2025-01-24T00:00:00.000000Z",
        "findings": [
            "EWMAC_REPORT_PAYLOAD_V1:{\"storage_profile\":\"demo_synthetic_v1\"}"
        ],
        "supporting_evidence": [],
        "opposing_evidence": [],
        "limitations": [],
        "source_refs": ["legacy"],
        "reason": "legacy option A",
        "payload_hash_sha256": h64,
        "supersedes": null
    })
    .to_string();
    conn.execute(
        "INSERT INTO jobs
         (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
          idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
          max_attempts, attempt_count, status, result_ref)
         VALUES ('job-legacy-option-a-report', 'run_ewmac_strategy', 'job-contract-v2', '{}', 0, '[]',
                 'idem-legacy-opt-a', ?1, '{}', '2026-12-28T00:00:00.000000Z',
                 60, 1, 1, 'SUCCEEDED', 'rep-legacy-opt-a')",
        params![h64],
    )
    .map_err(storage_err)?;
    conn.execute(
        "INSERT INTO job_reports
         (report_id, job_id, producer, schema_version, scope_json, generated_at,
          decision_time, findings_json, supporting_evidence_json, opposing_evidence_json,
          limitations_json, source_refs_json, reason, payload_hash_sha256, report_json)
         VALUES ('rep-legacy-opt-a', 'job-legacy-option-a-report', 'aiges-worker-ewmac-v0.1.0',
                 'report-v1', '{}', '2026-12-28T00:00:00.000000Z', '2025-01-24T00:00:00.000000Z',
                 ?1, '[]', '[]', '[]', '[]', 'legacy option A', ?2, ?3)",
        params![legacy_finding, h64, legacy_report_json],
    )
    .map_err(storage_err)?;
    Ok(())
}
