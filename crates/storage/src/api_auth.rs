//! API device tokens, append-only command audit, and API-facing storage helpers
//! (`P14-10`, `FR-PLAT-02`, `FR-RISK-11`, `FR-BOT-09`, `NFR-08`).
//!
//! Token secrecy: only the SHA-256 hash of a device token is stored in
//! `api_device_events`; the raw token is returned once by the CLI and never
//! persisted. Command audit rows contain only time, device, command, result,
//! and reason — never a token, cookie, CSRF value, or request body.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aiges_domain::{
    utc_to_text, validate_non_empty_text, validate_safe_id, validate_sha256_hex, DomainError,
    DomainResult,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::SqliteMarketStore;

const API_DEVICE_TOKEN_HASH_DOMAIN: &[u8] = b"aiges.api_device_token.v1\0";

/// SHA-256 hash of a device token with a domain separator. Only this hex digest is
/// ever written to the database.
pub fn hash_api_device_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(API_DEVICE_TOKEN_HASH_DOMAIN);
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn storage_err(err: impl std::fmt::Display) -> DomainError {
    DomainError::StorageError(err.to_string())
}

/// Current device summary derived from append-only `api_device_events`.
/// Never contains a token or token hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiDeviceSummary {
    pub device_id: String,
    pub label: String,
    pub created_at: String,
    pub revoked: bool,
    pub revoked_at: Option<String>,
}

/// Authenticated device record returned to the API login handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiDeviceRecord {
    pub device_id: String,
    pub label: String,
    pub created_at: String,
}

/// Append-only command audit row (`api_command_events`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiCommandEventRecord {
    pub event_seq: i64,
    pub recorded_at: String,
    pub device_id: String,
    pub command: String,
    pub result: String,
    pub reason: String,
}

/// Adds a device by appending an `ADDED` event containing only the token hash.
pub fn add_api_device(
    store: &mut SqliteMarketStore,
    device_id: &str,
    label: &str,
    token_hash_sha256: &str,
    actor: &str,
    recorded_at: DateTime<Utc>,
) -> DomainResult<ApiDeviceSummary> {
    let device_id = validate_safe_id("device_id", device_id)?;
    let label = validate_non_empty_text("label", label)?;
    let token_hash_sha256 = validate_sha256_hex("token_hash_sha256", token_hash_sha256)?;
    let actor = validate_non_empty_text("actor", actor)?;
    let recorded_at_text = utc_to_text(&recorded_at);

    let duplicate: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM api_device_events
             WHERE event_kind = 'ADDED'
               AND (device_id = ?1 OR token_hash_sha256 = ?2)",
            params![device_id, token_hash_sha256],
            |r| r.get(0),
        )
        .map_err(storage_err)?;
    if duplicate > 0 {
        return Err(DomainError::ValidationError(
            "device_id or token hash already exists".to_string(),
        ));
    }

    store
        .conn
        .execute(
            "INSERT INTO api_device_events
             (device_id, event_kind, label, token_hash_sha256, actor, recorded_at)
             VALUES (?1, 'ADDED', ?2, ?3, ?4, ?5)",
            params![device_id, label, token_hash_sha256, actor, recorded_at_text],
        )
        .map_err(storage_err)?;

    Ok(ApiDeviceSummary {
        device_id,
        label,
        created_at: recorded_at_text,
        revoked: false,
        revoked_at: None,
    })
}

/// Appends a `REVOKED` event for an existing device. Revoking an already revoked
/// device is idempotent and appends no duplicate event.
pub fn revoke_api_device(
    store: &mut SqliteMarketStore,
    device_id: &str,
    actor: &str,
    recorded_at: DateTime<Utc>,
) -> DomainResult<ApiDeviceSummary> {
    let device_id = validate_safe_id("device_id", device_id)?;
    let actor = validate_non_empty_text("actor", actor)?;
    let recorded_at_text = utc_to_text(&recorded_at);

    let exists: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM api_device_events
             WHERE device_id = ?1 AND event_kind = 'ADDED'",
            params![device_id],
            |r| r.get(0),
        )
        .map_err(storage_err)?;
    if exists == 0 {
        return Err(DomainError::ValidationError(format!(
            "device '{device_id}' does not exist"
        )));
    }

    let already_revoked = api_device_is_revoked(store, &device_id)?;
    if !already_revoked {
        store
            .conn
            .execute(
                "INSERT INTO api_device_events
                 (device_id, event_kind, label, token_hash_sha256, actor, recorded_at)
                 VALUES (?1, 'REVOKED', NULL, NULL, ?2, ?3)",
                params![device_id, actor, recorded_at_text],
            )
            .map_err(storage_err)?;
    }

    list_api_devices(store)?
        .into_iter()
        .find(|d| d.device_id == device_id)
        .ok_or_else(|| DomainError::StorageError("device disappeared after revoke".to_string()))
}

