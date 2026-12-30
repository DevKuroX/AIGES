//! AIGES persistent SQLite market and execution safety store.
#![cfg_attr(
    not(feature = "test-support"),
    doc = r#"
`begin_order_submission` (without a pre-send baseline snapshot) is gated behind
`test-support` (`P21-02-A6`); production callers must use `begin_order_submission_with_baseline`:

```compile_fail
use aiges_domain::Clock;
use aiges_storage::SqliteMarketStore;

fn misuse(store: &mut SqliteMarketStore, clock: &dyn Clock) {
    let _ = store.begin_order_submission("ord-1", "engine", clock);
}
```
"#
)]

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use aiges_domain::{
    decimal_from_canonical_text, decimal_legacy_debug_text, decimal_to_canonical_text,
    Availability, CanonicalInstrumentId, ContractType, CorporateActionEvent, CorporateActionType,
    DailyBar, DataQuality, Decimal, DomainError, DomainResult, EvaluatedResearchRecord, IndexBar,
    InstrumentRegistration, Isin, ListingId, MarketProfileDerivation, PriceAdjustmentBasis,
    ProvenanceRecord, QuarantineRecord, RawArtifact, SaksiReport, SaksiTradeResult, Symbol,
    TimestampSet, TradingStateEvent, VenueCalendar, VenueCalendarDay, VenueCalendarSession,
    VenueId, VenueSegment,
};
use aiges_domain::{utc_from_text, utc_to_text};
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, ToSql, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod api_auth;
pub mod api_read;
mod derived_bars;
mod ewmac;
mod execution_safety;
mod exit_events;
mod intraday;
mod jobs;
mod migrations;
mod raw_payloads;
pub mod registry;
mod saksi_ledger;
mod saksi_versions;
mod teams;
mod tick_segments;
pub use api_auth::{
    add_api_device, api_device_is_revoked, append_api_command_event, authenticate_api_device_token,
    find_api_command_events_by_reason_prefix, hash_api_device_token, list_api_command_events,
    list_api_devices, list_kill_switch_account_scopes_from_path, open_api_write_store,
    revoke_api_device, ApiCommandEventRecord, ApiDeviceRecord, ApiDeviceSummary,
};
pub use derived_bars::{
    DerivedDailyPersistOutcome, NewDerivedDailyBar, StoredDerivedDailyBar,
    StoredIntradayBarVersion, DERIVED_CALENDAR_NOT_APPLICABLE, DERIVED_CALENDAR_UNKNOWN,
    DERIVED_DAILY_CANONICAL_DIGEST_VERSION, DERIVED_DAILY_FULL_DIGEST_VERSION,
    DERIVED_DAILY_MARKET_DATA_DIGEST_VERSION,
};
pub use ewmac::{
    seed_legacy_v15_option_a_db_for_test, validate_single_calendar_sha, IntradayH1RunCache,
    NewStrategyRun, NewStrategyTrial, RealForwardStrategyRunCommit, StagedStrategyCommit,
    StoredIntradayBarWithOrigin, StoredStrategyRun, StoredStrategyRunOutcome, StoredStrategyTrial,
    StrategyRunCommit,
};
pub use execution_safety::{
    inspect_kill_switch_status_from_path, IssuedAuthorizationToken, NewReconciliationFinding,
    OrderSummaryRecord, PositionAckKind, PositionAckRequest, PositionCloseGateOutcome,
    PositionCloseSummaryRecord, PositionStopLossChangeRecord, RecordEquityOutcome,
    StopLossChangeState, SubmissionGateOutcome, TrackedAigesPosition,
};
pub use exit_events::{ExitEventJournalEntry, ExitEventRecordOutcome};
pub use intraday::{
    BackfillCheckpoint, IntradayInstrumentSummary, IntradayPagePersistOutcome,
    IntradaySpreadSummary, StoredIntradayRow, INTRADAY_DB_CANONICAL_DIGEST_VERSION,
    INTRADAY_DB_MARKET_DATA_DIGEST_VERSION, INTRADAY_INSTRUMENT_CANONICAL_DIGEST_VERSION,
    INTRADAY_INSTRUMENT_MARKET_DATA_DIGEST_VERSION,
};
pub use jobs::{CancelOutcome, FinishOutcome, SubmitJobResult};
pub use raw_payloads::{
    encode_single_entry_zip_deflate, mask_locator_account_ids, raw_payload_relative_path,
    read_and_verify_raw_payload, read_single_zip_entry_utf8, sha256_hex_bytes,
    write_raw_payload_file, RawPayloadPageRecord, RawPayloadRecord, StoredRawPayloadPage,
};
pub use registry::{
    load_listing_registry_as_of, load_market_profile_as_of, persist_registry_profile_bundle,
    PersistRegistryOutcome,
};
pub use saksi_ledger::{
    saksi_fill_results_digest, SaksiDataOrigin, SaksiFillClosure, SaksiFillCohort, SaksiFillResult,
    SaksiFillRun, SaksiFillRunState, SaksiFillSignal, SaksiFillStoredResult,
    SaksiLedgerIntegrityReport, SaksiResultKey, SaksiSignalDecision, SAKSI_FILL_DIGEST_VERSION,
    SAKSI_PRICE_RECORD_DIR,
};
pub use saksi_versions::{
    hash_daily_bar_version, hash_daily_bar_versions, pick_version_known_at,
    select_daily_bar_versions_as_of, select_daily_bars_as_of, select_daily_bars_for_simulation,
    DailyBarChain, DailyBarVersion, DailyBarVersionTable, DecisionBarsHasher, ListingBarChains,
    SaksiDecisionPriceSnapshot, SaksiRunEvidenceRecord, SaksiRunPriceVersionRecord,
    SimulationBarSelection, SAKSI_PRICE_VERSION_RULE_V1,
};
use saksi_versions::{insert_saksi_price_versions_tx, load_decision_price_snapshots_conn};
pub use teams::{
    JobAdmissionAuditEntry, ResearchJobSubmitOutcome, TeamLifecycleEvent,
    ADMISSION_REJECT_IDEMPOTENCY_CONFLICT,
};
pub use tick_segments::{
    checksum_stored_ticks_v1, checksum_stored_ticks_v2, read_atks_segment_file, verify_atks_bytes,
    StartupScanReport, StoredTick, TickGapEventRow, TickRejectionRow, ATKS_FORMAT_VERSION_V1,
    ATKS_FORMAT_VERSION_V2, ATKS_HEADER_LEN, ATKS_MAGIC, ATKS_MAGIC_V2,
};

fn opt_ts(v: &Option<DateTime<Utc>>) -> Option<String> {
    v.as_ref().map(utc_to_text)
}

fn parse_ts(v: &str) -> DomainResult<DateTime<Utc>> {
    utc_from_text(v).map_err(|e| DomainError::StorageError(e.to_string()))
}

fn parse_opt_ts(v: Option<String>) -> DomainResult<Option<DateTime<Utc>>> {
    v.as_deref().map(parse_ts).transpose()
}

fn parse_date_text(v: &str) -> DomainResult<NaiveDate> {
    NaiveDate::parse_from_str(v, "%Y-%m-%d")
        .map_err(|e| DomainError::StorageError(format!("invalid calendar date '{v}': {e}")))
}

fn dec_text(value: Decimal) -> String {
    decimal_to_canonical_text(&value)
}

fn opt_dec_text(value: Option<Decimal>) -> Option<String> {
    value.map(|v| decimal_to_canonical_text(&v))
}

fn parse_dec(raw: &str) -> DomainResult<Decimal> {
    decimal_from_canonical_text(raw)
}

fn parse_opt_dec(raw: Option<String>) -> DomainResult<Option<Decimal>> {
    raw.as_deref().map(parse_dec).transpose()
}

fn contract_type_text(contract_type: &ContractType) -> String {
    match contract_type {
        ContractType::Spot => "spot".to_string(),
        ContractType::Cfd => "cfd".to_string(),
        ContractType::Future => "future".to_string(),
        ContractType::Other(raw) => raw.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageReadbackSummary {
    pub ingestion_runs: usize,
    pub raw_artifacts: usize,
    pub instruments_total: usize,
    pub instruments_with_isin: usize,
    pub daily_bars_total: usize,
    pub daily_bars_with_open: usize,
    pub daily_bars_missing_open: usize,
    pub index_bars_total: usize,
    pub corporate_actions_total: usize,
    pub corporate_actions_post_ex_revisions: usize,
    #[serde(default)]
    pub corporate_actions_repeated_rows: usize,
    pub trading_state_events_total: usize,
    #[serde(default)]
    pub trading_state_events_repeated_rows: usize,
    pub quarantine_total: usize,
    #[serde(default)]
    pub quarantine_repeated_rows: usize,
    pub quarantine_by_reason: BTreeMap<String, usize>,
    pub db_canonical_digest_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredBarSample {
    pub source_product: String,
    pub trade_date: String,
    pub board: String,
    pub ticker: String,
    pub isin: Option<String>,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub volume: Option<i64>,
    pub availability: Option<String>,
    pub availability_note: Option<String>,
    pub data_quality: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaksiPersistOutcome {
    Inserted,
    DuplicateIdentical,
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

fn canonical_json_hash(value: &serde_json::Value) -> DomainResult<String> {
    let canonical = serde_json::to_string(&canonicalize_json(value))
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    Ok(hex::encode(hasher.finalize()))
}

fn evidence_payload_hash(payload_json: &str) -> DomainResult<String> {
    let mut value: serde_json::Value =
        serde_json::from_str(payload_json).map_err(|e| DomainError::StorageError(e.to_string()))?;
    // `received_at` is wall-clock ingestion metadata, not simulated evidence.
    // Excluding it makes a deterministic replay retry idempotent while every
    // decision, outcome, audit snapshot, and economic field remains hashed.
    if let Some(snapshot) = value
        .get_mut("pre_signal_snapshot")
        .and_then(|v| v.as_object_mut())
    {
        snapshot.remove("received_at");
    }
    canonical_json_hash(&value)
}

/// Shared idempotent insert for `quarantine_records` (`P0A-18`, `AUD-P0-STORAGE-15`).
/// Assigns 1-based `occurrence` per identical content tuple within a single batch so legitimate
/// intra-batch duplicates stay separate while re-ingests are skipped via `idx_quarantine_records_natural`.
/// Returns the number of rows actually inserted.
pub(crate) fn insert_quarantine_records_tx(
    tx: &rusqlite::Transaction<'_>,
    run_id: &str,
    quarantine: &[QuarantineRecord],
) -> DomainResult<usize> {
    if quarantine.is_empty() {
        return Ok(0);
    }
    let mut stmt = tx
        .prepare(
            "INSERT INTO quarantine_records
             (run_id, source_product, source_file, record_locator, symbol,
              severity, reason, detail, raw_excerpt, occurrence)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10
             WHERE NOT EXISTS (
                 SELECT 1 FROM quarantine_records
                 WHERE run_id = ?1
                   AND source_product = ?2
                   AND source_file = ?3
                   AND record_locator = ?4
                   AND COALESCE(symbol, x'00') = COALESCE(?5, x'00')
                   AND severity = ?6
                   AND reason = ?7
                   AND detail = ?8
                   AND raw_excerpt = ?9
                   AND occurrence = ?10
             )",
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    type QuarantineKey<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        Option<&'a str>,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
    );
    let mut occurrences: HashMap<QuarantineKey<'_>, i64> = HashMap::new();
    let mut inserted = 0usize;
    for q in quarantine {
        let key = (
            run_id,
            q.source_product.as_str(),
            q.source_file.as_str(),
            q.record_locator.as_str(),
            q.symbol.as_deref(),
            q.severity.as_str(),
            q.reason.as_str(),
            q.detail.as_str(),
            q.raw_excerpt.as_str(),
        );
        let occ = occurrences.entry(key).or_insert(0);
        *occ += 1;
        inserted += stmt
            .execute(params![
                run_id,
                q.source_product,
                q.source_file,
                q.record_locator,
                q.symbol,
                q.severity.as_str(),
                q.reason.as_str(),
                q.detail,
                q.raw_excerpt,
                *occ,
            ])
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
    }
    Ok(inserted)
}

/// Set on every connection. Without `recursive_triggers`, SQLite does not run the
/// append-only `BEFORE DELETE` triggers for the delete inside `INSERT OR REPLACE`.
const CONNECTION_PRAGMAS: &str = "PRAGMA foreign_keys = ON; PRAGMA recursive_triggers = ON;";

/// How an incoming observation relates to the stored versions of the same key.
enum ObservationVersion {
    First,
    Correction { corrects: i64 },
    Duplicate,
}

/// Classifies one incoming observation (ARCHITECTURE Bab 7.6). `versions` returns
/// `(observation_id, received_at, same_values)` of the stored versions, newest first.
/// Different values become a correction of the newest version and are never dropped.
/// Revision order follows `observation_id` so a backwards PC clock step never fails a job
/// (AUD-P0-STORAGE-25).
fn observation_version(
    versions: &mut rusqlite::Statement<'_>,
    key_and_values: &[&dyn ToSql],
    received_at: &DateTime<Utc>,
) -> DomainResult<ObservationVersion> {
    let stored = versions
        .query_map(key_and_values, |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    let Some((newest_id, newest_received_at_raw, same_as_newest)) = stored.first() else {
        return Ok(ObservationVersion::First);
    };
    // Re-ingesting the current latest version is always a duplicate regardless of clock.
    if *same_as_newest {
        return Ok(ObservationVersion::Duplicate);
    }
    // Compare at stored microsecond precision so replaying an in-memory delivery with
    // sub-microsecond nanoseconds does not create a false correction (N3).
    let incoming_us = received_at.timestamp_micros();
    let newest_us = parse_ts(newest_received_at_raw)?.timestamp_micros();
    // Re-ingesting an older stored delivery with its exact stored timestamp (distinct from
    // newest) is a replay duplicate. A -> B -> A within the exact same microsecond
    // (`stored_us == newest_us`) is kept as a new revision (N4), and a changed value with an
    // older clock timestamp is recorded as a new revision ordered by `observation_id` (N2).
    for (_, stored_received_at_raw, same) in stored.iter().skip(1) {
        if !*same {
            continue;
        }
        let stored_us = parse_ts(stored_received_at_raw)?.timestamp_micros();
        if stored_us == incoming_us && stored_us != newest_us {
            return Ok(ObservationVersion::Duplicate);
        }
    }
    Ok(ObservationVersion::Correction {
        corrects: *newest_id,
    })
}

/// Appends the decision content unless the same content is already stored for the signal.
/// Returns the id of the record that holds exactly this content.
fn insert_decision_record(
    conn: &Connection,
    rec: &EvaluatedResearchRecord,
    payload_json: &str,
) -> DomainResult<String> {
    let storage_err = |e: rusqlite::Error| DomainError::StorageError(e.to_string());
    let value =
        serde_json::from_str(payload_json).map_err(|e| DomainError::StorageError(e.to_string()))?;
    let hash = canonical_json_hash(&value)?;
    let stored: Vec<(String, Option<String>, String)> = conn
        .prepare_cached(
            "SELECT record_id, payload_hash_sha256, payload_json FROM research_decision_records
             WHERE signal_id = ?1 AND (payload_hash_sha256 = ?2 OR payload_hash_sha256 IS NULL)
             ORDER BY record_seq",
        )
        .and_then(|mut stmt| {
            stmt.query_map(params![rec.research.signal_id, hash], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect()
        })
        .map_err(storage_err)?;
    for (record_id, stored_hash, stored_payload) in stored {
        // Records copied by migration 0009 have no stored hash; compare their content.
        let same = stored_hash.is_some()
            || serde_json::from_str(&stored_payload)
                .is_ok_and(|v| canonical_json_hash(&v).is_ok_and(|h| h == hash));
        if same {
            return Ok(record_id);
        }
    }
    let record_id = format!("decision-{hash}");
    conn.execute(
        "INSERT INTO research_decision_records
         (record_id, signal_id, research_decision, risk_decision, event_decision, payload_json,
          payload_hash_sha256, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            record_id,
            rec.research.signal_id,
            rec.research.research_decision.as_str(),
            rec.risk.risk_decision.as_str(),
            rec.event.event_decision.as_str(),
            payload_json,
            hash,
            utc_to_text(&Utc::now()),
        ],
    )
    .map_err(storage_err)?;
    Ok(record_id)
}

const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(5_000);
/// A database whose schema is not yet current may still be prepared by another process
/// (migrations on a slow disk); opening waits this long instead of `BUSY_TIMEOUT`.
const OPEN_PREPARE_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
const OPEN_CONTENTION_SLEEP: std::time::Duration = std::time::Duration::from_millis(2);

fn is_busy_or_locked(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(e, _)
            if matches!(
                e.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) || e.extended_code == rusqlite::ffi::SQLITE_PROTOCOL
    )
}

/// Reads whether the schema is already at this binary's latest version. Only plain `SELECT`s
/// are issued, so an existing database is neither written nor have its journal mode changed.
/// Transient lock contention is retried until `deadline` because a database that is still
/// being prepared by another process may briefly hold an exclusive lock.
fn schema_is_current(
    conn: &Connection,
    migrations: &[migrations::Migration],
    deadline: std::time::Instant,
) -> DomainResult<bool> {
    let binary_max = migrations.len() as i64;
    loop {
        let probe = (|| -> Result<bool, rusqlite::Error> {
            let has_version_table: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='schema_migrations'",
                [],
                |r| r.get(0),
            )?;
            if has_version_table == 0 {
                return Ok(false);
            }
            let max_version: Option<i64> =
                conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })?;
            Ok(max_version.is_some_and(|v| v >= binary_max))
        })();
        match probe {
            Ok(current) => return Ok(current),
            Err(e) if is_busy_or_locked(&e) && std::time::Instant::now() < deadline => {
                std::thread::sleep(OPEN_CONTENTION_SLEEP);
            }
            Err(e) => return Err(DomainError::StorageError(e.to_string())),
        }
    }
}

/// Checks for a versionless legacy database while holding an `IMMEDIATE` lock (without writing
/// or changing journal mode), retrying transient lock contention up to `timeout`.
fn refuse_versionless_legacy_under_lock(
    conn: &mut Connection,
    path: &Path,
    timeout: std::time::Duration,
) -> DomainResult<()> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match conn.transaction_with_behavior(TransactionBehavior::Immediate) {
            Ok(tx) => {
                let has_version_table = migrations::table_exists(&tx, "schema_migrations")
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                if !has_version_table
                    && migrations::has_user_objects(&tx)
                        .map_err(|e| DomainError::StorageError(e.to_string()))?
                {
                    // Dropping `tx` without writing leaves the legacy database file and its
                    // journal mode completely untouched.
                    return Err(DomainError::StorageError(format!(
                        "database '{}' has no schema_migrations table (versionless legacy schema, including legacy REAL decimal schema): refusing to auto-adopt or modify it; back it up and delete it manually, or recreate it as a new database for T0-15 versioned migrations",
                        path.display()
                    )));
                }
                return Ok(());
            }
            Err(e) if is_busy_or_locked(&e) && std::time::Instant::now() < deadline => {
                std::thread::sleep(OPEN_CONTENTION_SLEEP);
            }
            Err(e) => return Err(DomainError::StorageError(e.to_string())),
        }
    }
}

/// Switches a file-backed database to WAL mode, waiting up to `timeout` when concurrent
/// first-openers contend on the initial DELETE -> WAL transition (AUD-P0-STORAGE-14).
fn enable_wal_mode(
    conn: &Connection,
    path: &Path,
    timeout: std::time::Duration,
) -> DomainResult<()> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0)) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => return Ok(()),
            Ok(mode) => {
                if std::time::Instant::now() < deadline {
                    std::thread::sleep(OPEN_CONTENTION_SLEEP);
                    continue;
                }
                return Err(DomainError::StorageError(format!(
                    "database '{}' journal_mode is '{mode}', expected WAL",
                    path.display()
                )));
            }
            Err(e) if is_busy_or_locked(&e) && std::time::Instant::now() < deadline => {
                std::thread::sleep(OPEN_CONTENTION_SLEEP);
            }
            Err(e) => return Err(DomainError::StorageError(e.to_string())),
        }
    }
}

