//! Storage read helpers untuk Engine API (P14-07, P14-07-FIX).
//!
//! Semua fungsi baca-saja. DB dibuka via `SqliteMarketStore::open_existing_read_only`.
//! Dua `impl SqliteMarketStore` blocks di bawah menambah metode privat-crate untuk
//! akses SQL langsung tanpa mengubah crates/storage/src/ewmac.rs (A6).

use crate::ewmac::{StoredStrategyRun, StoredStrategyTrial};
use crate::SqliteMarketStore;
use aiges_domain::api::{LastRunInfo, SignalEntry, SignalsResponse, StatusResponse, TrialInfo};
use aiges_domain::{DomainError, DomainResult};
use rusqlite::{params, OptionalExtension};
use std::collections::BTreeMap;

/// Versi skema saat ini = jumlah migrasi yang ada.
pub const CURRENT_SCHEMA_VERSION: u32 = 23;

// ── impl block untuk dua fungsi yang sebelumnya di ewmac.rs (A6) ──────────

impl SqliteMarketStore {
    /// Muat payload JSON mentah akun untuk satu signal_id (P14-07, A6).
    /// Dikembalikan sebagai `serde_json::Value` — tidak pernah lewat float.
    pub(crate) fn api_load_raw_account_decisions_for_signal(
        &self,
        signal_id: &str,
    ) -> DomainResult<Vec<serde_json::Value>> {
        let storage_err = |e: rusqlite::Error| DomainError::StorageError(e.to_string());
        let mut stmt = self
            .conn
            .prepare(
                "SELECT payload_json FROM strategy_account_decisions
                 WHERE signal_id = ?1 ORDER BY rowid ASC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![signal_id], |r| r.get::<_, String>(0))
            .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
            .map_err(storage_err)?;
        let mut out = Vec::with_capacity(rows.len());
        for text in rows {
            let val: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| DomainError::StorageError(format!("corrupt account decision: {e}")))?;
            out.push(val);
        }
        Ok(out)
    }

    /// Muat run strategi paling terakhir berdasarkan started_at DESC (P14-07, A6).
    pub(crate) fn api_load_latest_strategy_run(&self) -> DomainResult<Option<StoredStrategyRun>> {
        let storage_err = |e: rusqlite::Error| DomainError::StorageError(e.to_string());
        let run_id_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT run_id FROM strategy_runs ORDER BY started_at DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        match run_id_opt {
            None => Ok(None),
            Some(run_id) => self.load_strategy_run(&run_id),
        }
    }

    /// Muat payload_json mentah (serde_json::Value) dari strategy_decisions untuk
    /// instrumen ini (opsional). A7: payload tersimpan apa adanya, tidak pernah
    /// lewat deserialize→serialize yang bisa membuang field baru.
    ///
    /// Bila `instrument` None → semua instrumen.
    /// Urutan: decision_time ASC, signal_id ASC.
    pub(crate) fn api_load_raw_decisions(
        &self,
        instrument: Option<&str>,
    ) -> DomainResult<Vec<(String, serde_json::Value)>> {
        let storage_err = |e: rusqlite::Error| DomainError::StorageError(e.to_string());
        // Gunakan UPPER() normalisasi seperti load_strategy_decisions yang ada.
        let sql_all = "SELECT signal_id, payload_json FROM strategy_decisions
                       ORDER BY decision_time ASC, signal_id ASC";
        let sql_instr = "SELECT signal_id, payload_json FROM strategy_decisions
                         WHERE UPPER(instrument) = UPPER(?1)
                         ORDER BY decision_time ASC, signal_id ASC";

        let rows: Vec<(String, String)> = match instrument {
            None => {
                let mut stmt = self.conn.prepare(sql_all).map_err(storage_err)?;
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                    .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
                    .map_err(storage_err)?
            }
            Some(instr) => {
                let mut stmt = self.conn.prepare(sql_instr).map_err(storage_err)?;
                stmt.query_map(params![instr], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
                .map_err(storage_err)?
            }
        };

        let mut out = Vec::with_capacity(rows.len());
        for (sig_id, json_text) in rows {
            // A7: deserialize ke Value saja — semua field terjaga termasuk yang ditambah P0B-05.
            let val: serde_json::Value = serde_json::from_str(&json_text).map_err(|e| {
                DomainError::StorageError(format!("corrupt strategy_decisions row: {e}"))
            })?;
            out.push((sig_id, val));
        }
        Ok(out)
    }
}