/// Lists all devices derived from append-only device events, in creation order.
pub fn list_api_devices(store: &SqliteMarketStore) -> DomainResult<Vec<ApiDeviceSummary>> {
    let mut stmt = store
        .conn
        .prepare(
            "SELECT device_id, event_kind, label, recorded_at
             FROM api_device_events
             ORDER BY event_seq ASC",
        )
        .map_err(storage_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(storage_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_err)?;

    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, ApiDeviceSummary> = HashMap::new();
    for (device_id, event_kind, label, recorded_at) in rows {
        match event_kind.as_str() {
            "ADDED" => {
                if !by_id.contains_key(&device_id) {
                    order.push(device_id.clone());
                }
                by_id.insert(
                    device_id.clone(),
                    ApiDeviceSummary {
                        device_id,
                        label: label.unwrap_or_default(),
                        created_at: recorded_at,
                        revoked: false,
                        revoked_at: None,
                    },
                );
            }
            "REVOKED" => {
                if let Some(summary) = by_id.get_mut(&device_id) {
                    summary.revoked = true;
                    summary.revoked_at = Some(recorded_at);
                }
            }
            _ => {}
        }
    }
    Ok(order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect())
}

/// Constant-time verification of a presented device token against all stored
/// device hashes. Returns `None` for unknown or revoked devices so callers can
/// emit one uniform login failure response.
pub fn authenticate_api_device_token(
    store: &SqliteMarketStore,
    token: &str,
) -> DomainResult<Option<ApiDeviceRecord>> {
    let presented_hash = hash_api_device_token(token);
    let mut stmt = store
        .conn
        .prepare(
            "SELECT device_id, label, token_hash_sha256, recorded_at
             FROM api_device_events
             WHERE event_kind = 'ADDED'
             ORDER BY event_seq ASC",
        )
        .map_err(storage_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(storage_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_err)?;

    let mut matched: Option<ApiDeviceRecord> = None;
    for (device_id, label, stored_hash, created_at) in rows {
        let is_match = constant_time_eq(presented_hash.as_bytes(), stored_hash.as_bytes());
        if is_match {
            matched = Some(ApiDeviceRecord {
                device_id,
                label,
                created_at,
            });
        }
    }

    let Some(record) = matched else {
        return Ok(None);
    };
    if api_device_is_revoked(store, &record.device_id)? {
        return Ok(None);
    }
    Ok(Some(record))
}

/// True when the device does not exist or its latest event is `REVOKED`.
pub fn api_device_is_revoked(store: &SqliteMarketStore, device_id: &str) -> DomainResult<bool> {
    let latest: Option<String> = store
        .conn
        .query_row(
            "SELECT event_kind FROM api_device_events
             WHERE device_id = ?1
             ORDER BY event_seq DESC
             LIMIT 1",
            params![device_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_err)?;
    Ok(match latest.as_deref() {
        Some("ADDED") => false,
        Some("REVOKED") => true,
        _ => true,
    })
}

/// Appends one command audit row using a short-lived connection so a locked DB
/// never stalls a rejection response. Callers treat logging as best-effort after
/// the command decision; the kill switch write itself is never best-effort.
pub fn append_api_command_event(
    db_path: &Path,
    recorded_at: DateTime<Utc>,
    device_id: &str,
    command: &str,
    result: &str,
    reason: &str,
) -> DomainResult<()> {
    if !db_path.is_file() {
        return Err(DomainError::StorageError(
            "database file does not exist".to_string(),
        ));
    }
    let device_id = validate_non_empty_text("device_id", device_id)?;
    let command = validate_non_empty_text("command", command)?;
    let reason = validate_non_empty_text("reason", reason)?;
    if result != "accepted" && result != "rejected" {
        return Err(DomainError::ValidationError(
            "result must be 'accepted' or 'rejected'".to_string(),
        ));
    }
    let conn = Connection::open(db_path).map_err(storage_err)?;
    conn.busy_timeout(Duration::from_millis(150))
        .map_err(storage_err)?;
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA recursive_triggers = ON;")
        .map_err(storage_err)?;
    conn.execute(
        "INSERT INTO api_command_events
         (recorded_at, device_id, command, result, reason)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            utc_to_text(&recorded_at),
            device_id,
            command,
            result,
            reason
        ],
    )
    .map_err(storage_err)?;
    Ok(())
}

/// Reads append-only command audit rows (oldest first).
pub fn list_api_command_events(
    store: &SqliteMarketStore,
) -> DomainResult<Vec<ApiCommandEventRecord>> {
    let mut stmt = store
        .conn
        .prepare(
            "SELECT event_seq, recorded_at, device_id, command, result, reason
             FROM api_command_events
             ORDER BY event_seq ASC",
        )
        .map_err(storage_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ApiCommandEventRecord {
                event_seq: r.get(0)?,
                recorded_at: r.get(1)?,
                device_id: r.get(2)?,
                command: r.get(3)?,
                result: r.get(4)?,
                reason: r.get(5)?,
            })
        })
        .map_err(storage_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_err)?;
    Ok(rows)
}

