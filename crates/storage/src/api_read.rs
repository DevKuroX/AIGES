//! Storage read helpers untuk Engine API (P14-07).
//!
//! Fungsi di sini hanya membaca; tidak pernah menulis atau memulai transaksi tulis.
//! DB dibuka read-only oleh pemanggil via `SqliteMarketStore::open_existing_read_only`.

use crate::ewmac::{StoredStrategyRun, StoredStrategyTrial};
use crate::SqliteMarketStore;
use aiges_domain::api::{LastRunInfo, SignalEntry, SignalsResponse, StatusResponse, TrialInfo};
use aiges_domain::{DomainError, DomainResult};
use std::collections::BTreeMap;

/// Versi skema saat ini = jumlah migrasi yang ada.
pub const CURRENT_SCHEMA_VERSION: u32 = 23;

/// Buat respons GET /v1/status dari DB.
pub fn load_status_response(
    store: &SqliteMarketStore,
    server_time: &str,
) -> DomainResult<StatusResponse> {
    let last_run = load_latest_strategy_run(store)?.map(|r| {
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

/// Buat respons GET /v1/signals.
///
/// `instrument` wajib. `limit` 1..=500, default 100.
/// Sinyal diurutkan terbaru dulu (decision_time DESC, signal_id DESC).
/// Payload disajikan apa adanya — tidak pernah lewat float.
pub fn load_signals_response(
    store: &SqliteMarketStore,
    instrument: &str,
    limit: usize,
    generated_at: &str,
) -> DomainResult<SignalsResponse> {
    if limit == 0 || limit > 500 {
        return Err(DomainError::ValidationError(
            "limit must be between 1 and 500".to_string(),
        ));
    }

    // Muat semua trial (tidak per instrumen — trials bersifat global).
    let all_trials: Vec<StoredStrategyTrial> = store.load_strategy_trials(None)?;

    // Bangun map trial: hash → TrialInfo (swap_mode + cost_model_version dari identity_json).
    let mut trials: BTreeMap<String, TrialInfo> = BTreeMap::new();
    for t in &all_trials {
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

    // Muat decisions — query sudah ORDER BY decision_time ASC, signal_id ASC.
    // Kita butuh semua strategy_id; gunakan distinct trial strategy_id.
    // Karena instrumen bisa lintas strategy_id, muat dari semua strategy_id yang ada.
    let strategy_ids: Vec<String> = {
        let mut ids: Vec<String> = all_trials
            .iter()
            .map(|t| t.strategy_id.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if ids.is_empty() {
            // fallback: pakai strategy_id apapun — tidak ada sinyal kalau kosong
            ids.push(String::new());
        }
        ids
    };

    // Kumpulkan semua decision payload_json (raw) + muat account decisions raw.
    // Kita perlu raw JSON untuk mempertahankan string desimal.
    let raw_decisions = load_raw_decisions(store, &strategy_ids, instrument)?;

    // Urutkan terbaru dulu (decision_time DESC, signal_id DESC).
    // raw_decisions sudah ASC dari DB; balik.
    let mut raw_decisions = raw_decisions;
    raw_decisions.reverse();

    // Terapkan limit.
    raw_decisions.truncate(limit);

    // Untuk setiap decision, kumpulkan account decisions raw.
    let mut signals = Vec::with_capacity(raw_decisions.len());
    for (signal_id, decision_val) in raw_decisions {
        let raw_accounts = load_raw_account_decisions(store, &signal_id)?;
        signals.push(SignalEntry {
            decision: decision_val,
            accounts: raw_accounts,
        });
    }

    Ok(SignalsResponse {
        api_version: "v1",
        generated_at: generated_at.to_string(),
        trials,
        signals,
    })
}

/// Muat (signal_id, payload JSON Value) dari strategy_decisions untuk instrumen ini.
/// Urutan: decision_time ASC, signal_id ASC (sesuai DB index).
fn load_raw_decisions(
    store: &SqliteMarketStore,
    strategy_ids: &[String],
    instrument: &str,
) -> DomainResult<Vec<(String, serde_json::Value)>> {
    let mut out = Vec::new();
    for strategy_id in strategy_ids {
        if strategy_id.is_empty() {
            continue;
        }
        // Pakai fungsi storage yang sudah ada — EwmacDecisionRecord sudah ter-deserialize.
        // Re-serialize ke Value untuk mempertahankan arbitrary_precision decimal string.
        let decisions = store.load_strategy_decisions(strategy_id, instrument)?;
        for dec in decisions {
            let signal_id = dec.signal_id.clone();
            // Re-serialize ke Value; serde_json dengan arbitrary_precision menjaga string desimal.
            let val = serde_json::to_value(&dec)
                .map_err(|e| DomainError::StorageError(format!("re-serialize decision: {e}")))?;
            out.push((signal_id, val));
        }
    }
    // Jika ada dua strategy_id yang sama decision_time-nya, sort stabil.
    out.sort_by(|a, b| {
        let ta =
            a.1.get("decision_time")
                .and_then(|v| v.as_str())
                .unwrap_or("");
        let tb =
            b.1.get("decision_time")
                .and_then(|v| v.as_str())
                .unwrap_or("");
        ta.cmp(tb).then_with(|| a.0.cmp(&b.0))
    });
    Ok(out)
}

/// Muat seluruh account decision payload (Value) untuk satu signal_id.
fn load_raw_account_decisions(
    store: &SqliteMarketStore,
    signal_id: &str,
) -> DomainResult<Vec<serde_json::Value>> {
    // load_strategy_account_decisions butuh (strategy_id, instrument, trial_hash).
    // Gunakan query langsung via signal_id: pakai load_strategy_exit_events-style approach.
    // Karena tidak ada fungsi by signal_id, gunakan SQL langsung via raw helper.
    store.load_raw_account_decisions_for_signal(signal_id)
}

/// Muat run strategi paling terakhir (berdasarkan started_at DESC).
pub fn load_latest_strategy_run(
    store: &SqliteMarketStore,
) -> DomainResult<Option<StoredStrategyRun>> {
    store.load_latest_strategy_run()
}