// ── Status ────────────────────────────────────────────────────────────────

/// Buat respons GET /v1/status dari DB.
pub fn load_status_response(
    store: &SqliteMarketStore,
    server_time: &str,
) -> DomainResult<StatusResponse> {
    let last_run = store.api_load_latest_strategy_run()?.map(|r| {
        let (status, new_decisions_count) = match &r.outcome {
            Some(o) => (o.status.clone(), Some(o.new_decisions_count)),
            None => ("INCOMPLETE".to_string(), None),
        };
        LastRunInfo {
            run_id: r.run_id,
            strategy_id: r.strategy_id,
            instrument: r.instrument,
            started_at: r.started_at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            status,
            new_decisions_count,
        }
    });

    Ok(StatusResponse {
        api_version: "v1",
        engine_version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: CURRENT_SCHEMA_VERSION,
        server_time: server_time.to_string(),
        last_run,
    })
}

// ── Signals ───────────────────────────────────────────────────────────────

/// Buat respons GET /v1/signals.
///
/// A2: `instrument` opsional — None berarti semua instrumen.
/// `limit` 1..=500, default 100.
/// Sinyal diurutkan terbaru dulu (decision_time DESC).
/// A7: payload tersimpan apa adanya (tidak pernah lewat struct→float).
/// `trials` hanya memuat trial yang dirujuk oleh signals yang dikembalikan.
pub fn load_signals_response(
    store: &SqliteMarketStore,
    instrument: Option<&str>,
    limit: usize,
    generated_at: &str,
) -> DomainResult<SignalsResponse> {
    if limit == 0 || limit > 500 {
        return Err(DomainError::ValidationError(
            "limit must be between 1 and 500".to_string(),
        ));
    }

    // A7: muat payload_json mentah — tidak pernah lewat deserialize→re-serialize struct.
    let mut raw = store.api_load_raw_decisions(instrument)?;

    // Urutkan terbaru dulu (decision_time DESC, signal_id DESC).
    raw.sort_unstable_by(|a, b| {
        let ta =
            a.1.get("decision_time")
                .and_then(|v| v.as_str())
                .unwrap_or("");
        let tb =
            b.1.get("decision_time")
                .and_then(|v| v.as_str())
                .unwrap_or("");
        tb.cmp(ta).then_with(|| b.0.cmp(&a.0))
    });

    // Terapkan limit.
    raw.truncate(limit);

    // Kumpulkan signal_id → decision + account decisions.
    let mut signals = Vec::with_capacity(raw.len());
    // Kumpulkan trial hash yang dirujuk.
    let mut referenced_trial_hashes: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();

    for (signal_id, decision_val) in &raw {
        // Kumpulkan trial_hash dari account decisions untuk referensi trials.
        let raw_accounts = store.api_load_raw_account_decisions_for_signal(signal_id)?;
        for acc in &raw_accounts {
            if let Some(h) = acc.get("trial_hash_sha256").and_then(|v| v.as_str()) {
                referenced_trial_hashes.insert(h.to_string());
            }
        }
        signals.push(SignalEntry {
            decision: decision_val.clone(),
            accounts: raw_accounts,
        });
    }

    // A2: trials hanya yang dirujuk signals yang dikembalikan.
    let all_trials: Vec<StoredStrategyTrial> = store.load_strategy_trials(None)?;
    let mut trials: BTreeMap<String, TrialInfo> = BTreeMap::new();
    for t in &all_trials {
        if !referenced_trial_hashes.contains(&t.trial_hash_sha256) {
            continue;
        }
        let identity: serde_json::Value = serde_json::from_str(&t.identity_json)
            .map_err(|e| DomainError::StorageError(format!("corrupt trial identity: {e}")))?;
        let swap_mode = identity
            .get("swap_mode")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let cost_model_version = identity
            .get("cost_model_version")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        trials.insert(
            t.trial_hash_sha256.clone(),
            TrialInfo {
                swap_mode,
                cost_model_version,
            },
        );
    }

    Ok(SignalsResponse {
        api_version: "v1",
        generated_at: generated_at.to_string(),
        trials,
        signals,
    })
}