/// Reads append-only command audit rows matching `command` and a `reason` prefix (oldest first).
/// Used for durable idempotency lookups of endpoints that have no dedicated request table
/// (e.g. `POST /v1/positions/{id}/tighten-stop`, `P21-04`).
pub fn find_api_command_events_by_reason_prefix(
    store: &SqliteMarketStore,
    command: &str,
    prefix: &str,
) -> DomainResult<Vec<ApiCommandEventRecord>> {
    let mut stmt = store
        .conn
        .prepare(
            "SELECT event_seq, recorded_at, device_id, command, result, reason
             FROM api_command_events
             WHERE command = ?1 AND substr(reason, 1, length(?2)) = ?2
             ORDER BY event_seq ASC",
        )
        .map_err(storage_err)?;
    let rows = stmt
        .query_map(params![command, prefix], |r| {
            Ok(ApiCommandEventRecord {
                event_seq: r.get(0)?,
                recorded_at: r.get(1)?,
                device_id: r.get(2)?,
                command: r.get(3)?,
                result: r.get(4)?,
                reason: r.get(5)?,
            })
        })
        .map_err(storage_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_err)?;
    Ok(rows)
}

/// Opens an existing current-schema database for API writes with a short busy
/// timeout, without running migrations and without creating a missing file.
/// Used so a locked DB yields a prompt 503 instead of a long migration wait.
pub fn open_api_write_store(path: &Path, busy_timeout_ms: u64) -> DomainResult<SqliteMarketStore> {
    if !path.is_file() {
        return Err(DomainError::StorageError(format!(
            "database '{}' does not exist",
            path.display()
        )));
    }
    let conn = Connection::open(path).map_err(storage_err)?;
    conn.busy_timeout(Duration::from_millis(busy_timeout_ms))
        .map_err(storage_err)?;
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA recursive_triggers = ON;")
        .map_err(storage_err)?;
    crate::migrations::require_current(&conn, crate::migrations::MIGRATIONS)
        .map_err(|e| DomainError::StorageError(format!("cannot open database: {e}")))?;
    let data_dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Ok(SqliteMarketStore {
        conn,
        data_dir: Some(data_dir),
        h1_read_queries: Cell::new(0),
        pending_strategy_commits: BTreeMap::new(),
    })
}

/// Lists account scopes that have at least one kill switch event. Returns an
/// error when the database cannot be read so the API can report fail-closed.
pub fn list_kill_switch_account_scopes_from_path(
    db_path: &Path,
    busy_timeout_ms: u64,
) -> Result<Vec<String>, String> {
    if !db_path.is_file() {
        return Err("database file does not exist".to_string());
    }
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("unable to open database read-only: {e}"))?;
    conn.busy_timeout(Duration::from_millis(busy_timeout_ms))
        .map_err(|e| format!("unable to configure busy_timeout: {e}"))?;
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT scope_key
             FROM kill_switch_events
             WHERE scope_type = 'account'
             ORDER BY scope_key ASC",
        )
        .map_err(|e| format!("failed to query kill_switch_events: {e}"))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| format!("failed to query kill_switch_events: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed to query kill_switch_events: {e}"))?;
    Ok(rows)
}

/// Convenience wrapper used by tests and tooling to read the token hash type
/// without touching private fields.
pub fn is_valid_sha256_hex(raw: &str) -> bool {
    validate_sha256_hex("value", raw).is_ok()
}