pub struct SqliteMarketStore {
    conn: Connection,
    data_dir: Option<PathBuf>,
    h1_read_queries: Cell<usize>,
    pending_strategy_commits: BTreeMap<(aiges_domain::JobId, u32), StagedStrategyCommit>,
}

impl SqliteMarketStore {
    pub(crate) fn record_h1_read_query(&self) {
        self.h1_read_queries.set(self.h1_read_queries.get() + 1);
    }

    /// Number of SQL queries against `intraday_bars` for timeframe `H1` executed on this store
    /// since open or last [`Self::reset_h1_read_query_count`] (P0B-06-A9).
    pub fn h1_read_query_count(&self) -> usize {
        self.h1_read_queries.get()
    }

    pub fn reset_h1_read_query_count(&self) {
        self.h1_read_queries.set(0);
    }

    pub fn open(path: &Path) -> DomainResult<Self> {
        let data_dir = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                std::fs::create_dir_all(parent)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                parent.to_path_buf()
            }
            _ => PathBuf::from("."),
        };
        let mut conn =
            Connection::open(path).map_err(|e| DomainError::StorageError(e.to_string()))?;
        // The engine daemon holds the single writer connection (ADR-037); short operator
        // CLI calls (e.g. `submit-job` enqueuing a job) may briefly contend with its poll
        // transactions. Wait up to 5s for the lock instead of failing immediately.
        conn.busy_timeout(BUSY_TIMEOUT)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        // A fresh or not-yet-current database may be in the middle of being prepared by
        // another process (AUD-P0-STORAGE-32). The read-only probe decides the wait budget:
        // not-current schemas get up to 60s for the legacy check, WAL switch, and migrations;
        // an already-current database keeps the short 5s wait. The probe never writes or
        // changes the journal mode.
        let probe_deadline = std::time::Instant::now() + OPEN_PREPARE_WAIT;
        let schema_current = schema_is_current(&conn, migrations::MIGRATIONS, probe_deadline)?;
        let open_timeout = if schema_current {
            BUSY_TIMEOUT
        } else {
            OPEN_PREPARE_WAIT
        };
        if !schema_current {
            conn.busy_timeout(open_timeout)
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
        }
        // Versionless legacy databases are refused before any schema or journal-mode
        // change, while holding an IMMEDIATE lock so concurrent first-openers never see
        // a split snapshot between `table_exists` and `has_user_objects`.
        refuse_versionless_legacy_under_lock(&mut conn, path, open_timeout)?;
        enable_wal_mode(&conn, path, open_timeout)?;
        conn.execute_batch(CONNECTION_PRAGMAS)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        migrations::migrate(&mut conn, migrations::MIGRATIONS)
            .map_err(|e| DomainError::StorageError(format!("schema migration failed: {e}")))?;
        // Restore the normal per-statement lock wait for the opened connection.
        conn.busy_timeout(BUSY_TIMEOUT)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(Self {
            conn,
            data_dir: Some(data_dir),
            h1_read_queries: Cell::new(0),
            pending_strategy_commits: BTreeMap::new(),
        })
    }

    /// Opens an existing database for reading only: a missing path is an error and creates
    /// nothing, and a database on another schema version is refused instead of migrated.
    /// The database file is not changed, but SQLite may leave its `-wal` and `-shm` files
    /// beside it. All reads share one snapshot until the store is dropped.
    pub fn open_existing_read_only(path: &Path) -> DomainResult<Self> {
        let storage_error = |e: rusqlite::Error| DomainError::StorageError(e.to_string());
        if !path.is_file() {
            return Err(DomainError::StorageError(format!(
                "database '{}' does not exist",
                path.display()
            )));
        }
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(storage_error)?;
        conn.busy_timeout(std::time::Duration::from_millis(5_000))
            .map_err(storage_error)?;
        conn.execute_batch("BEGIN").map_err(storage_error)?;
        migrations::require_current(&conn, migrations::MIGRATIONS).map_err(|e| {
            DomainError::StorageError(format!("cannot read database '{}': {e}", path.display()))
        })?;
        let data_dir = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        };
        Ok(Self {
            conn,
            data_dir: Some(data_dir),
            h1_read_queries: Cell::new(0),
            pending_strategy_commits: BTreeMap::new(),
        })
    }

    pub fn open_in_memory() -> DomainResult<Self> {
        let mut conn =
            Connection::open_in_memory().map_err(|e| DomainError::StorageError(e.to_string()))?;
        conn.execute_batch(CONNECTION_PRAGMAS)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        migrations::migrate(&mut conn, migrations::MIGRATIONS)
            .map_err(|e| DomainError::StorageError(format!("schema migration failed: {e}")))?;
        Ok(Self {
            conn,
            data_dir: None,
            h1_read_queries: Cell::new(0),
            pending_strategy_commits: BTreeMap::new(),
        })
    }

    /// Opens an in-memory SQLite database paired with an explicit `data_dir` for raw payload
    /// persistence (required by backfill jobs; `open_in_memory()` without a folder fails closed).
    pub fn open_in_memory_with_data_dir(data_dir: &Path) -> DomainResult<Self> {
        std::fs::create_dir_all(data_dir).map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut store = Self::open_in_memory()?;
        store.data_dir = Some(data_dir.to_path_buf());
        Ok(store)
    }

    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    pub fn require_data_dir(&self) -> DomainResult<&Path> {
        self.data_dir.as_deref().ok_or_else(|| {
            DomainError::StorageError(
                "in-memory SQLite store has no data_dir for raw payload persistence; open a file-backed DB or use open_in_memory_with_data_dir".to_string(),
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn persist_ingestion(
        &mut self,
        provenance: &ProvenanceRecord,
        artifacts: &[RawArtifact],
        instruments: &[InstrumentRegistration],
        daily_bars: &[DailyBar],
        index_bars: &[IndexBar],
        corporate_actions: &[CorporateActionEvent],
        trading_states: &[TradingStateEvent],
        quarantine: &[QuarantineRecord],
    ) -> DomainResult<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        // One storage instant for every record of this batch (ARCHITECTURE Bab 7.5 `recorded_at`).
        let recorded_now = Utc::now();

        let lim_json = serde_json::to_string(&provenance.explicit_limitations)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let existing_digest: Option<String> = tx
            .query_row(
                "SELECT canonical_digest_sha256 FROM ingestion_runs WHERE run_id = ?1",
                params![provenance.run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        match existing_digest {
            Some(ref d) if d == &provenance.canonical_digest_sha256 => {
                // Keep existing ingestion_runs row untouched (preserves original started_at).
            }
            Some(existing) => {
                return Err(DomainError::StorageError(format!(
                    "ingestion_runs conflict for run_id '{}': stored digest '{}' != incoming '{}'",
                    provenance.run_id, existing, provenance.canonical_digest_sha256
                )));
            }
            None => {
                tx.execute(
                    "INSERT INTO ingestion_runs
                     (run_id, pipeline_version, origin_class, started_at, artifact_count, canonical_digest_sha256, limitations_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        provenance.run_id,
                        provenance.pipeline_version,
                        provenance.origin_class.as_str(),
                        utc_to_text(&provenance.started_at),
                        provenance.artifact_count as i64,
                        provenance.canonical_digest_sha256,
                        lim_json
                    ],
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO raw_artifacts
                     (artifact_id, run_id, provider, source_product, file_name, file_size_bytes,
                      sha256_hex, origin_class, schema_version, received_at, limitations_json)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11
                     WHERE NOT EXISTS (
                         SELECT 1 FROM raw_artifacts
                         WHERE run_id = ?2
                           AND artifact_id = ?1
                     )",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for a in artifacts {
                let a_lim = serde_json::to_string(&a.limitations)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    a.artifact_id,
                    provenance.run_id,
                    a.provider,
                    a.source_product,
                    a.file_name,
                    a.file_size_bytes as i64,
                    a.sha256_hex,
                    a.origin_class.as_str(),
                    a.schema_version,
                    utc_to_text(&a.received_at),
                    a_lim
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut venue_stmt = tx
                .prepare(
                    "INSERT INTO venues (venue_id) VALUES (?1)
                     ON CONFLICT(venue_id) DO NOTHING",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut provider_stmt = tx
                .prepare(
                    "INSERT INTO providers (provider_id) VALUES (?1)
                     ON CONFLICT(provider_id) DO NOTHING",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut canonical_stmt = tx
                .prepare(
                    "INSERT INTO canonical_instruments
                     (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(canonical_instrument_id) DO UPDATE SET
                        market_class = excluded.market_class,
                        underlying = excluded.underlying,
                        isin = COALESCE(excluded.isin, canonical_instruments.isin),
                        external_ids_json = excluded.external_ids_json",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut listing_stmt = tx
                .prepare(
                    "INSERT INTO listings
                     (listing_id, canonical_instrument_id, venue_id, provider_id, symbol,
                      venue_segment, price_currency, settlement_currency, contract_type,
                      valid_from, valid_to, name, isin, issuer_id, ipo_price, listed_shares,
                      tradeable_shares, delisting_or_maturity_date, source_product)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                             ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
                     ON CONFLICT(listing_id) DO UPDATE SET
                        canonical_instrument_id = excluded.canonical_instrument_id,
                        venue_id = excluded.venue_id,
                        provider_id = excluded.provider_id,
                        symbol = excluded.symbol,
                        venue_segment = excluded.venue_segment,
                        price_currency = excluded.price_currency,
                        settlement_currency = excluded.settlement_currency,
                        contract_type = excluded.contract_type,
                        valid_from = excluded.valid_from,
                        valid_to = excluded.valid_to,
                        name = excluded.name,
                        isin = excluded.isin,
                        issuer_id = excluded.issuer_id,
                        ipo_price = excluded.ipo_price,
                        listed_shares = excluded.listed_shares,
                        tradeable_shares = excluded.tradeable_shares,
                        delisting_or_maturity_date = excluded.delisting_or_maturity_date,
                        source_product = excluded.source_product",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for inst in instruments {
                let external_ids_json = serde_json::to_string(&inst.instrument.external_ids)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                venue_stmt
                    .execute(params![inst.listing.venue_id.as_str()])
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                provider_stmt
                    .execute(params![inst.listing.provider_id.as_str()])
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                canonical_stmt
                    .execute(params![
                        inst.instrument.canonical_instrument_id.as_str(),
                        inst.instrument.market_class.as_str(),
                        inst.instrument.underlying.as_ref().map(|u| u.as_str()),
                        inst.isin().map(|i| i.as_str()),
                        external_ids_json,
                    ])
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                listing_stmt
                    .execute(params![
                        inst.listing.listing_id.as_str(),
                        inst.listing.canonical_instrument_id.as_str(),
                        inst.listing.venue_id.as_str(),
                        inst.listing.provider_id.as_str(),
                        inst.symbol().as_str(),
                        inst.segment().map(|s| s.as_str()).unwrap_or(""),
                        inst.listing.price_currency.as_str(),
                        inst.listing.settlement_currency.as_str(),
                        contract_type_text(&inst.listing.contract_type),
                        inst.listing.valid_from.map(|d| d.to_string()),
                        inst.listing.valid_to.map(|d| d.to_string()),
                        inst.name,
                        inst.isin().map(|i| i.as_str()),
                        inst.equity.as_ref().and_then(|e| e.issuer_id),
                        inst.equity.as_ref().and_then(|e| e.ipo_price),
                        inst.equity.as_ref().and_then(|e| e.listed_shares),
                        inst.equity.as_ref().and_then(|e| e.tradeable_shares),
                        inst.delisting_or_maturity_date,
                        inst.source_product,
                    ])
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut versions = tx
                .prepare(
                    "SELECT observation_id, received_at,
                            (isin IS ?6 AND prev_close IS ?7 AND open IS ?8 AND high IS ?9 AND low IS ?10 AND
                             close IS ?11 AND change IS ?12 AND volume IS ?13 AND value IS ?14 AND
                             frequency IS ?15 AND offer IS ?16 AND offer_volume IS ?17 AND bid IS ?18 AND
                             bid_volume IS ?19 AND remarks IS ?20 AND adjustment_basis IS ?21 AND
                             availability IS ?22 AND availability_note IS ?23 AND data_quality IS ?24)
                     FROM daily_bars
                     WHERE source_product = ?1 AND trade_date = ?2 AND venue_segment = ?3 AND symbol = ?4 AND
                       listing_id = ?5
                     ORDER BY observation_id DESC",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut stmt = tx
                .prepare(
                    "INSERT INTO daily_bars
                     (symbol, isin, venue_segment, trade_date, prev_close, open, high, low,
                      close, change, volume, value, frequency, offer, offer_volume, bid, bid_volume,
                      remarks, adjustment_basis, availability, availability_note, data_quality,
                      source_product, source_file,
                      event_time, source_published_at, received_at, available_at, valid_from, valid_to,
                      listing_id, source_time_raw, recorded_at, corrects)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                             ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                             ?18, ?19, ?20, ?21, ?22, ?23, ?24,
                             ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for b in daily_bars {
                let corrects = match observation_version(
                    &mut versions,
                    params![
                        b.source_product,
                        b.trade_date.to_string(),
                        b.segment.as_str(),
                        b.symbol.as_str(),
                        b.listing_id.as_str(),
                        b.isin.as_ref().map(|i| i.as_str()),
                        opt_dec_text(b.prev_close),
                        opt_dec_text(b.open),
                        opt_dec_text(b.high),
                        opt_dec_text(b.low),
                        dec_text(b.close),
                        opt_dec_text(b.change),
                        b.volume,
                        opt_dec_text(b.value),
                        b.frequency,
                        opt_dec_text(b.offer),
                        b.offer_volume,
                        opt_dec_text(b.bid),
                        b.bid_volume,
                        b.remarks,
                        b.adjustment_basis.as_str(),
                        b.availability.map(|a| a.as_str()),
                        b.availability_note,
                        b.data_quality.as_str(),
                    ],
                    &b.timestamps.received_at,
                )? {
                    ObservationVersion::First => None,
                    ObservationVersion::Correction { corrects } => Some(corrects),
                    ObservationVersion::Duplicate => continue,
                };
                stmt.execute(params![
                    b.symbol.as_str(),
                    b.isin.as_ref().map(|i| i.as_str()),
                    b.segment.as_str(),
                    b.trade_date.to_string(),
                    opt_dec_text(b.prev_close),
                    opt_dec_text(b.open),
                    opt_dec_text(b.high),
                    opt_dec_text(b.low),
                    dec_text(b.close),
                    opt_dec_text(b.change),
                    b.volume,
                    opt_dec_text(b.value),
                    b.frequency,
                    opt_dec_text(b.offer),
                    b.offer_volume,
                    opt_dec_text(b.bid),
                    b.bid_volume,
                    b.remarks,
                    b.adjustment_basis.as_str(),
                    b.availability.map(|a| a.as_str()),
                    b.availability_note,
                    b.data_quality.as_str(),
                    b.source_product,
                    b.source_file,
                    opt_ts(&b.timestamps.event_time),
                    opt_ts(&b.timestamps.source_published_at),
                    utc_to_text(&b.timestamps.received_at),
                    opt_ts(&b.timestamps.available_at),
                    opt_ts(&b.timestamps.valid_from),
                    opt_ts(&b.timestamps.valid_to),
                    b.listing_id.as_str(),
                    b.timestamps.source_time_raw,
                    utc_to_text(&b.timestamps.recorded_at.unwrap_or(recorded_now)),
                    corrects,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut versions = tx
                .prepare(
                    "SELECT observation_id, received_at,
                            (prev_close IS ?5 AND open IS ?6 AND high IS ?7 AND low IS ?8 AND close IS ?9 AND
                             change IS ?10 AND constituent_count IS ?11 AND volume IS ?12 AND value IS ?13 AND
                             frequency IS ?14 AND market_cap IS ?15)
                     FROM index_bars
                     WHERE source_product = ?1 AND trade_date = ?2 AND index_name = ?3 AND
                       listing_id = ?4
                     ORDER BY observation_id DESC",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut stmt = tx
                .prepare(
                    "INSERT INTO index_bars
                     (index_name, trade_date, prev_close, open, high, low, close, change,
                      constituent_count, volume, value, frequency, market_cap, source_product, source_file,
                      event_time, source_published_at, received_at, available_at, valid_from, valid_to,
                      listing_id, source_time_raw, recorded_at, corrects)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                             ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                             ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for ix in index_bars {
                let corrects = match observation_version(
                    &mut versions,
                    params![
                        ix.source_product,
                        ix.trade_date.to_string(),
                        ix.index_name,
                        ix.listing_id.as_str(),
                        opt_dec_text(ix.prev_close),
                        opt_dec_text(ix.open),
                        opt_dec_text(ix.high),
                        opt_dec_text(ix.low),
                        dec_text(ix.close),
                        opt_dec_text(ix.change),
                        ix.constituent_count,
                        ix.volume,
                        opt_dec_text(ix.value),
                        ix.frequency,
                        opt_dec_text(ix.market_cap),
                    ],
                    &ix.timestamps.received_at,
                )? {
                    ObservationVersion::First => None,
                    ObservationVersion::Correction { corrects } => Some(corrects),
                    ObservationVersion::Duplicate => continue,
                };
                stmt.execute(params![
                    ix.index_name,
                    ix.trade_date.to_string(),
                    opt_dec_text(ix.prev_close),
                    opt_dec_text(ix.open),
                    opt_dec_text(ix.high),
                    opt_dec_text(ix.low),
                    dec_text(ix.close),
                    opt_dec_text(ix.change),
                    ix.constituent_count,
                    ix.volume,
                    opt_dec_text(ix.value),
                    ix.frequency,
                    opt_dec_text(ix.market_cap),
                    ix.source_product,
                    ix.source_file,
                    opt_ts(&ix.timestamps.event_time),
                    opt_ts(&ix.timestamps.source_published_at),
                    utc_to_text(&ix.timestamps.received_at),
                    opt_ts(&ix.timestamps.available_at),
                    opt_ts(&ix.timestamps.valid_from),
                    opt_ts(&ix.timestamps.valid_to),
                    ix.listing_id.as_str(),
                    ix.timestamps.source_time_raw,
                    utc_to_text(&ix.timestamps.recorded_at.unwrap_or(recorded_now)),
                    corrects,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        if !corporate_actions.is_empty() {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO corporate_action_events
                     (form_code, form_name, data_id, data_version, correction_from, symbol, isin,
                      issuer_name, issuer_status, action_type, raw_jenis_form, letter_number, subject,
                      submit_datetime, effective_date, cum_date, ex_date, dps_datetime, payment_date,
                      ratio_numerator, ratio_denominator, is_post_ex_revision, source_product, source_file,
                      event_time, source_published_at, received_at, available_at, valid_from, valid_to,
                      canonical_instrument_id, source_time_raw, recorded_at, occurrence)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                            ?8, ?9, ?10, ?11, ?12, ?13,
                            ?14, ?15, ?16, ?17, ?18, ?19,
                            ?20, ?21, ?22, ?23, ?24,
                            ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34
                     WHERE NOT EXISTS (
                         SELECT 1 FROM corporate_action_events
                         WHERE form_code = ?1
                           AND form_name = ?2
                           AND COALESCE(data_id, x'00') = COALESCE(?3, x'00')
                           AND data_version = ?4
                           AND COALESCE(correction_from, x'00') = COALESCE(?5, x'00')
                           AND canonical_instrument_id = ?31
                           AND symbol = ?6
                           AND COALESCE(isin, x'00') = COALESCE(?7, x'00')
                           AND COALESCE(issuer_name, x'00') = COALESCE(?8, x'00')
                           AND COALESCE(issuer_status, x'00') = COALESCE(?9, x'00')
                           AND action_type = ?10
                           AND raw_jenis_form = ?11
                           AND COALESCE(letter_number, x'00') = COALESCE(?12, x'00')
                           AND COALESCE(subject, x'00') = COALESCE(?13, x'00')
                           AND COALESCE(submit_datetime, x'00') = COALESCE(?14, x'00')
                           AND COALESCE(effective_date, x'00') = COALESCE(?15, x'00')
                           AND COALESCE(cum_date, x'00') = COALESCE(?16, x'00')
                           AND COALESCE(ex_date, x'00') = COALESCE(?17, x'00')
                           AND COALESCE(dps_datetime, x'00') = COALESCE(?18, x'00')
                           AND COALESCE(payment_date, x'00') = COALESCE(?19, x'00')
                           AND COALESCE(ratio_numerator, x'00') = COALESCE(?20, x'00')
                           AND COALESCE(ratio_denominator, x'00') = COALESCE(?21, x'00')
                           AND is_post_ex_revision = ?22
                           AND source_product = ?23
                           AND source_file = ?24
                           AND COALESCE(event_time, x'00') = COALESCE(?25, x'00')
                           AND COALESCE(source_published_at, x'00') = COALESCE(?26, x'00')
                           AND COALESCE(available_at, x'00') = COALESCE(?28, x'00')
                           AND COALESCE(valid_from, x'00') = COALESCE(?29, x'00')
                           AND COALESCE(valid_to, x'00') = COALESCE(?30, x'00')
                           AND COALESCE(source_time_raw, x'00') = COALESCE(?32, x'00')
                           AND occurrence = ?34
                     )",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut occurrences: HashMap<Vec<Option<String>>, i64> = HashMap::new();
            for ca in corporate_actions {
                let effective_date = ca.effective_date.map(|d| d.to_string());
                let cum_date = ca.cum_date.map(|d| d.to_string());
                let ex_date = ca.ex_date.map(|d| d.to_string());
                let payment_date = ca.payment_date.map(|d| d.to_string());
                let is_post_ex = if ca.is_post_ex_revision { 1i64 } else { 0i64 };
                let event_time = opt_ts(&ca.timestamps.event_time);
                let source_published_at = opt_ts(&ca.timestamps.source_published_at);
                let available_at = opt_ts(&ca.timestamps.available_at);
                let valid_from = opt_ts(&ca.timestamps.valid_from);
                let valid_to = opt_ts(&ca.timestamps.valid_to);
                let key = vec![
                    Some(ca.form_code.clone()),
                    Some(ca.form_name.clone()),
                    ca.data_id.clone(),
                    Some(ca.data_version.to_string()),
                    ca.correction_from.clone(),
                    Some(ca.canonical_instrument_id.as_str().to_string()),
                    Some(ca.symbol.as_str().to_string()),
                    ca.isin.as_ref().map(|i| i.as_str().to_string()),
                    ca.issuer_name.clone(),
                    ca.issuer_status.clone(),
                    Some(ca.action_type.as_str().to_string()),
                    Some(ca.raw_jenis_form.clone()),
                    ca.letter_number.clone(),
                    ca.subject.clone(),
                    ca.submit_datetime.clone(),
                    effective_date.clone(),
                    cum_date.clone(),
                    ex_date.clone(),
                    ca.dps_datetime.clone(),
                    payment_date.clone(),
                    ca.ratio_numerator.clone(),
                    ca.ratio_denominator.clone(),
                    Some(is_post_ex.to_string()),
                    Some(ca.source_product.clone()),
                    Some(ca.source_file.clone()),
                    event_time.clone(),
                    source_published_at.clone(),
                    available_at.clone(),
                    valid_from.clone(),
                    valid_to.clone(),
                    ca.timestamps.source_time_raw.clone(),
                ];
                let occ = occurrences.entry(key).or_insert(0);
                *occ += 1;
                stmt.execute(params![
                    ca.form_code,
                    ca.form_name,
                    ca.data_id,
                    ca.data_version,
                    ca.correction_from,
                    ca.symbol.as_str(),
                    ca.isin.as_ref().map(|i| i.as_str()),
                    ca.issuer_name,
                    ca.issuer_status,
                    ca.action_type.as_str(),
                    ca.raw_jenis_form,
                    ca.letter_number,
                    ca.subject,
                    ca.submit_datetime,
                    effective_date,
                    cum_date,
                    ex_date,
                    ca.dps_datetime,
                    payment_date,
                    ca.ratio_numerator,
                    ca.ratio_denominator,
                    is_post_ex,
                    ca.source_product,
                    ca.source_file,
                    event_time,
                    source_published_at,
                    utc_to_text(&ca.timestamps.received_at),
                    available_at,
                    valid_from,
                    valid_to,
                    ca.canonical_instrument_id.as_str(),
                    ca.timestamps.source_time_raw,
                    utc_to_text(&ca.timestamps.recorded_at.unwrap_or(recorded_now)),
                    *occ,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        if !trading_states.is_empty() {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO trading_state_events
                     (venue_id, session_date, orderbook_id, symbol, isin, venue_segment,
                      timestamp_ns, trading_state, reason, source_product, source_file, occurrence)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12
                     WHERE NOT EXISTS (
                         SELECT 1 FROM trading_state_events
                         WHERE venue_id = ?1
                           AND session_date = ?2
                           AND orderbook_id = ?3
                           AND COALESCE(symbol, x'00') = COALESCE(?4, x'00')
                           AND COALESCE(isin, x'00') = COALESCE(?5, x'00')
                           AND COALESCE(venue_segment, x'00') = COALESCE(?6, x'00')
                           AND timestamp_ns = ?7
                           AND trading_state = ?8
                           AND reason = ?9
                           AND source_product = ?10
                           AND source_file = ?11
                           AND occurrence = ?12
                     )",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            type TradingStateKey<'a> = (
                &'a str,
                String,
                i64,
                Option<&'a str>,
                Option<&'a str>,
                Option<&'a str>,
                i64,
                &'a str,
                &'a str,
                &'a str,
                &'a str,
            );
            let mut occurrences: HashMap<TradingStateKey<'_>, i64> = HashMap::new();
            for ts in trading_states {
                let session_date = ts.session_date.to_string();
                let key = (
                    ts.venue_id.as_str(),
                    session_date.clone(),
                    ts.orderbook_id,
                    ts.symbol.as_ref().map(|t| t.as_str()),
                    ts.isin.as_ref().map(|i| i.as_str()),
                    ts.segment.as_ref().map(|b| b.as_str()),
                    ts.timestamp_ns,
                    ts.trading_state.as_str(),
                    ts.reason.as_str(),
                    ts.source_product.as_str(),
                    ts.source_file.as_str(),
                );
                let occ = occurrences.entry(key).or_insert(0);
                *occ += 1;
                stmt.execute(params![
                    ts.venue_id.as_str(),
                    session_date,
                    ts.orderbook_id,
                    ts.symbol.as_ref().map(|t| t.as_str()),
                    ts.isin.as_ref().map(|i| i.as_str()),
                    ts.segment.as_ref().map(|b| b.as_str()),
                    ts.timestamp_ns,
                    ts.trading_state,
                    ts.reason,
                    ts.source_product,
                    ts.source_file,
                    *occ,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        insert_quarantine_records_tx(&tx, &provenance.run_id, quarantine)?;

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    /// Reads back persisted data from SQLite and computes an independent canonical digest
    /// directly from SQLite tables to prove storage round-trip integrity and reproducibility.
    pub fn readback_summary(&self) -> DomainResult<StorageReadbackSummary> {
        let count = |sql: &str| -> DomainResult<usize> {
            let n: i64 = self
                .conn
                .query_row(sql, [], |r| r.get(0))
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            Ok(n as usize)
        };

        let mut quarantine_by_reason = BTreeMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT reason, COUNT(*) FROM quarantine_records GROUP BY reason ORDER BY reason")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let (reason, cnt) = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                quarantine_by_reason.insert(reason, cnt as usize);
            }
        }

        let db_canonical_digest_sha256 = self.compute_db_canonical_digest()?;

        Ok(StorageReadbackSummary {
            ingestion_runs: count("SELECT COUNT(*) FROM ingestion_runs")?,
            raw_artifacts: count("SELECT COUNT(*) FROM raw_artifacts")?,
            instruments_total: count("SELECT COUNT(*) FROM listings")?,
            instruments_with_isin: count("SELECT COUNT(*) FROM listings WHERE isin IS NOT NULL")?,
            daily_bars_total: count("SELECT COUNT(*) FROM daily_bars_current")?,
            daily_bars_with_open: count(
                "SELECT COUNT(*) FROM daily_bars_current WHERE open IS NOT NULL",
            )?,
            daily_bars_missing_open: count(
                "SELECT COUNT(*) FROM daily_bars_current WHERE open IS NULL",
            )?,
            index_bars_total: count("SELECT COUNT(*) FROM index_bars_current")?,
            corporate_actions_total: count("SELECT COUNT(*) FROM corporate_action_events")?,
            corporate_actions_post_ex_revisions: count(
                "SELECT COUNT(*) FROM corporate_action_events WHERE is_post_ex_revision = 1",
            )?,
            corporate_actions_repeated_rows: count(
                "SELECT COUNT(*) FROM corporate_action_events WHERE occurrence > 1",
            )?,
            trading_state_events_total: count("SELECT COUNT(*) FROM trading_state_events")?,
            trading_state_events_repeated_rows: count(
                "SELECT COUNT(*) FROM trading_state_events WHERE occurrence > 1",
            )?,
            quarantine_total: count("SELECT COUNT(*) FROM quarantine_records")?,
            quarantine_repeated_rows: count(
                "SELECT COUNT(*) FROM quarantine_records WHERE occurrence > 1",
            )?,
            quarantine_by_reason,
            db_canonical_digest_sha256,
        })
    }

    pub fn query_daily_bars_by_ticker(
        &self,
        ticker: &str,
        limit: usize,
    ) -> DomainResult<Vec<StoredBarSample>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT source_product, trade_date, venue_segment, symbol, isin, open, high, low, close, volume,
                        availability, availability_note, data_quality
                 FROM daily_bars_current
                 WHERE symbol = ?1
                 ORDER BY trade_date ASC, source_product ASC, venue_segment ASC
                 LIMIT ?2",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![ticker.to_uppercase(), limit as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, String>(12)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            let r = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            out.push(StoredBarSample {
                source_product: r.0,
                trade_date: r.1,
                board: r.2,
                ticker: r.3,
                isin: r.4,
                open: parse_opt_dec(r.5)?,
                high: parse_opt_dec(r.6)?,
                low: parse_opt_dec(r.7)?,
                close: parse_dec(&r.8)?,
                volume: r.9,
                availability: r.10,
                availability_note: r.11,
                data_quality: r.12,
            });
        }
        Ok(out)
    }

    pub fn query_tickers_by_isin(&self, isin: &str) -> DomainResult<Vec<(String, String, String)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT symbol, venue_segment, source_product FROM listings WHERE isin = ?1 ORDER BY symbol, venue_segment",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![isin.to_uppercase()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| DomainError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    fn compute_db_canonical_digest(&self) -> DomainResult<String> {
        let mut hasher = Sha256::new();

        {
            let mut stmt = self
                .conn
                .prepare("SELECT symbol, venue_segment, COALESCE(isin,''), COALESCE(issuer_id,-1) FROM listings ORDER BY symbol, venue_segment")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(format!(
                        "I|{}|{}|{}|{}\n",
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                hasher.update(s.as_bytes());
            }
        }

        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT source_product, trade_date, venue_segment, symbol, open, high, low, close, volume,
                            COALESCE(isin,''), availability, availability_note, data_quality
                     FROM daily_bars_current
                     ORDER BY source_product, trade_date, venue_segment, symbol, listing_id",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, Option<i64>>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, String>(12)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let t = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                let legacy_opt = |raw: Option<String>| -> DomainResult<String> {
                    raw.map(|text| {
                        parse_dec(&text).map(|v| format!("Some({})", decimal_legacy_debug_text(&v)))
                    })
                    .transpose()
                    .map(|v| v.unwrap_or_else(|| "None".to_string()))
                };
                let line = format!(
                    "D|{}|{}|{}|{}|{}|{}|{}|{:.4}|{:?}|{}|{}|{}|{}\n",
                    t.0,
                    t.1,
                    t.2,
                    t.3,
                    legacy_opt(t.4)?,
                    legacy_opt(t.5)?,
                    legacy_opt(t.6)?,
                    parse_dec(&t.7)?.round_dp(4),
                    t.8,
                    t.9,
                    t.10.unwrap_or_else(|| "UNKNOWN".to_string()),
                    t.11.unwrap_or_default(),
                    t.12,
                );
                hasher.update(line.as_bytes());
            }
        }

        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT source_product, trade_date, index_name, close
                     FROM index_bars_current
                     ORDER BY source_product, trade_date, index_name, listing_id",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let t = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                let line = format!(
                    "X|{}|{}|{}|{:.4}\n",
                    t.0,
                    t.1,
                    t.2,
                    parse_dec(&t.3)?.round_dp(4)
                );
                hasher.update(line.as_bytes());
            }
        }

        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT symbol, form_code, data_version, COALESCE(submit_datetime,''), COALESCE(ex_date,''), is_post_ex_revision
                     FROM corporate_action_events
                     ORDER BY symbol, form_code, data_version, submit_datetime",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(format!(
                        "C|{}|{}|{}|{}|{}|{}\n",
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                hasher.update(s.as_bytes());
            }
        }

        Ok(hex::encode(hasher.finalize()))
    }

    /// Current view: the latest known version of every bar. Decisions at a past instant must
    /// use [`Self::load_daily_bars_as_of`].
    pub fn load_daily_bars_by_source(&self, source_product: &str) -> DomainResult<Vec<DailyBar>> {
        self.load_daily_bars(source_product, None)
    }

    /// Every bar in the version known at `decision_time` (ARCHITECTURE Bab 7.5, 7.6):
    /// - a version with `available_at` later than `decision_time` is not returned;
    /// - a correction counts from the instant it was received, so a decision before that sees
    ///   the version it corrects;
    /// - a version without `available_at` is returned with `available_at = None`
    ///   (availability unverified; the caller must label it, never assume it).
    pub fn load_daily_bars_as_of(
        &self,
        source_product: &str,
        decision_time: DateTime<Utc>,
    ) -> DomainResult<Vec<DailyBar>> {
        self.load_daily_bars(source_product, Some(decision_time))
    }

    /// Loads every stored version of every daily bar for `source_product` in a single query,
    /// carrying `observation_id` and `corrects` in exact `load_daily_bars` order followed by
    /// `observation_id ASC` (`P0C-09`, `AUD-P0-STORAGE-27`, `K-27`).
    pub fn load_daily_bar_versions_by_source(
        &self,
        source_product: &str,
    ) -> DomainResult<Vec<DailyBarVersion>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT symbol, isin, venue_segment, trade_date, prev_close, open, high, low, close, change,
                        volume, value, frequency, offer, offer_volume, bid, bid_volume, remarks,
                        adjustment_basis, availability, availability_note, data_quality,
                        source_product, source_file,
                        event_time, source_published_at, received_at, available_at, valid_from, valid_to,
                        listing_id, source_time_raw, recorded_at,
                        observation_id, corrects
                 FROM daily_bars
                 WHERE source_product = ?1
                 ORDER BY symbol ASC, trade_date ASC, venue_segment ASC, listing_id ASC, observation_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(params![source_product], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<i64>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, Option<i64>>(12)?,
                    r.get::<_, Option<String>>(13)?,
                    r.get::<_, Option<i64>>(14)?,
                    r.get::<_, Option<String>>(15)?,
                    r.get::<_, Option<i64>>(16)?,
                    r.get::<_, Option<String>>(17)?,
                    r.get::<_, String>(18)?,
                    r.get::<_, Option<String>>(19)?,
                    r.get::<_, Option<String>>(20)?,
                    r.get::<_, String>(21)?,
                    r.get::<_, String>(22)?,
                    r.get::<_, String>(23)?,
                    r.get::<_, Option<String>>(24)?,
                    r.get::<_, Option<String>>(25)?,
                    r.get::<_, String>(26)?,
                    r.get::<_, Option<String>>(27)?,
                    r.get::<_, Option<String>>(28)?,
                    r.get::<_, Option<String>>(29)?,
                    r.get::<_, String>(30)?,
                    r.get::<_, Option<String>>(31)?,
                    r.get::<_, Option<String>>(32)?,
                    r.get::<_, i64>(33)?,
                    r.get::<_, Option<i64>>(34)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let trade_date = NaiveDate::parse_from_str(&t.3, "%Y-%m-%d")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let ticker = Symbol::new(&t.0)?;
            let isin = match t.1 {
                Some(ref s) if !s.is_empty() => Some(Isin::new(s)?),
                _ => None,
            };
            let adjustment_basis = match t.18.as_str() {
                "raw_unadjusted" => PriceAdjustmentBasis::RawUnadjusted,
                "retroactively_adjusted" => PriceAdjustmentBasis::RetroactivelyAdjusted,
                _ => PriceAdjustmentBasis::Unknown,
            };
            let availability = match t.19.as_deref() {
                Some(raw) => Some(Availability::parse(raw).ok_or_else(|| {
                    DomainError::StorageError(format!("unknown availability '{raw}'"))
                })?),
                None => None,
            };
            let data_quality = DataQuality::parse(&t.21).ok_or_else(|| {
                DomainError::StorageError(format!("unknown data_quality '{}'", t.21))
            })?;

            out.push(DailyBarVersion {
                observation_id: t.33,
                corrects: t.34,
                bar: DailyBar {
                    listing_id: ListingId::new(&t.30)?,
                    symbol: ticker,
                    isin,
                    segment: VenueSegment::new(&t.2)?,
                    trade_date,
                    prev_close: parse_opt_dec(t.4)?,
                    open: parse_opt_dec(t.5)?,
                    high: parse_opt_dec(t.6)?,
                    low: parse_opt_dec(t.7)?,
                    close: parse_dec(&t.8)?,
                    change: parse_opt_dec(t.9)?,
                    volume: t.10,
                    value: parse_opt_dec(t.11)?,
                    frequency: t.12,
                    offer: parse_opt_dec(t.13)?,
                    offer_volume: t.14,
                    bid: parse_opt_dec(t.15)?,
                    bid_volume: t.16,
                    remarks: t.17,
                    adjustment_basis,
                    availability,
                    availability_note: t.20,
                    data_quality,
                    source_product: t.22,
                    source_file: t.23,
                    timestamps: TimestampSet {
                        event_time: parse_opt_ts(t.24)?,
                        source_published_at: parse_opt_ts(t.25)?,
                        source_time_raw: t.31,
                        received_at: parse_ts(&t.26)?,
                        available_at: parse_opt_ts(t.27)?,
                        valid_from: parse_opt_ts(t.28)?,
                        valid_to: parse_opt_ts(t.29)?,
                        recorded_at: parse_opt_ts(t.32)?,
                    },
                },
            });
        }
        Ok(out)
    }

    fn load_daily_bars(
        &self,
        source_product: &str,
        as_of: Option<DateTime<Utc>>,
    ) -> DomainResult<Vec<DailyBar>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT symbol, isin, venue_segment, trade_date, prev_close, open, high, low, close, change,
                        volume, value, frequency, offer, offer_volume, bid, bid_volume, remarks,
                        adjustment_basis, availability, availability_note, data_quality,
                        source_product, source_file,
                        event_time, source_published_at, received_at, available_at, valid_from, valid_to,
                        listing_id, source_time_raw, recorded_at
                 FROM daily_bars AS b
                 WHERE source_product = ?1 AND observation_id = (
                     SELECT MAX(v.observation_id) FROM daily_bars AS v
                     WHERE v.source_product = b.source_product AND v.trade_date = b.trade_date
                       AND v.venue_segment = b.venue_segment AND v.symbol = b.symbol
                       AND v.listing_id = b.listing_id
                       AND (?2 IS NULL OR
                            ((v.available_at IS NULL OR v.available_at <= ?2)
                             AND (v.corrects IS NULL OR v.received_at <= ?2))))
                 ORDER BY symbol ASC, trade_date ASC, venue_segment ASC, listing_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(params![source_product, opt_ts(&as_of)], |r| {
                let ticker_s: String = r.get(0)?;
                let isin_s: Option<String> = r.get(1)?;
                let board_s: String = r.get(2)?;
                let date_s: String = r.get(3)?;
                let adj_s: String = r.get(18)?;
                let availability_s: Option<String> = r.get(19)?;
                let availability_note_s: Option<String> = r.get(20)?;
                let quality_s: String = r.get(21)?;
                Ok((
                    ticker_s,
                    isin_s,
                    board_s,
                    date_s,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<i64>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, Option<i64>>(12)?,
                    r.get::<_, Option<String>>(13)?,
                    r.get::<_, Option<i64>>(14)?,
                    r.get::<_, Option<String>>(15)?,
                    r.get::<_, Option<i64>>(16)?,
                    r.get::<_, Option<String>>(17)?,
                    adj_s,
                    availability_s,
                    availability_note_s,
                    quality_s,
                    r.get::<_, String>(22)?,
                    r.get::<_, String>(23)?,
                    r.get::<_, Option<String>>(24)?,
                    r.get::<_, Option<String>>(25)?,
                    r.get::<_, String>(26)?,
                    r.get::<_, Option<String>>(27)?,
                    r.get::<_, Option<String>>(28)?,
                    r.get::<_, Option<String>>(29)?,
                    r.get::<_, String>(30)?,
                    r.get::<_, Option<String>>(31)?,
                    r.get::<_, Option<String>>(32)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let trade_date = NaiveDate::parse_from_str(&t.3, "%Y-%m-%d")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let ticker = Symbol::new(&t.0)?;
            let isin = match t.1 {
                Some(ref s) if !s.is_empty() => Some(Isin::new(s)?),
                _ => None,
            };
            let adjustment_basis = match t.18.as_str() {
                "raw_unadjusted" => PriceAdjustmentBasis::RawUnadjusted,
                "retroactively_adjusted" => PriceAdjustmentBasis::RetroactivelyAdjusted,
                _ => PriceAdjustmentBasis::Unknown,
            };
            let availability = match t.19.as_deref() {
                Some(raw) => Some(Availability::parse(raw).ok_or_else(|| {
                    DomainError::StorageError(format!("unknown availability '{raw}'"))
                })?),
                None => None,
            };
            let data_quality = DataQuality::parse(&t.21).ok_or_else(|| {
                DomainError::StorageError(format!("unknown data_quality '{}'", t.21))
            })?;

            out.push(DailyBar {
                listing_id: ListingId::new(&t.30)?,
                symbol: ticker,
                isin,
                segment: VenueSegment::new(&t.2)?,
                trade_date,
                prev_close: parse_opt_dec(t.4)?,
                open: parse_opt_dec(t.5)?,
                high: parse_opt_dec(t.6)?,
                low: parse_opt_dec(t.7)?,
                close: parse_dec(&t.8)?,
                change: parse_opt_dec(t.9)?,
                volume: t.10,
                value: parse_opt_dec(t.11)?,
                frequency: t.12,
                offer: parse_opt_dec(t.13)?,
                offer_volume: t.14,
                bid: parse_opt_dec(t.15)?,
                bid_volume: t.16,
                remarks: t.17,
                adjustment_basis,
                availability,
                availability_note: t.20,
                data_quality,
                source_product: t.22,
                source_file: t.23,
                timestamps: TimestampSet {
                    event_time: parse_opt_ts(t.24)?,
                    source_published_at: parse_opt_ts(t.25)?,
                    source_time_raw: t.31,
                    received_at: parse_ts(&t.26)?,
                    available_at: parse_opt_ts(t.27)?,
                    valid_from: parse_opt_ts(t.28)?,
                    valid_to: parse_opt_ts(t.29)?,
                    recorded_at: parse_opt_ts(t.32)?,
                },
            });
        }
        Ok(out)
    }

    /// Current view; see [`Self::load_daily_bars_by_source`].
    pub fn load_index_bars_by_name(&self, index_name: &str) -> DomainResult<Vec<IndexBar>> {
        self.load_index_bars(index_name, None)
    }

    /// Index bars as known at `decision_time`; same rules as [`Self::load_daily_bars_as_of`].
    pub fn load_index_bars_as_of(
        &self,
        index_name: &str,
        decision_time: DateTime<Utc>,
    ) -> DomainResult<Vec<IndexBar>> {
        self.load_index_bars(index_name, Some(decision_time))
    }

    fn load_index_bars(
        &self,
        index_name: &str,
        as_of: Option<DateTime<Utc>>,
    ) -> DomainResult<Vec<IndexBar>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT index_name, trade_date, prev_close, open, high, low, close, change,
                        constituent_count, volume, value, frequency, market_cap, source_product, source_file,
                        event_time, source_published_at, received_at, available_at, valid_from, valid_to,
                        listing_id, source_time_raw, recorded_at
                 FROM index_bars AS b
                 WHERE index_name = ?1 AND observation_id = (
                     SELECT MAX(v.observation_id) FROM index_bars AS v
                     WHERE v.source_product = b.source_product AND v.trade_date = b.trade_date
                       AND v.index_name = b.index_name AND v.listing_id = b.listing_id
                       AND (?2 IS NULL OR
                            ((v.available_at IS NULL OR v.available_at <= ?2)
                             AND (v.corrects IS NULL OR v.received_at <= ?2))))
                 ORDER BY trade_date ASC, source_product ASC, listing_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(params![index_name, opt_ts(&as_of)], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<i64>>(11)?,
                    r.get::<_, Option<String>>(12)?,
                    r.get::<_, String>(13)?,
                    r.get::<_, String>(14)?,
                    r.get::<_, Option<String>>(15)?,
                    r.get::<_, Option<String>>(16)?,
                    r.get::<_, String>(17)?,
                    r.get::<_, Option<String>>(18)?,
                    r.get::<_, Option<String>>(19)?,
                    r.get::<_, Option<String>>(20)?,
                    r.get::<_, String>(21)?,
                    r.get::<_, Option<String>>(22)?,
                    r.get::<_, Option<String>>(23)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let trade_date = NaiveDate::parse_from_str(&t.1, "%Y-%m-%d")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            out.push(IndexBar {
                listing_id: ListingId::new(&t.21)?,
                index_name: t.0,
                trade_date,
                prev_close: parse_opt_dec(t.2)?,
                open: parse_opt_dec(t.3)?,
                high: parse_opt_dec(t.4)?,
                low: parse_opt_dec(t.5)?,
                close: parse_dec(&t.6)?,
                change: parse_opt_dec(t.7)?,
                constituent_count: t.8,
                volume: t.9,
                value: parse_opt_dec(t.10)?,
                frequency: t.11,
                market_cap: parse_opt_dec(t.12)?,
                source_product: t.13,
                source_file: t.14,
                timestamps: TimestampSet {
                    event_time: parse_opt_ts(t.15)?,
                    source_published_at: parse_opt_ts(t.16)?,
                    source_time_raw: t.22,
                    received_at: parse_ts(&t.17)?,
                    available_at: parse_opt_ts(t.18)?,
                    valid_from: parse_opt_ts(t.19)?,
                    valid_to: parse_opt_ts(t.20)?,
                    recorded_at: parse_opt_ts(t.23)?,
                },
            });
        }
        Ok(out)
    }

    pub fn integrity_check(&self) -> DomainResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("PRAGMA integrity_check")
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        stmt.query_map([], |r| r.get::<_, String>(0))
            .and_then(|rows| rows.collect())
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    pub fn foreign_key_check(&self) -> DomainResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("PRAGMA foreign_key_check")
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        stmt.query_map([], |r| r.get::<_, String>(0))
            .and_then(|rows| rows.collect())
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    pub fn load_ingestion_run_started_at(&self, run_id: &str) -> DomainResult<Option<String>> {
        self.conn
            .query_row(
                "SELECT started_at FROM ingestion_runs WHERE run_id = ?1",
                params![run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    pub fn load_first_ingestion_run(&self) -> DomainResult<Option<(String, String)>> {
        self.conn
            .query_row(
                "SELECT run_id, started_at FROM ingestion_runs ORDER BY rowid ASC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    /// Reads content columns (excluding `id`, `received_at`, `recorded_at`) plus `occurrence`
    /// for all three event tables, ordered by `id`.
    #[allow(clippy::type_complexity)]
    pub fn load_event_rows_for_verification(
        &self,
    ) -> DomainResult<(
        Vec<Vec<Option<String>>>,
        Vec<Vec<Option<String>>>,
        Vec<Vec<Option<String>>>,
    )> {
        let collect = |sql: &str, ncols: usize| -> DomainResult<Vec<Vec<Option<String>>>> {
            let mut stmt = self
                .conn
                .prepare(sql)
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            stmt.query_map([], |r| {
                let mut row = Vec::with_capacity(ncols);
                for i in 0..ncols {
                    let val = r.get_ref(i)?;
                    let s = match val {
                        rusqlite::types::ValueRef::Null => None,
                        rusqlite::types::ValueRef::Integer(v) => Some(v.to_string()),
                        rusqlite::types::ValueRef::Real(v) => Some(v.to_string()),
                        rusqlite::types::ValueRef::Text(b) => {
                            Some(String::from_utf8_lossy(b).into_owned())
                        }
                        rusqlite::types::ValueRef::Blob(b) => Some(hex::encode(b)),
                    };
                    row.push(s);
                }
                Ok(row)
            })
            .and_then(|rows| rows.collect())
            .map_err(|e| DomainError::StorageError(e.to_string()))
        };
        let cas = collect(
            "SELECT form_code, form_name, data_id, data_version, correction_from,
                    canonical_instrument_id, symbol, isin, issuer_name, issuer_status,
                    action_type, raw_jenis_form, letter_number, subject, submit_datetime,
                    effective_date, cum_date, ex_date, dps_datetime, payment_date,
                    ratio_numerator, ratio_denominator, is_post_ex_revision, source_product,
                    source_file, event_time, source_published_at, available_at, valid_from,
                    valid_to, source_time_raw, occurrence
             FROM corporate_action_events ORDER BY id",
            32,
        )?;
        let tss = collect(
            "SELECT venue_id, session_date, orderbook_id, symbol, isin, venue_segment,
                    timestamp_ns, trading_state, reason, source_product, source_file, occurrence
             FROM trading_state_events ORDER BY id",
            12,
        )?;
        let qs = collect(
            "SELECT run_id, source_product, source_file, record_locator, symbol,
                    severity, reason, detail, raw_excerpt, occurrence
             FROM quarantine_records ORDER BY id",
            10,
        )?;
        Ok((cas, tss, qs))
    }

    pub fn load_corporate_actions(&self) -> DomainResult<Vec<CorporateActionEvent>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT form_code, form_name, data_id, data_version, correction_from, symbol, isin,
                        issuer_name, issuer_status, raw_jenis_form, letter_number, subject,
                        submit_datetime, effective_date, cum_date, ex_date, dps_datetime, payment_date,
                        ratio_numerator, ratio_denominator, is_post_ex_revision, source_product, source_file,
                        received_at, canonical_instrument_id,
                        event_time, source_published_at, available_at, valid_from, valid_to,
                        source_time_raw, recorded_at
                 FROM corporate_action_events",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, Option<String>>(12)?,
                    r.get::<_, Option<String>>(13)?,
                    r.get::<_, Option<String>>(14)?,
                    r.get::<_, Option<String>>(15)?,
                    r.get::<_, Option<String>>(16)?,
                    r.get::<_, Option<String>>(17)?,
                    r.get::<_, Option<String>>(18)?,
                    r.get::<_, Option<String>>(19)?,
                    r.get::<_, i64>(20)?,
                    r.get::<_, String>(21)?,
                    r.get::<_, String>(22)?,
                    r.get::<_, String>(23)?,
                    r.get::<_, String>(24)?,
                    (
                        r.get::<_, Option<String>>(25)?,
                        r.get::<_, Option<String>>(26)?,
                        r.get::<_, Option<String>>(27)?,
                        r.get::<_, Option<String>>(28)?,
                        r.get::<_, Option<String>>(29)?,
                        r.get::<_, Option<String>>(30)?,
                        r.get::<_, Option<String>>(31)?,
                    ),
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let ticker = Symbol::new(&t.5)?;
            let isin = match t.6 {
                Some(ref s) if !s.is_empty() => Some(Isin::new(s)?),
                _ => None,
            };
            let parse_opt_date = |opt: Option<String>| {
                opt.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
            };
            out.push(CorporateActionEvent {
                form_code: t.0,
                form_name: t.1,
                data_id: t.2,
                data_version: t.3,
                correction_from: t.4,
                canonical_instrument_id: CanonicalInstrumentId::new(&t.24)?,
                symbol: ticker,
                isin,
                issuer_name: t.7,
                issuer_status: t.8,
                action_type: CorporateActionType::from_jenis_form(&t.9),
                raw_jenis_form: t.9,
                letter_number: t.10,
                subject: t.11,
                submit_datetime: t.12.clone(),
                effective_date: parse_opt_date(t.13),
                cum_date: parse_opt_date(t.14),
                ex_date: parse_opt_date(t.15),
                dps_datetime: t.16,
                payment_date: parse_opt_date(t.17),
                ratio_numerator: t.18,
                ratio_denominator: t.19,
                is_post_ex_revision: t.20 != 0,
                source_product: t.21,
                source_file: t.22,
                timestamps: TimestampSet {
                    event_time: parse_opt_ts(t.25 .0)?,
                    source_published_at: parse_opt_ts(t.25 .1)?,
                    source_time_raw: t.25 .5,
                    received_at: parse_ts(&t.23)?,
                    available_at: parse_opt_ts(t.25 .2)?,
                    valid_from: parse_opt_ts(t.25 .3)?,
                    valid_to: parse_opt_ts(t.25 .4)?,
                    recorded_at: parse_opt_ts(t.25 .6)?,
                },
            });
        }
        Ok(out)
    }

    /// Corporate actions that may be used at `decision_time`: an event whose `available_at` is
    /// later is not returned; one without `available_at` stays labelled unverified (`None`).
    pub fn load_corporate_actions_as_of(
        &self,
        decision_time: DateTime<Utc>,
    ) -> DomainResult<Vec<CorporateActionEvent>> {
        let mut events = self.load_corporate_actions()?;
        events.retain(|e| {
            e.timestamps
                .available_at
                .is_none_or(|at| at <= decision_time)
        });
        Ok(events)
    }

    /// Persists one versioned venue calendar with provenance, days, and optional sessions.
    /// Calendar versions are immutable records: inserting a duplicate `calendar_id` fails
    /// instead of overwriting provenance.
    pub fn persist_venue_calendar(&mut self, calendar: &VenueCalendar) -> DomainResult<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.execute(
            "INSERT INTO venue_calendars
             (calendar_id, venue_id, calendar_version, source, source_status,
              valid_from, valid_to, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                calendar.calendar_id,
                calendar.venue_id.as_str(),
                calendar.calendar_version,
                calendar.source,
                calendar.source_status,
                calendar.valid_from.to_string(),
                calendar.valid_to.to_string(),
                utc_to_text(&calendar.recorded_at),
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
        {
            let mut day_stmt = tx
                .prepare(
                    "INSERT INTO venue_calendar_days
                     (calendar_id, calendar_date, availability, note)
                     VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut session_stmt = tx
                .prepare(
                    "INSERT INTO venue_calendar_sessions
                     (calendar_id, calendar_date, session_sequence,
                      open_time_local, close_time_local, timezone)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for day in &calendar.days {
                day_stmt
                    .execute(params![
                        calendar.calendar_id,
                        day.calendar_date.to_string(),
                        day.availability.as_str(),
                        day.note.as_deref(),
                    ])
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                for session in &day.sessions {
                    session_stmt
                        .execute(params![
                            calendar.calendar_id,
                            day.calendar_date.to_string(),
                            i64::from(session.sequence),
                            session.open_time_local,
                            session.close_time_local,
                            session.timezone,
                        ])
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                }
            }
        }
        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Loads every stored venue calendar version with its days and optional sessions.
    /// Ordering is deterministic: venue, validity start, calendar version, calendar id.
    pub fn load_venue_calendars(&self) -> DomainResult<Vec<VenueCalendar>> {
        let calendar_rows = {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT calendar_id, venue_id, calendar_version, source, source_status,
                            valid_from, valid_to, recorded_at
                     FROM venue_calendars
                     ORDER BY venue_id, valid_from, calendar_version, calendar_id",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| DomainError::StorageError(e.to_string()))?
        };

        let mut calendars = Vec::with_capacity(calendar_rows.len());
        for row in calendar_rows {
            let calendar_id = row.0;
            let venue_id = VenueId::new(&row.1)?;
            let valid_from = parse_date_text(&row.5)?;
            let valid_to = parse_date_text(&row.6)?;
            let recorded_at = parse_ts(&row.7)?;

            let sessions_by_date: BTreeMap<NaiveDate, Vec<VenueCalendarSession>> = {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT calendar_date, session_sequence, open_time_local,
                                close_time_local, timezone
                         FROM venue_calendar_sessions
                         WHERE calendar_id = ?1
                         ORDER BY calendar_date, session_sequence",
                    )
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let rows = stmt
                    .query_map(params![calendar_id], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                        ))
                    })
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let mut grouped: BTreeMap<NaiveDate, Vec<VenueCalendarSession>> = BTreeMap::new();
                for session_row in rows {
                    let (date_text, sequence, open_time_local, close_time_local, timezone) =
                        session_row.map_err(|e| DomainError::StorageError(e.to_string()))?;
                    let date = parse_date_text(&date_text)?;
                    let sequence = u32::try_from(sequence).map_err(|_| {
                        DomainError::StorageError(format!(
                            "invalid session sequence {sequence} for calendar {calendar_id}"
                        ))
                    })?;
                    grouped.entry(date).or_default().push(VenueCalendarSession {
                        sequence,
                        open_time_local,
                        close_time_local,
                        timezone,
                    });
                }
                grouped
            };

            let days: Vec<VenueCalendarDay> = {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT calendar_date, availability, note
                         FROM venue_calendar_days
                         WHERE calendar_id = ?1
                         ORDER BY calendar_date",
                    )
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let rows = stmt
                    .query_map(params![calendar_id], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    })
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let mut days = Vec::new();
                for day_row in rows {
                    let (date_text, availability_text, note) =
                        day_row.map_err(|e| DomainError::StorageError(e.to_string()))?;
                    let calendar_date = parse_date_text(&date_text)?;
                    let availability = Availability::parse(&availability_text).ok_or_else(|| {
                        DomainError::StorageError(format!(
                            "unknown availability '{availability_text}' for calendar {calendar_id} on {calendar_date}"
                        ))
                    })?;
                    let sessions = sessions_by_date
                        .get(&calendar_date)
                        .cloned()
                        .unwrap_or_default();
                    days.push(VenueCalendarDay {
                        calendar_date,
                        availability,
                        note,
                        sessions,
                    });
                }
                days
            };

            calendars.push(VenueCalendar {
                calendar_id,
                venue_id,
                calendar_version: row.2,
                source: row.3,
                source_status: row.4,
                valid_from,
                valid_to,
                recorded_at,
                days,
            });
        }
        Ok(calendars)
    }

    /// Loads all distinct registered venue IDs across `venues`, `venue_calendars`, and `listings`
    /// in deterministic sorted order (`A-10` per-venue Market Clock inventory).
    pub fn load_registered_venue_ids(&self) -> DomainResult<Vec<VenueId>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT venue_id FROM (
                    SELECT venue_id FROM venues
                    UNION
                    SELECT venue_id FROM venue_calendars
                    UNION
                    SELECT venue_id FROM listings
                ) ORDER BY venue_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut venues = Vec::new();
        for row in rows {
            let raw = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            venues.push(VenueId::new(&raw)?);
        }
        Ok(venues)
    }

    /// Maps each persisted listing to its registered venue (for Market Clock lookups).
    pub fn load_listing_venues(&self) -> DomainResult<BTreeMap<ListingId, VenueId>> {
        let mut stmt = self
            .conn
            .prepare("SELECT listing_id, venue_id FROM listings ORDER BY listing_id")
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (listing_text, venue_text) =
                row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            out.insert(ListingId::new(&listing_text)?, VenueId::new(&venue_text)?);
        }
        Ok(out)
    }

    /// Persists profiles and decisions. Decisions are append-only and content-addressed: equal
    /// content is the same record, different content for the same `signal_id` is a new record,
    /// and nothing is replaced. Returns the record id of each `signal_id`, which
    /// [`Self::persist_saksi_run`] stores in the ledger.
    pub fn persist_research_evaluation(
        &mut self,
        derivations: &[MarketProfileDerivation],
        records: &[EvaluatedResearchRecord],
    ) -> DomainResult<BTreeMap<String, String>> {
        let mut record_ids: BTreeMap<String, String> = BTreeMap::new();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO market_profiles
                     (profile_version, listing_id, symbol, isin, effective_from, effective_to, lot_size,
                      session_timezone, avg_daily_value_idr, atr_pct, estimated_spread_bps,
                      has_unverified_corporate_action, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut derived_stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO derived_market_metrics
                     (profile_version, listing_id, symbol, effective_from, metric, value, window_start,
                      window_end, bars_considered, recorded_at, formula_version, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for derivation in derivations {
                let p = &derivation.profile;
                let m = &derivation.derived;
                // Fail closed: a derived value without recorded_at / window / formula
                // version is never persisted.
                m.validate().map_err(|e| {
                    DomainError::StorageError(format!("invalid derived metrics: {e}"))
                })?;
                if m.listing_id != p.listing_id || m.profile_version != p.profile_version {
                    return Err(DomainError::StorageError(format!(
                        "derived metrics for {} do not match profile {}",
                        m.symbol, p.symbol
                    )));
                }
                let spread_value = m.estimated_spread_bps.value.ok_or_else(|| {
                    DomainError::StorageError(
                        "estimated_spread_bps derived value is missing".to_string(),
                    )
                })?;
                let json = serde_json::to_string(p)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    p.profile_version,
                    p.listing_id.as_str(),
                    p.symbol.as_str(),
                    p.isin.as_ref().map(|i| i.as_str()),
                    p.effective_from.to_string(),
                    p.effective_to.map(|d| d.to_string()),
                    dec_text(p.lot_size),
                    p.session_timezone,
                    opt_dec_text(m.avg_daily_value_idr.value),
                    opt_dec_text(m.atr_pct.value),
                    dec_text(spread_value),
                    if p.has_unverified_corporate_action {
                        1
                    } else {
                        0
                    },
                    json
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;

                for (metric_name, metric) in [
                    ("avg_daily_value_idr", &m.avg_daily_value_idr),
                    ("atr_pct", &m.atr_pct),
                    ("estimated_spread_bps", &m.estimated_spread_bps),
                ] {
                    let metric_json = serde_json::to_string(metric)
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                    derived_stmt
                        .execute(params![
                            p.profile_version,
                            p.listing_id.as_str(),
                            p.symbol.as_str(),
                            p.effective_from.to_string(),
                            metric_name,
                            opt_dec_text(metric.value),
                            metric.window.start_date.to_string(),
                            metric.window.end_date.to_string(),
                            metric.window.bars_considered as i64,
                            utc_to_text(&metric.recorded_at),
                            metric.formula_version,
                            metric_json
                        ])
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                }
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO evaluated_research_records
                     (signal_id, decision_date, listing_id, symbol, isin, venue_segment, engine_version, pattern_id,
                      pattern_version, profile_version, research_decision, risk_decision, event_decision,
                      eligible_for_saksi_primary, counterfactual_eligible, planned_risk_idr,
                      stressed_risk_idr, allocated_capital_idr, net_tp_idr, net_rr, payload_json)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21
                     WHERE NOT EXISTS (
                         SELECT 1 FROM evaluated_research_records WHERE signal_id = ?1
                     )",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for rec in records {
                let json = serde_json::to_string(rec)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    rec.research.signal_id,
                    rec.research.decision_date.to_string(),
                    rec.research.listing_id.as_str(),
                    rec.research.symbol.as_str(),
                    rec.research.isin.as_ref().map(|i| i.as_str()),
                    rec.research.segment.as_str(),
                    rec.research.engine_version,
                    rec.research.pattern_id,
                    rec.research.pattern_version,
                    rec.research.profile_version,
                    rec.research.research_decision.as_str(),
                    rec.risk.risk_decision.as_str(),
                    rec.event.event_decision.as_str(),
                    if rec.eligible_for_saksi_primary { 1 } else { 0 },
                    if rec.counterfactual_eligible { 1 } else { 0 },
                    dec_text(rec.risk.planned_risk_idr),
                    dec_text(rec.risk.stressed_risk_idr),
                    dec_text(rec.risk.allocated_capital_idr),
                    dec_text(rec.risk.net_tp_idr),
                    dec_text(rec.risk.net_rr),
                    json
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let record_id = insert_decision_record(&tx, rec, &json)?;
                if let Some(other) =
                    record_ids.insert(rec.research.signal_id.clone(), record_id.clone())
                {
                    if other != record_id {
                        return Err(DomainError::StorageError(format!(
                            "two different decisions for signal_id={} in one evaluation",
                            rec.research.signal_id
                        )));
                    }
                }
            }
        }

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(record_ids)
    }

    pub fn count_evaluated_research_records(&self) -> DomainResult<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM evaluated_research_records", [], |r| {
                r.get(0)
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(n as usize)
    }

    /// Persists a SAKSI shadow run and its Evidence Ledger insert-only.
    ///
    /// Identity is `run_id` for the run and `(run_id, signal_id, cohort)`
    /// for evidence. A retry with canonically identical payload is reported
    /// as `DuplicateIdentical` and inserts nothing. The same identity with
    /// a different canonical payload hash is rejected; existing evidence is
    /// never replaced.
    ///
    /// `decision_record_ids` is the return value of [`Self::persist_research_evaluation`] for
    /// the decisions this run simulated. Each ledger row stores the id of its exact decision
    /// record; a result without one is refused.
    pub fn persist_saksi_run(
        &mut self,
        report: &SaksiReport,
        results: &[SaksiTradeResult],
        decision_record_ids: &BTreeMap<String, String>,
    ) -> DomainResult<SaksiPersistOutcome> {
        self.persist_saksi_run_inner(report, results, decision_record_ids, None)
    }

    /// Persists a SAKSI run, its Evidence Ledger, and its K-27 price-version metadata +
    /// per-decision price snapshots atomically in one `IMMEDIATE` transaction (`P0C-09`).
    ///
    /// - Re-running with an identical run + ledger + price-version metadata/snapshots returns
    ///   `DuplicateIdentical`.
    /// - Re-running with conflicting price-version metadata or snapshots is rejected.
    /// - Re-running an identical legacy run (written before migration 0012 without a price-version
    ///   record) attaches the price-version record and snapshots in the same transaction and
    ///   returns `DuplicateIdentical`.
    pub fn persist_saksi_run_with_price_versions(
        &mut self,
        report: &SaksiReport,
        results: &[SaksiTradeResult],
        decision_record_ids: &BTreeMap<String, String>,
        price_version: &SaksiRunPriceVersionRecord,
        decision_snapshots: &[SaksiDecisionPriceSnapshot],
    ) -> DomainResult<SaksiPersistOutcome> {
        self.persist_saksi_run_inner(
            report,
            results,
            decision_record_ids,
            Some((price_version, decision_snapshots)),
        )
    }

    fn persist_saksi_run_inner(
        &mut self,
        report: &SaksiReport,
        results: &[SaksiTradeResult],
        decision_record_ids: &BTreeMap<String, String>,
        price_versions: Option<(&SaksiRunPriceVersionRecord, &[SaksiDecisionPriceSnapshot])>,
    ) -> DomainResult<SaksiPersistOutcome> {
        let manifest_json = serde_json::to_string(&report.manifest)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let report_json =
            serde_json::to_string(report).map_err(|e| DomainError::StorageError(e.to_string()))?;
        let run_payload_hash = canonical_json_hash(&serde_json::json!({
            "manifest": serde_json::from_str::<serde_json::Value>(&manifest_json)
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
            "report": serde_json::from_str::<serde_json::Value>(&report_json)
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
        }))?;

        let mut incoming_hashes: BTreeMap<(String, String), String> = BTreeMap::new();
        let mut prepared_results = Vec::with_capacity(results.len());
        for result in results {
            let identity = (result.signal_id.clone(), result.cohort.as_str().to_string());
            let payload_json = serde_json::to_string(result)
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let payload_hash = evidence_payload_hash(&payload_json)?;
            if incoming_hashes
                .insert(identity.clone(), payload_hash.clone())
                .is_some()
            {
                return Err(DomainError::StorageError(format!(
                    "duplicate SAKSI evidence identity in input: run_id={} signal_id={} cohort={}",
                    report.manifest.run_id, identity.0, identity.1
                )));
            }
            let record_id = decision_record_ids.get(&result.signal_id).ok_or_else(|| {
                DomainError::StorageError(format!(
                    "SAKSI result has no decision record: run_id={} signal_id={}",
                    report.manifest.run_id, result.signal_id
                ))
            })?;
            prepared_results.push((result, payload_json, payload_hash, record_id));
        }

        let validated_pv = if let Some((pv, snapshots)) = price_versions {
            if pv.run_id != report.manifest.run_id {
                return Err(DomainError::StorageError(format!(
                    "price version run_id '{}' does not match report run_id '{}'",
                    pv.run_id, report.manifest.run_id
                )));
            }
            if pv.price_version_rule != SAKSI_PRICE_VERSION_RULE_V1 {
                return Err(DomainError::StorageError(format!(
                    "unsupported SAKSI price_version_rule '{}' (expected '{SAKSI_PRICE_VERSION_RULE_V1}')",
                    pv.price_version_rule
                )));
            }
            if pv.decision_bars_sha256.trim().is_empty()
                || pv.simulation_bars_sha256.trim().is_empty()
            {
                return Err(DomainError::StorageError(
                    "SAKSI price version record requires non-empty decision and simulation bar hashes"
                        .to_string(),
                ));
            }
            let mut snap_by_signal: BTreeMap<String, SaksiDecisionPriceSnapshot> = BTreeMap::new();
            for snap in snapshots {
                if snap_by_signal
                    .insert(snap.signal_id.clone(), snap.clone())
                    .is_some()
                {
                    return Err(DomainError::StorageError(format!(
                        "duplicate decision price snapshot for run_id={} signal_id={}",
                        report.manifest.run_id, snap.signal_id
                    )));
                }
            }
            for result in results {
                if !snap_by_signal.contains_key(&result.signal_id) {
                    return Err(DomainError::StorageError(format!(
                        "missing decision price snapshot for simulated signal: run_id={} signal_id={}",
                        report.manifest.run_id, result.signal_id
                    )));
                }
            }
            Some((pv, snap_by_signal))
        } else {
            None
        };

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        for (result, _, _, record_id) in &prepared_results {
            let belongs_to_signal: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM research_decision_records
                                    WHERE record_id = ?1 AND signal_id = ?2)",
                    params![record_id, result.signal_id],
                    |r| r.get(0),
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            if !belongs_to_signal {
                return Err(DomainError::StorageError(format!(
                    "decision record '{record_id}' is not stored for signal_id={}",
                    result.signal_id
                )));
            }
        }

        let existing_run: Option<(String, String, Option<String>)> = tx
            .query_row(
                "SELECT manifest_json, report_json, payload_hash_sha256
                 FROM saksi_runs WHERE run_id = ?1",
                params![report.manifest.run_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        if let Some((existing_manifest, existing_report, existing_hash)) = existing_run {
            let existing_run_hash = match existing_hash {
                Some(hash) => hash,
                None => canonical_json_hash(&serde_json::json!({
                    "manifest": serde_json::from_str::<serde_json::Value>(&existing_manifest)
                        .map_err(|e| DomainError::StorageError(e.to_string()))?,
                    "report": serde_json::from_str::<serde_json::Value>(&existing_report)
                        .map_err(|e| DomainError::StorageError(e.to_string()))?,
                }))?,
            };
            if existing_run_hash != run_payload_hash {
                return Err(DomainError::StorageError(format!(
                    "SAKSI run identity already exists with different payload: run_id={}",
                    report.manifest.run_id
                )));
            }

            let mut stmt = tx
                .prepare(
                    "SELECT signal_id, cohort, payload_json, payload_hash_sha256, decision_record_id
                     FROM saksi_evidence_ledger WHERE run_id = ?1",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map(params![report.manifest.run_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut existing_hashes: BTreeMap<(String, String), String> = BTreeMap::new();
            for row in rows {
                let (signal_id, cohort, payload_json, payload_hash, record_id) =
                    row.map_err(|e| DomainError::StorageError(e.to_string()))?;
                // NULL = written before migration 0009; the exact record is unknown.
                if record_id.is_some() && record_id.as_ref() != decision_record_ids.get(&signal_id)
                {
                    return Err(DomainError::StorageError(format!(
                        "SAKSI evidence already exists with a different decision record: run_id={} signal_id={signal_id}",
                        report.manifest.run_id
                    )));
                }
                let hash = match payload_hash {
                    Some(hash) => hash,
                    None => evidence_payload_hash(&payload_json)?,
                };
                existing_hashes.insert((signal_id, cohort), hash);
            }
            drop(stmt);

            if existing_hashes != incoming_hashes {
                return Err(DomainError::StorageError(format!(
                    "SAKSI evidence identity already exists with different payload: run_id={}",
                    report.manifest.run_id
                )));
            }

            if let Some((pv, snap_by_signal)) = validated_pv {
                let existing_pv: Option<(String, String, String)> = tx
                    .query_row(
                        "SELECT price_version_rule, decision_bars_sha256, simulation_bars_sha256
                         FROM saksi_run_price_versions WHERE run_id = ?1",
                        params![report.manifest.run_id],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .optional()
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                if let Some((rule, dec_hash, sim_hash)) = existing_pv {
                    if rule != pv.price_version_rule
                        || dec_hash != pv.decision_bars_sha256
                        || sim_hash != pv.simulation_bars_sha256
                    {
                        return Err(DomainError::StorageError(format!(
                            "SAKSI run price version record already exists with different metadata: run_id={}",
                            report.manifest.run_id
                        )));
                    }
                    let existing_snaps =
                        load_decision_price_snapshots_conn(&tx, &report.manifest.run_id)?;
                    let incoming_snaps: Vec<SaksiDecisionPriceSnapshot> =
                        snap_by_signal.into_values().collect();
                    if existing_snaps != incoming_snaps {
                        return Err(DomainError::StorageError(format!(
                            "SAKSI decision price snapshots already exist with different values: run_id={}",
                            report.manifest.run_id
                        )));
                    }
                } else {
                    // Legacy run (pre-0012) re-executed identically: attach price-version record
                    // and snapshots atomically, still reporting `DuplicateIdentical`.
                    insert_saksi_price_versions_tx(&tx, pv, &snap_by_signal)?;
                    tx.commit()
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                }
            }
            return Ok(SaksiPersistOutcome::DuplicateIdentical);
        }

        tx.execute(
            "INSERT INTO saksi_runs
             (run_id, simulator_version, engine_version, rules_version, cost_model_version,
              data_origin_class, golden_replay_digest_sha256, manifest_json, report_json,
              payload_hash_sha256)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                report.manifest.run_id,
                report.manifest.simulator_version,
                report.manifest.engine_version,
                report.manifest.rules_version,
                report.manifest.cost_model_version,
                report.manifest.data_origin_class.as_str(),
                report.golden_replay_digest_sha256,
                manifest_json,
                report_json,
                run_payload_hash,
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO saksi_evidence_ledger
                     (run_id, signal_id, cohort, lifecycle_final, listing_id, symbol, isin, venue_segment,
                      decision_date, fill_date, fill_price, exit_date, exit_price, outcome, is_ambiguous,
                      stale_mark_price, exposure_retained_while_suspended, lots, shares,
                      gross_pnl_idr, total_cost_idr, net_pnl_idr, planned_risk_idr,
                      actual_simulated_risk_idr, r_multiple_net, mfe_r, mae_r, bars_held,
                      tier2_skip_reason, tier2_snapshot_json, pre_signal_json, payload_json,
                      payload_hash_sha256, decision_record_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                             ?10, ?11, ?12, ?13, ?14, ?15,
                             ?16, ?17, ?18, ?19,
                             ?20, ?21, ?22, ?23,
                             ?24, ?25, ?26, ?27, ?28,
                             ?29, ?30, ?31, ?32, ?33, ?34)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for (r, payload_json, payload_hash, record_id) in &prepared_results {
                let pre_json = serde_json::to_string(&r.pre_signal_snapshot)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let tier2_snapshot_json = r
                    .tier2_audit
                    .as_ref()
                    .map(|audit| serde_json::to_string(&audit.portfolio_snapshot))
                    .transpose()
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    report.manifest.run_id,
                    r.signal_id,
                    r.cohort.as_str(),
                    r.lifecycle_final.as_str(),
                    r.listing_id.as_str(),
                    r.symbol.as_str(),
                    r.isin.as_ref().map(|i| i.as_str()),
                    r.segment.as_str(),
                    r.decision_date.to_string(),
                    r.fill_date.map(|d| d.to_string()),
                    opt_dec_text(r.fill_price),
                    r.exit_date.map(|d| d.to_string()),
                    opt_dec_text(r.exit_price),
                    r.outcome.as_str(),
                    if r.is_ambiguous { 1 } else { 0 },
                    opt_dec_text(r.stale_mark_price),
                    if r.exposure_retained_while_suspended {
                        1
                    } else {
                        0
                    },
                    dec_text(r.lots),
                    dec_text(r.shares),
                    dec_text(r.gross_pnl_idr),
                    dec_text(r.total_cost_idr),
                    dec_text(r.net_pnl_idr),
                    dec_text(r.planned_risk_idr),
                    dec_text(r.actual_simulated_risk_idr),
                    r.r_multiple_net,
                    r.mfe_r,
                    r.mae_r,
                    r.bars_held as i64,
                    r.tier2_audit
                        .as_ref()
                        .and_then(|audit| audit.skip_reason)
                        .map(|reason| reason.as_str()),
                    tier2_snapshot_json,
                    pre_json,
                    payload_json,
                    payload_hash,
                    record_id,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        if let Some((pv, snap_by_signal)) = validated_pv {
            insert_saksi_price_versions_tx(&tx, pv, &snap_by_signal)?;
        }

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(SaksiPersistOutcome::Inserted)
    }

    /// Loads a SAKSI run through the evidence gate (`P0C-09`, `K-27`).
    ///
    /// Refuses unknown runs, legacy runs without a `saksi_run_price_versions` row, runs with an
    /// unsupported `price_version_rule`, or runs missing a decision price snapshot for any
    /// simulated ledger signal.
    pub fn load_saksi_run_for_evidence(
        &self,
        run_id: &str,
    ) -> DomainResult<SaksiRunEvidenceRecord> {
        let report_json: String = self
            .conn
            .query_row(
                "SELECT report_json FROM saksi_runs WHERE run_id = ?1",
                params![run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?
            .ok_or_else(|| {
                DomainError::StorageError(format!(
                    "SAKSI run '{run_id}' not found; cannot load as evidence"
                ))
            })?;

        let pv_row: Option<(String, String, String)> = self
            .conn
            .query_row(
                "SELECT price_version_rule, decision_bars_sha256, simulation_bars_sha256
                 FROM saksi_run_price_versions WHERE run_id = ?1",
                params![run_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let (price_version_rule, decision_bars_sha256, simulation_bars_sha256) =
            pv_row.ok_or_else(|| {
                DomainError::StorageError(format!(
                    "SAKSI run '{run_id}' is not eligible as evidence: missing price version record (legacy run without K-27 provenance)"
                ))
            })?;

        if price_version_rule != SAKSI_PRICE_VERSION_RULE_V1 {
            return Err(DomainError::StorageError(format!(
                "SAKSI run '{run_id}' is not eligible as evidence: unsupported price_version_rule '{price_version_rule}' (expected '{SAKSI_PRICE_VERSION_RULE_V1}')"
            )));
        }

        let decision_snapshots = load_decision_price_snapshots_conn(&self.conn, run_id)?;
        let snapshot_signals: std::collections::BTreeSet<&str> = decision_snapshots
            .iter()
            .map(|s| s.signal_id.as_str())
            .collect();

        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT signal_id FROM saksi_evidence_ledger
                 WHERE run_id = ?1 ORDER BY signal_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let ledger_signals = stmt
            .query_map(params![run_id], |r| r.get::<_, String>(0))
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        for sig_res in ledger_signals {
            let sig = sig_res.map_err(|e| DomainError::StorageError(e.to_string()))?;
            if !snapshot_signals.contains(sig.as_str()) {
                return Err(DomainError::StorageError(format!(
                    "SAKSI run '{run_id}' is not eligible as evidence: missing decision price snapshot for signal '{sig}'"
                )));
            }
        }

        let report: SaksiReport = serde_json::from_str(&report_json).map_err(|e| {
            DomainError::StorageError(format!("corrupt report_json for run '{run_id}': {e}"))
        })?;

        Ok(SaksiRunEvidenceRecord {
            run_id: run_id.to_string(),
            report,
            price_version: SaksiRunPriceVersionRecord {
                run_id: run_id.to_string(),
                price_version_rule,
                decision_bars_sha256,
                simulation_bars_sha256,
            },
            decision_snapshots,
        })
    }

    /// Audits Evidence Ledger referential integrity (`PRD FR-SAKSI-07`):
    /// returns `(ledger_rows, orphan_ledger_rows)`. A row is an orphan when its signal or the
    /// decision record it names is missing. Rows written before migration 0009 name no record.
    pub fn audit_saksi_ledger_integrity(&self, run_id: &str) -> DomainResult<(usize, usize)> {
        let total: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM saksi_evidence_ledger WHERE run_id = ?1",
                params![run_id],
                |r| r.get(0),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let orphans: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM saksi_evidence_ledger l
                 LEFT JOIN evaluated_research_records e ON l.signal_id = e.signal_id
                 LEFT JOIN research_decision_records d
                        ON l.decision_record_id = d.record_id AND l.signal_id = d.signal_id
                 WHERE l.run_id = ?1
                   AND (e.signal_id IS NULL
                        OR (l.decision_record_id IS NOT NULL AND d.record_id IS NULL))",
                params![run_id],
                |r| r.get(0),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok((total as usize, orphans as usize))
    }

    /// The exact decision one ledger row was built from (`FR-SAKSI-06`, `NFR-05`).
    /// `None` when the row does not exist or was written before migration 0009, which did not
    /// record the link; the decision is then unknown and is not guessed.
    pub fn load_ledger_decision(
        &self,
        run_id: &str,
        signal_id: &str,
        cohort: &str,
    ) -> DomainResult<Option<EvaluatedResearchRecord>> {
        let payload: Option<String> = self
            .conn
            .query_row(
                "SELECT d.payload_json FROM saksi_evidence_ledger l
                 JOIN research_decision_records d ON d.record_id = l.decision_record_id
                 WHERE l.run_id = ?1 AND l.signal_id = ?2 AND l.cohort = ?3",
                params![run_id, signal_id, cohort],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        payload
            .map(|json| {
                serde_json::from_str(&json)
                    .map_err(|e| DomainError::StorageError(format!("corrupt decision record: {e}")))
            })
            .transpose()
    }
}

#[cfg(test)]
mod integrity_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{
        CandidateLifecycle, CohortSummary, DataOriginClass, PreSignalSnapshot, SaksiCohort,
        SaksiOutcome, SimulationManifest, Tier2Audit, Tier2Breakdown, Tier2PortfolioSnapshot,
        Tier2SkipReason,
    };
    use rust_decimal_macros::dec;

    fn ts(s: &str) -> DateTime<Utc> {
        utc_from_text(s).unwrap()
    }

    /// Persists one record of each market type and reads it back field by field.
    /// Guards the column/parameter positions of the legacy-shaped schema (until T0-15).
    #[test]
    fn market_records_round_trip_with_typed_timestamps_and_listing_ids() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let received = ts("2026-12-15T10:00:00Z");
        let mut bar_ts = TimestampSet::received(received);
        bar_ts.available_at = Some(ts("2021-01-04T10:00:00Z"));
        bar_ts.valid_to = Some(ts("2021-01-05T00:00:00Z"));
        let bar = DailyBar {
            listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: Some(Isin::new("ID1000109507").unwrap()),
            segment: VenueSegment::new("MB").unwrap(),
            trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            prev_close: Some(dec!(34_000)),
            open: None,
            high: Some(dec!(34_500)),
            low: Some(dec!(33_900)),
            close: dec!(34_200),
            change: Some(dec!(200)),
            volume: Some(10),
            value: Some(dec!(342_000)),
            frequency: Some(3),
            offer: Some(dec!(34_225)),
            offer_volume: Some(5),
            bid: Some(dec!(34_200)),
            bid_volume: Some(7),
            remarks: Some("note".into()),
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability: None,
            availability_note: None,
            data_quality: DataQuality::Fresh,
            source_product: "idx_equity_eod_professional".into(),
            source_file: "MB210104.txt".into(),
            timestamps: bar_ts,
        };
        let index = IndexBar {
            listing_id: ListingId::new("bei:IDX:INDEX:COMPOSITE_INDEX").unwrap(),
            index_name: "Composite Index".into(),
            trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            prev_close: Some(dec!(5_979)),
            open: None,
            high: Some(dec!(6_100)),
            low: Some(dec!(5_970)),
            close: dec!(6_104),
            change: Some(dec!(125)),
            constituent_count: Some(700),
            volume: Some(1),
            value: Some(dec!(2)),
            frequency: Some(3),
            market_cap: Some(dec!(4)),
            source_product: "idx_index_eod".into(),
            source_file: "IX210104.txt".into(),
            timestamps: TimestampSet::received(received),
        };
        let mut ca_ts = TimestampSet::received(received);
        ca_ts.source_time_raw = Some("2021-01-11T15:30:00".into());
        let ca = CorporateActionEvent {
            form_code: "E0X3".into(),
            form_name: "Dividen".into(),
            data_id: Some("d1".into()),
            data_version: 2,
            correction_from: None,
            canonical_instrument_id: CanonicalInstrumentId::new("IDX:BBCA").unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            issuer_name: Some("Bank".into()),
            issuer_status: None,
            action_type: CorporateActionType::CashDividend,
            raw_jenis_form: "Dividen Tunai".into(),
            letter_number: None,
            subject: None,
            submit_datetime: Some("2021-01-11T15:30:00".into()),
            effective_date: None,
            cum_date: NaiveDate::from_ymd_opt(2021, 1, 12),
            ex_date: NaiveDate::from_ymd_opt(2021, 1, 13),
            dps_datetime: None,
            payment_date: None,
            ratio_numerator: None,
            ratio_denominator: None,
            is_post_ex_revision: false,
            source_product: "idx_data_reference".into(),
            source_file: "e0x3.xml".into(),
            timestamps: ca_ts,
        };
        let provenance = ProvenanceRecord {
            run_id: "run-1".into(),
            pipeline_version: "test".into(),
            origin_class: DataOriginClass::OfficialSchemaSample,
            started_at: received,
            artifact_count: 0,
            canonical_digest_sha256: "x".into(),
            explicit_limitations: vec![],
        };
        store
            .persist_ingestion(
                &provenance,
                &[],
                &[],
                std::slice::from_ref(&bar),
                std::slice::from_ref(&index),
                std::slice::from_ref(&ca),
                &[],
                &[],
            )
            .unwrap();

        let bars = store
            .load_daily_bars_by_source("idx_equity_eod_professional")
            .unwrap();
        assert_eq!(bars.len(), 1);
        assert!(
            bars[0].timestamps.recorded_at.is_some(),
            "storage must set recorded_at"
        );
        let mut expected = bar;
        expected.timestamps.recorded_at = bars[0].timestamps.recorded_at;
        assert_eq!(bars[0], expected);

        let ixs = store.load_index_bars_by_name("Composite Index").unwrap();
        let mut expected = index;
        expected.timestamps.recorded_at = ixs[0].timestamps.recorded_at;
        assert_eq!(ixs, vec![expected]);

        let cas = store.load_corporate_actions().unwrap();
        assert_eq!(cas.len(), 1);
        assert_eq!(cas[0].canonical_instrument_id, ca.canonical_instrument_id);
        assert_eq!(
            cas[0].timestamps.source_time_raw.as_deref(),
            Some("2021-01-11T15:30:00")
        );
        assert_eq!(
            cas[0].timestamps.available_at, None,
            "naive source time must not become availability"
        );
        let mut expected = ca;
        expected.timestamps.recorded_at = cas[0].timestamps.recorded_at;
        assert_eq!(cas[0], expected);

        // Storage must fail closed on unknown contract values instead of defaulting. Bars are
        // append-only since migration 0009, so the corrupt value needs the trigger removed.
        store
            .conn
            .execute_batch("DROP TRIGGER trg_daily_bars_no_update")
            .unwrap();
        store
            .conn
            .execute("UPDATE daily_bars SET data_quality = 'BOGUS'", [])
            .unwrap();
        let err = store
            .load_daily_bars_by_source("idx_equity_eod_professional")
            .unwrap_err();
        assert!(
            err.to_string().contains("unknown data_quality"),
            "unknown data_quality must be rejected, got: {err}"
        );

        store
            .conn
            .execute(
                "UPDATE daily_bars SET data_quality = 'FRESH', availability = 'BOGUS'",
                [],
            )
            .unwrap();
        let err = store
            .load_daily_bars_by_source("idx_equity_eod_professional")
            .unwrap_err();
        assert!(
            err.to_string().contains("unknown availability"),
            "unknown availability must be rejected, got: {err}"
        );
    }

    pub(crate) fn summary(cohort: SaksiCohort) -> CohortSummary {
        CohortSummary {
            cohort,
            candidates_total: 1,
            filled_trades: 0,
            unfilled_expired: 0,
            skipped_portfolio_tier2: usize::from(
                cohort == SaksiCohort::PrimaryPortfolioConstrained,
            ),
            tier2_breakdown: Tier2Breakdown {
                max_concurrent_positions: usize::from(
                    cohort == SaksiCohort::PrimaryPortfolioConstrained,
                ),
                ..Tier2Breakdown::default()
            },
            tp_hits: 0,
            sl_hits: 0,
            ambiguous_conservative_sl_first: 0,
            gap_through_sl: 0,
            timeout_closes: 0,
            frozen_suspended_stale_mark: 0,
            pending_at_data_end: 0,
            open_at_data_end: 0,
            win_rate_closed_filled: None,
            net_expectancy_r: None,
            total_net_pnl_idr: Decimal::ZERO,
            total_cost_idr: Decimal::ZERO,
            max_drawdown_r: 0.0,
            avg_mfe_r: None,
            avg_mae_r: None,
        }
    }

    pub(crate) fn report() -> SaksiReport {
        SaksiReport {
            manifest: SimulationManifest {
                run_id: "saksi-test".to_string(),
                simulator_version: "test-v2".to_string(),
                engine_version: "engine".to_string(),
                rules_version: "rules".to_string(),
                rules_sha256: "rules-sha".to_string(),
                cost_model_version: "cost".to_string(),
                cost_model_sha256: "cost-sha".to_string(),
                data_origin_class: DataOriginClass::OfficialSchemaSample,
                fill_policy: "limit".to_string(),
                tp_sl_ambiguity_policy: "sl_first".to_string(),
                suspension_policy: "freeze".to_string(),
                horizon_bars: 10,
                digest_version: "test-digest".to_string(),
                dataset_sha256: None,
                inputs_sha256: None,
            },
            golden_replay_digest_sha256: "abc".to_string(),
            total_evaluated_records: 1,
            abstain_no_setup_count: 0,
            abstain_insufficient_data_count: 0,
            primary_cohort: summary(SaksiCohort::PrimaryPortfolioConstrained),
            primary_signal_quality_cohort: Some(summary(SaksiCohort::PrimarySignalQuality)),
            primary_portfolio_constrained_cohort: Some(summary(
                SaksiCohort::PrimaryPortfolioConstrained,
            )),
            counterfactual_risk_rejected: summary(SaksiCohort::CounterfactualRiskRejected),
            counterfactual_event_lockout: summary(SaksiCohort::CounterfactualEventLockout),
            counterfactual_risk_and_event_rejected: summary(
                SaksiCohort::CounterfactualRiskAndEventRejected,
            ),
            assumption_validity_notes: vec![],
            gate_separation_notice: "test".to_string(),
        }
    }

    pub(crate) fn result(cohort: SaksiCohort, received_at: &str) -> SaksiTradeResult {
        let date = NaiveDate::from_ymd_opt(2021, 1, 18).unwrap();
        SaksiTradeResult {
            signal_id: "signal-1".to_string(),
            cohort,
            lifecycle_final: CandidateLifecycle::Invalidated,
            listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            decision_date: date,
            evaluation_sequence: 1,
            pre_signal_snapshot: PreSignalSnapshot {
                recorder_pre_signal_available: false,
                evidence_limitation: Some("historical".to_string()),
                bid: Some(dec!(100)),
                ask: Some(dec!(101)),
                spread_bps: Some(dec!(99.5)),
                last_price: Some(dec!(100)),
                available_bars_count: 1,
                source_published_at: None,
                received_at: utc_from_text(received_at).unwrap(),
                instrument_state: "active".to_string(),
                session_timezone: Some("Asia/Jakarta".to_string()),
                data_freshness: "historical".to_string(),
                engine_version: "engine".to_string(),
                pattern_id: "pattern".to_string(),
                pattern_version: "1".to_string(),
            },
            tier2_audit: (cohort == SaksiCohort::PrimaryPortfolioConstrained).then(|| Tier2Audit {
                skip_reason: Some(Tier2SkipReason::MaxConcurrentPositions),
                portfolio_snapshot: Tier2PortfolioSnapshot {
                    evaluation_sequence: 1,
                    decision_date: date,
                    decision_timestamp: None,
                    equity_idr: dec!(100_000_000),
                    open_positions_count: 3,
                    max_concurrent_positions: 3,
                    open_tickers: vec!["AALI".into(), "BBRI".into(), "BMRI".into()],
                    conflicting_ticker: None,
                    allocated_capital_used_idr: dec!(30_000_000),
                    allocated_capital_requested_idr: dec!(10_000_000),
                    margin_cap_idr: dec!(100_000_000),
                    realized_pnl_today_idr: Decimal::ZERO,
                    floating_pnl_idr: Decimal::ZERO,
                    daily_loss_pct: Decimal::ZERO,
                    soft_daily_loss_pct: dec!(0.03),
                    hard_daily_loss_pct: dec!(0.05),
                },
            }),
            entry_zone_low: dec!(99),
            entry_zone_high: dec!(100),
            stop_loss: dec!(95),
            take_profit_gross: dec!(110),
            fill_date: None,
            fill_price: None,
            exit_date: None,
            exit_price: None,
            outcome: if cohort == SaksiCohort::PrimaryPortfolioConstrained {
                SaksiOutcome::SkippedPortfolioTier2Limit
            } else {
                SaksiOutcome::UnfilledExpired
            },
            is_ambiguous: false,
            stale_mark_price: None,
            exposure_retained_while_suspended: false,
            lots: Decimal::ZERO,
            shares: Decimal::ZERO,
            gross_pnl_idr: Decimal::ZERO,
            total_cost_idr: Decimal::ZERO,
            net_pnl_idr: Decimal::ZERO,
            planned_risk_idr: dec!(500_000),
            actual_simulated_risk_idr: Decimal::ZERO,
            r_multiple_net: None,
            mfe_r: None,
            mae_r: None,
            bars_held: 0,
            audit_note: "test".to_string(),
        }
    }

    pub(crate) fn store_with_signal() -> SqliteMarketStore {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        store
            .conn
            .execute(
                "INSERT INTO evaluated_research_records
                 (signal_id, decision_date, listing_id, symbol, venue_segment, engine_version, pattern_id,
                  pattern_version, profile_version, research_decision, risk_decision,
                  event_decision, eligible_for_saksi_primary, counterfactual_eligible,
                  planned_risk_idr, stressed_risk_idr, allocated_capital_idr,
                  net_tp_idr, net_rr, payload_json)
                 VALUES ('signal-1', '2021-01-18', 'bei:IDX:BBCA:MB', 'BBCA', 'main_board', 'engine',
                         'pattern', '1', 'profile', 'SIGNAL_CANDIDATE', 'ALLOW',
                         'CLEAR', 1, 0, 1, 1, 1, 1, 1, '{}')",
                [],
            )
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO research_decision_records
                 (record_id, signal_id, research_decision, risk_decision, event_decision, payload_json)
                 VALUES ('decision-1', 'signal-1', 'SIGNAL_CANDIDATE', 'ALLOW', 'CLEAR', '{}')",
                [],
            )
            .unwrap();
        store
    }

    pub(crate) fn decision_ids() -> BTreeMap<String, String> {
        BTreeMap::from([("signal-1".to_string(), "decision-1".to_string())])
    }

    #[test]
    fn saksi_ledger_retry_is_idempotent_and_rejects_different_payload() {
        let mut store = store_with_signal();
        let report = report();
        let results = vec![
            result(SaksiCohort::PrimarySignalQuality, "2026-12-16T00:00:00Z"),
            result(
                SaksiCohort::PrimaryPortfolioConstrained,
                "2026-12-16T00:00:00Z",
            ),
        ];
        assert_eq!(
            store
                .persist_saksi_run(&report, &results, &decision_ids())
                .unwrap(),
            SaksiPersistOutcome::Inserted
        );
        let before: Vec<String> = {
            let mut stmt = store
                .conn
                .prepare(
                    "SELECT payload_json FROM saksi_evidence_ledger
                     ORDER BY signal_id, cohort",
                )
                .unwrap();
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };

        // Deterministic replay at a different wall-clock time is identical evidence.
        let replay = vec![
            result(SaksiCohort::PrimarySignalQuality, "2026-12-16T08:00:00Z"),
            result(
                SaksiCohort::PrimaryPortfolioConstrained,
                "2026-12-16T08:00:00Z",
            ),
        ];
        assert_eq!(
            store
                .persist_saksi_run(&report, &replay, &decision_ids())
                .unwrap(),
            SaksiPersistOutcome::DuplicateIdentical
        );
        assert_eq!(
            store.audit_saksi_ledger_integrity("saksi-test").unwrap(),
            (2, 0)
        );

        let mut changed = replay;
        changed[1].net_pnl_idr = dec!(-1);
        assert!(store
            .persist_saksi_run(&report, &changed, &decision_ids())
            .is_err());

        let after: Vec<String> = {
            let mut stmt = store
                .conn
                .prepare(
                    "SELECT payload_json FROM saksi_evidence_ledger
                     ORDER BY signal_id, cohort",
                )
                .unwrap();
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(before, after);
        assert!(store
            .conn
            .execute(
                "UPDATE saksi_evidence_ledger SET net_pnl_idr = 1 WHERE run_id = 'saksi-test'",
                [],
            )
            .is_err());
        assert!(store
            .conn
            .execute("DELETE FROM saksi_runs WHERE run_id = 'saksi-test'", [])
            .is_err());
    }

    fn temp_sqlite_path(label: &str) -> std::path::PathBuf {
        let unique = format!(
            "aiges-{label}-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        std::env::temp_dir().join(unique)
    }

    fn cleanup_sqlite(path: &Path) {
        let _ = std::fs::remove_file(path);
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_os_string();
            sidecar.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(sidecar));
        }
    }

    #[test]
    fn opening_fresh_database_applies_universal_schema_and_reopen_is_noop() {
        let path = temp_sqlite_path("fresh-schema");
        let (versions, applied_at) = {
            let store = SqliteMarketStore::open(&path).unwrap();
            let mode: String = store
                .conn
                .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap();
            assert_eq!(mode.to_lowercase(), "wal");
            let has_listings: i64 = store
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='listings'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(has_listings, 1);
            let has_legacy_instruments: i64 = store
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='instruments'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(has_legacy_instruments, 0);
            let mut stmt = store
                .conn
                .prepare("SELECT version, name, applied_at FROM schema_migrations ORDER BY version")
                .unwrap();
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            let versions: Vec<(i64, String)> =
                rows.iter().map(|(v, n, _)| (*v, n.clone())).collect();
            let applied_at = rows[0].2.clone();
            (versions, applied_at)
        };
        assert_eq!(
            versions,
            vec![
                (1, "universal_schema".to_string()),
                (2, "venue_calendar".to_string()),
                (3, "engine_host".to_string()),
                (4, "intraday_bars".to_string()),
                (5, "tick_recorder".to_string()),
                (6, "tick_recorder_v2".to_string()),
                (7, "exit_event".to_string()),
                (8, "team_registry".to_string()),
                (9, "storage_integrity".to_string()),
                (10, "job_team_admission".to_string()),
                (11, "raw_payload_store".to_string()),
                (12, "saksi_price_versions".to_string()),
                (13, "event_natural_keys".to_string()),
                (14, "derived_daily_bars".to_string()),
                (15, "derived_daily_bar_versions".to_string()),
                (16, "strategy_storage".to_string()),
                (17, "execution_safety".to_string()),
                (18, "order_execution".to_string()),
                (19, "api_auth".to_string()),
                (20, "account_safety".to_string()),
                (21, "versioned_registry_profiles".to_string()),
                (22, "position_stop_loss_changes".to_string()),
                (23, "saksi_fill_ledger".to_string())
            ]
        );

        let store = SqliteMarketStore::open(&path).unwrap();
        let (count, unchanged_applied_at): (i64, String) = store
            .conn
            .query_row(
                "SELECT COUNT(*), MIN(applied_at) FROM schema_migrations",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 23);
        assert_eq!(unchanged_applied_at, applied_at);
        drop(store);
        cleanup_sqlite(&path);
    }

    #[test]
    fn newer_schema_version_is_rejected_at_open_without_deleting_database() {
        let path = temp_sqlite_path("newer-schema");
        {
            let store = SqliteMarketStore::open(&path).unwrap();
            store
                .conn
                .execute(
                    "INSERT INTO schema_migrations (version, name, checksum)
                     VALUES (99, 'future', 'deadbeef')",
                    [],
                )
                .unwrap();
        }
        let err = match SqliteMarketStore::open(&path) {
            Ok(_) => panic!("newer schema version must be rejected, not opened"),
            Err(err) => err,
        };
        let message = err.to_string();
        assert!(
            message.contains("newer") && message.contains("version 99"),
            "unexpected error: {message}"
        );
        assert!(path.exists(), "open() must not delete the database file");
        let conn = Connection::open(&path).unwrap();
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 24, "rejected database must keep its version rows");
        drop(conn);
        cleanup_sqlite(&path);
    }

    #[test]
    fn raw_artifacts_update_and_delete_are_rejected_by_triggers() {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        store
            .conn
            .execute_batch(
                "INSERT INTO ingestion_runs
                 (run_id, pipeline_version, origin_class, started_at, artifact_count,
                  canonical_digest_sha256, limitations_json)
                 VALUES ('run-1', 'pipeline', 'official_schema_sample',
                         '2026-12-19T00:00:00Z', 1, 'digest', '[]');
                 INSERT INTO raw_artifacts
                 (artifact_id, run_id, provider, source_product, file_name, file_size_bytes,
                  sha256_hex, origin_class, schema_version, received_at, limitations_json)
                 VALUES ('artifact-1', 'run-1', 'bei', 'src', 'f.zip', 10, 'sha',
                         'official_schema_sample', 'v1', '2026-12-19T00:00:00Z', '[]');",
            )
            .unwrap();
        let update_err = store
            .conn
            .execute(
                "UPDATE raw_artifacts SET file_name = 'changed' WHERE artifact_id = 'artifact-1'",
                [],
            )
            .unwrap_err()
            .to_string();
        assert!(
            update_err.contains("raw_artifacts is append-only"),
            "unexpected update error: {update_err}"
        );
        let delete_err = store
            .conn
            .execute(
                "DELETE FROM raw_artifacts WHERE artifact_id = 'artifact-1'",
                [],
            )
            .unwrap_err()
            .to_string();
        assert!(
            delete_err.contains("raw_artifacts is append-only"),
            "unexpected delete error: {delete_err}"
        );
        let (name, count): (String, i64) = store
            .conn
            .query_row(
                "SELECT file_name, (SELECT COUNT(*) FROM raw_artifacts) FROM raw_artifacts
                 WHERE artifact_id = 'artifact-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "f.zip");
        assert_eq!(count, 1);
    }

    #[test]
    fn saksi_evidence_ledger_and_runs_are_immutable_at_database_layer() {
        let mut store = store_with_signal();
        store
            .persist_saksi_run(
                &report(),
                &[result(
                    SaksiCohort::PrimarySignalQuality,
                    "2026-12-16T00:00:00Z",
                )],
                &decision_ids(),
            )
            .unwrap();
        for (sql, expected) in [
            (
                "UPDATE saksi_evidence_ledger SET net_pnl_idr = '1' WHERE signal_id = 'signal-1'",
                "saksi_evidence_ledger is append-only",
            ),
            (
                "DELETE FROM saksi_evidence_ledger WHERE signal_id = 'signal-1'",
                "saksi_evidence_ledger is append-only",
            ),
            (
                "UPDATE saksi_runs SET engine_version = 'changed' WHERE run_id = 'saksi-test'",
                "saksi_runs is append-only",
            ),
            (
                "DELETE FROM saksi_runs WHERE run_id = 'saksi-test'",
                "saksi_runs is append-only",
            ),
        ] {
            let err = store.conn.execute(sql, []).unwrap_err().to_string();
            assert!(
                err.contains(expected),
                "sql `{sql}` must be rejected with `{expected}`, got: {err}"
            );
        }
        assert_eq!(
            store.audit_saksi_ledger_integrity("saksi-test").unwrap(),
            (1, 0)
        );
    }

    #[test]
    fn decimal_columns_store_canonical_text_without_precision_loss() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let received = ts("2026-12-15T10:00:00Z");
        let bar = DailyBar {
            listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            prev_close: Some(dec!(34_000.123456)),
            open: Some(dec!(34_000.000001)),
            high: Some(dec!(34_500.987654)),
            low: Some(dec!(33_900.000009)),
            close: dec!(34_200.123456789),
            change: Some(dec!(200.0000001)),
            volume: Some(10),
            value: Some(dec!(342_000.123456789)),
            frequency: Some(3),
            offer: Some(dec!(34_225.987654)),
            offer_volume: Some(5),
            bid: Some(dec!(34_200.123456)),
            bid_volume: Some(7),
            remarks: None,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability: None,
            availability_note: None,
            data_quality: DataQuality::Fresh,
            source_product: "idx_equity_eod_professional".into(),
            source_file: "MB210104.txt".into(),
            timestamps: TimestampSet::received(received),
        };
        let index = IndexBar {
            listing_id: ListingId::new("bei:IDX:INDEX:COMPOSITE_INDEX").unwrap(),
            index_name: "Composite Index".into(),
            trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            prev_close: Some(dec!(5_979.123456)),
            open: None,
            high: Some(dec!(6_100.987654)),
            low: Some(dec!(5_970.000001)),
            close: dec!(6_104.123456789),
            change: Some(dec!(125.0000001)),
            constituent_count: Some(700),
            volume: Some(1),
            value: Some(dec!(2.123456789)),
            frequency: Some(3),
            market_cap: Some(dec!(4.123456789)),
            source_product: "idx_index_eod".into(),
            source_file: "IX210104.txt".into(),
            timestamps: TimestampSet::received(received),
        };
        let provenance = ProvenanceRecord {
            run_id: "run-precision".into(),
            pipeline_version: "test".into(),
            origin_class: DataOriginClass::OfficialSchemaSample,
            started_at: received,
            artifact_count: 0,
            canonical_digest_sha256: "x".into(),
            explicit_limitations: vec![],
        };
        store
            .persist_ingestion(
                &provenance,
                &[],
                &[],
                std::slice::from_ref(&bar),
                std::slice::from_ref(&index),
                &[],
                &[],
                &[],
            )
            .unwrap();

        let bars = store
            .load_daily_bars_by_source("idx_equity_eod_professional")
            .unwrap();
        assert_eq!(bars[0].prev_close, Some(dec!(34_000.123456)));
        assert_eq!(bars[0].open, Some(dec!(34_000.000001)));
        assert_eq!(bars[0].high, Some(dec!(34_500.987654)));
        assert_eq!(bars[0].low, Some(dec!(33_900.000009)));
        assert_eq!(bars[0].close, dec!(34_200.123456789));
        assert_eq!(bars[0].change, Some(dec!(200.0000001)));
        assert_eq!(bars[0].value, Some(dec!(342_000.123456789)));
        assert_eq!(bars[0].offer, Some(dec!(34_225.987654)));
        assert_eq!(bars[0].bid, Some(dec!(34_200.123456)));

        let ixs = store.load_index_bars_by_name("Composite Index").unwrap();
        assert_eq!(ixs[0].prev_close, Some(dec!(5_979.123456)));
        assert_eq!(ixs[0].high, Some(dec!(6_100.987654)));
        assert_eq!(ixs[0].low, Some(dec!(5_970.000001)));
        assert_eq!(ixs[0].close, dec!(6_104.123456789));
        assert_eq!(ixs[0].value, Some(dec!(2.123456789)));
        assert_eq!(ixs[0].market_cap, Some(dec!(4.123456789)));

        // Raw storage must be canonical decimal TEXT, not binary floating point.
        let (close_type, close_text, value_type, value_text): (String, String, String, String) =
            store
                .conn
                .query_row(
                    "SELECT typeof(close), close, typeof(value), value FROM daily_bars",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap();
        assert_eq!(close_type, "text");
        assert_eq!(close_text, "34200.123456789");
        assert_eq!(value_type, "text");
        assert_eq!(value_text, "342000.123456789");

        let (index_close_type, index_close_text): (String, String) = store
            .conn
            .query_row("SELECT typeof(close), close FROM index_bars", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(index_close_type, "text");
        assert_eq!(index_close_text, "6104.123456789");
    }

    #[test]
    fn saksi_ledger_decimal_columns_keep_canonical_text_precision() {
        let mut store = store_with_signal();
        let report = report();
        let mut r = result(SaksiCohort::PrimarySignalQuality, "2026-12-16T00:00:00Z");
        r.fill_price = Some(dec!(100.123456789));
        r.exit_price = Some(dec!(101.987654321));
        r.stale_mark_price = Some(dec!(100.555555555));
        r.lots = dec!(10);
        r.shares = dec!(1_000);
        r.gross_pnl_idr = dec!(1_864.197532);
        r.total_cost_idr = dec!(12.3456789);
        r.net_pnl_idr = dec!(1_851.8518531);
        r.planned_risk_idr = dec!(50_000.000001);
        r.actual_simulated_risk_idr = dec!(0);
        store
            .persist_saksi_run(&report, &[r], &decision_ids())
            .unwrap();

        let (fill_type, fill_text, lots_type, lots_text, net_type, net_text): (
            String,
            String,
            String,
            String,
            String,
            String,
        ) = store
            .conn
            .query_row(
                "SELECT typeof(fill_price), fill_price, typeof(lots), lots,
                        typeof(net_pnl_idr), net_pnl_idr
                 FROM saksi_evidence_ledger WHERE signal_id = 'signal-1'",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(fill_type, "text");
        assert_eq!(fill_text, "100.123456789");
        assert_eq!(lots_type, "text");
        assert_eq!(lots_text, "10");
        assert_eq!(net_type, "text");
        assert_eq!(net_text, "1851.8518531");
    }

    #[test]
    fn opening_legacy_real_schema_database_is_rejected_without_deleting_it() {
        let unique = format!(
            "aiges-legacy-schema-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let path = std::env::temp_dir().join(unique);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE daily_bars (
                    listing_id TEXT NOT NULL,
                    ticker TEXT NOT NULL,
                    board TEXT NOT NULL,
                    trade_date TEXT NOT NULL,
                    source_product TEXT NOT NULL,
                    close REAL NOT NULL,
                    PRIMARY KEY (source_product, trade_date, board, ticker)
                 );
                 INSERT INTO daily_bars (listing_id, ticker, board, trade_date, source_product, close)
                 VALUES ('bei:IDX:BBCA:MB', 'BBCA', 'MB', '2021-01-04', 'src', 34200.123456789);",
            )
            .unwrap();
        }

        let err = match SqliteMarketStore::open(&path) {
            Ok(_) => {
                panic!("legacy REAL database must be rejected, not recreated or silently reused")
            }
            Err(err) => err,
        };
        let message = err.to_string();
        assert!(
            message.contains("legacy REAL decimal schema"),
            "unexpected error: {message}"
        );
        assert!(
            message.contains("T0-15") && message.contains("manually"),
            "error must point to manual deletion or T0-15 migration: {message}"
        );

        // The original database and its row must still be intact.
        assert!(path.exists(), "open() must not delete the database file");
        let conn = Connection::open(&path).unwrap();
        let close_type: String = conn
            .query_row(
                "SELECT type FROM pragma_table_info('daily_bars') WHERE name = 'close'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(close_type, "REAL");
        let (rows, close): (i64, f64) = conn
            .query_row("SELECT COUNT(*), MIN(close) FROM daily_bars", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(rows, 1, "legacy rows must be preserved");
        assert!((close - 34200.123456789_f64).abs() < 1e-6);
        drop(conn);
        let _ = std::fs::remove_file(&path);
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_os_string();
            sidecar.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(sidecar));
        }
    }
    #[test]
    fn derived_market_metrics_persist_with_window_recorded_at_and_formula_version() {
        use aiges_domain::{
            load_market_profile_spec_from_str, DataWindow, DerivedMarketMetrics, DerivedMetric,
            MarketProfile, MarketProfileDerivation, ATR_PCT_FORMULA_VERSION,
            AVG_DAILY_VALUE_IDR_FORMULA_VERSION, ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
        };
        let spec = load_market_profile_spec_from_str(include_str!(
            "../../../config/market_profile.idx_equity_v0_1.toml"
        ))
        .unwrap();
        let recorded = ts("2026-12-18T00:00:00Z");
        let profile = MarketProfile::from_spec(
            &spec,
            ListingId::new("bei:IDX:BBCA:MB").unwrap(),
            Symbol::new("BBCA").unwrap(),
            None,
            NaiveDate::from_ymd_opt(2021, 1, 1).unwrap(),
            None,
            recorded,
            false,
        );
        let window = DataWindow {
            start_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2021, 1, 15).unwrap(),
            bars_considered: 10,
        };
        let derived = DerivedMarketMetrics {
            listing_id: profile.listing_id.clone(),
            symbol: profile.symbol.clone(),
            profile_version: profile.profile_version.clone(),
            avg_daily_value_idr: DerivedMetric {
                value: Some(dec!(200_000_000_000)),
                window: window.clone(),
                recorded_at: recorded,
                formula_version: AVG_DAILY_VALUE_IDR_FORMULA_VERSION.to_string(),
            },
            atr_pct: DerivedMetric {
                value: Some(dec!(0.0176)),
                window: window.clone(),
                recorded_at: recorded,
                formula_version: ATR_PCT_FORMULA_VERSION.to_string(),
            },
            estimated_spread_bps: DerivedMetric {
                value: Some(dec!(10)),
                window,
                recorded_at: recorded,
                formula_version: ESTIMATED_SPREAD_BPS_FORMULA_VERSION.to_string(),
            },
        };
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        store
            .persist_research_evaluation(
                &[MarketProfileDerivation {
                    profile: profile.clone(),
                    derived: derived.clone(),
                }],
                &[],
            )
            .unwrap();

        let count: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM derived_market_metrics", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(count, 3);
        let (value, ws, we, bars, rec, formula, payload): (
            Option<String>,
            String,
            String,
            i64,
            String,
            String,
            String,
        ) = store
            .conn
            .query_row(
                "SELECT value, window_start, window_end, bars_considered, recorded_at,
                        formula_version, payload_json
                 FROM derived_market_metrics WHERE metric = 'avg_daily_value_idr'",
                [],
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
            .unwrap();
        assert_eq!(value.as_deref(), Some("200000000000"));
        assert_eq!(ws, "2021-01-04");
        assert_eq!(we, "2021-01-15");
        assert_eq!(bars, 10);
        assert_eq!(rec, "2026-12-18T00:00:00.000000Z");
        assert_eq!(formula, AVG_DAILY_VALUE_IDR_FORMULA_VERSION);
        let round: DerivedMetric = serde_json::from_str(&payload).unwrap();
        assert_eq!(round, derived.avg_daily_value_idr);

        // Derived values stay populated in the universal market_profiles columns.
        let (avg_col, spread_col): (Option<String>, String) = store
            .conn
            .query_row(
                "SELECT avg_daily_value_idr, estimated_spread_bps
                 FROM market_profiles WHERE symbol = 'BBCA'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(avg_col.as_deref(), Some("200000000000"));
        assert_eq!(spread_col, "10");
        // Profile payload carries the specification only, never observed fields.
        let profile_payload: String = store
            .conn
            .query_row(
                "SELECT payload_json FROM market_profiles WHERE symbol = 'BBCA'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!profile_payload.contains("avg_daily_value_idr"));
        assert!(!profile_payload.contains("atr_pct"));
        assert!(!profile_payload.contains("estimated_spread_bps"));
        assert!(profile_payload.contains("profile_sha256"));
        assert!(profile_payload.contains("tick_tiers"));

        // Invalid derived metadata (empty formula version) is rejected before persisting.
        let mut bad = derived;
        bad.atr_pct.formula_version = String::new();
        assert!(store
            .persist_research_evaluation(
                &[MarketProfileDerivation {
                    profile,
                    derived: bad,
                }],
                &[],
            )
            .is_err());
    }

    #[test]
    fn migration_0002_seeds_legacy_venue_calendar_with_labeled_provenance() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let calendars = store.load_venue_calendars().unwrap();
        assert_eq!(calendars.len(), 1);
        let cal = &calendars[0];
        assert_eq!(cal.calendar_id, "legacy-idx-calendar-v0");
        assert_eq!(cal.venue_id.as_str(), "IDX");
        assert_eq!(cal.calendar_version, "legacy-idx-calendar-v0");
        assert_eq!(cal.source, "legacy_hardcoded_unverified");
        assert_eq!(cal.source_status, "legacy_hardcoded_unverified");
        assert_eq!(cal.valid_from, NaiveDate::from_ymd_opt(2020, 1, 1).unwrap());
        assert_eq!(cal.valid_to, NaiveDate::from_ymd_opt(2021, 12, 31).unwrap());
        assert!(cal.recorded_at > utc_from_text("2020-01-01T00:00:00Z").unwrap());
        // 2020 (leap) + 2021 = 731 calendar days.
        assert_eq!(cal.days.len(), 731);

        let day = |y, m, d| {
            cal.day_on(NaiveDate::from_ymd_opt(y, m, d).unwrap())
                .expect("seeded calendar day must exist")
        };
        for (y, m, d) in [(2020, 1, 1), (2021, 1, 1), (2021, 2, 12)] {
            let holiday = day(y, m, d);
            assert_eq!(holiday.availability, Availability::Holiday);
            assert_eq!(holiday.note.as_deref(), Some("legacy_hardcoded_unverified"));
        }
        assert_eq!(
            day(2021, 2, 5).availability,
            Availability::Open,
            "2021-02-05 was a Friday in the legacy rule"
        );
        assert_eq!(
            day(2021, 2, 5).note.as_deref(),
            Some("legacy_weekday_rule_unverified")
        );
        assert_eq!(day(2021, 1, 2).availability, Availability::Closed);
        assert_eq!(day(2021, 1, 2).note.as_deref(), Some("weekend"));
        // No new holiday dates invented: a normal weekday stays OPEN.
        assert_eq!(day(2021, 5, 13).availability, Availability::Open);
        assert!(cal.days.iter().all(|d| d.sessions.is_empty()));

        // Calendar versions are immutable provenance: duplicate insert is rejected.
        assert!(store.persist_venue_calendar(cal).is_err());
    }

    #[test]
    fn venue_calendar_round_trips_with_sessions_and_listing_venues() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let calendar = aiges_domain::VenueCalendar {
            calendar_id: "synthetic-cal-v1".to_string(),
            venue_id: VenueId::new("SYNTH").unwrap(),
            calendar_version: "v1".to_string(),
            source: "unit_test_fixture".to_string(),
            source_status: "synthetic_test_only".to_string(),
            valid_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            valid_to: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            recorded_at: utc_from_text("2026-01-01T00:00:00Z").unwrap(),
            days: vec![aiges_domain::VenueCalendarDay {
                calendar_date: NaiveDate::from_ymd_opt(2026, 2, 27).unwrap(),
                availability: Availability::Open,
                note: Some("synthetic_session_day".to_string()),
                sessions: vec![
                    aiges_domain::VenueCalendarSession {
                        sequence: 1,
                        open_time_local: "09:00".to_string(),
                        close_time_local: "12:00".to_string(),
                        timezone: "Asia/Jakarta".to_string(),
                    },
                    aiges_domain::VenueCalendarSession {
                        sequence: 2,
                        open_time_local: "13:30".to_string(),
                        close_time_local: "15:50".to_string(),
                        timezone: "Asia/Jakarta".to_string(),
                    },
                ],
            }],
        };
        store.persist_venue_calendar(&calendar).unwrap();
        let loaded = store.load_venue_calendars().unwrap();
        assert_eq!(loaded.len(), 2);
        let round = loaded
            .iter()
            .find(|c| c.calendar_id == "synthetic-cal-v1")
            .expect("inserted calendar must load");
        assert_eq!(round, &calendar);

        store
            .conn
            .execute_batch(
                "INSERT INTO venues (venue_id) VALUES ('IDX');
                 INSERT INTO providers (provider_id) VALUES ('bei');
                 INSERT INTO canonical_instruments
                 (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
                 VALUES ('inst-bbca', 'equity', NULL, 'ID1000109507', '[]');
                 INSERT INTO listings
                 (listing_id, canonical_instrument_id, venue_id, provider_id, symbol,
                  venue_segment, price_currency, settlement_currency, contract_type, source_product)
                 VALUES ('bei:IDX:BBCA:MB', 'inst-bbca', 'IDX', 'bei', 'BBCA',
                         'MB', 'IDR', 'IDR', 'spot', 'unit_test');",
            )
            .unwrap();
        let venues = store.load_listing_venues().unwrap();
        assert_eq!(
            venues.get(&ListingId::new("bei:IDX:BBCA:MB").unwrap()),
            Some(&VenueId::new("IDX").unwrap())
        );
    }
}
