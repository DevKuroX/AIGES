//! API contract types for GET /v1/signals and GET /v1/status (P14-07, ADR-029).
//!
//! Angka tetap string desimal yang sama (via arbitrary_precision).
//! Field `accounts` adalah Vec payload tersimpan apa adanya (tanpa float).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Respons GET /v1/signals.
///
/// `trials`     : hash → metadata trial (swap_mode, cost_model_version)
/// `signals`    : terbaru dulu (decision_time DESC, signal_id DESC)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalsResponse {
    pub api_version: &'static str,
    /// RFC-3339 UTC saat respons dibuat.
    pub generated_at: String,
    /// Semua trial yang ada di DB untuk instrumen ini.
    /// key = trial_hash_sha256, value = TrialInfo.
    pub trials: BTreeMap<String, TrialInfo>,
    /// Daftar sinyal, terbaru dulu.
    pub signals: Vec<SignalEntry>,
}

/// Metadata trial — hanya swap_mode dan cost_model_version (kontrak signals.sample.json).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialInfo {
    pub swap_mode: String,
    pub cost_model_version: String,
}

/// Satu sinyal = satu decision + seluruh account decisions yang terkait, dikelompokkan per trial.
///
/// `decision`  : payload EwmacDecisionRecord tersimpan apa adanya (serde_json::Value).
/// `accounts`  : Vec payload EwmacAccountDecisionRecord tersimpan apa adanya.
///               Kosong bila tidak ada account decision untuk sinyal ini.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalEntry {
    /// Seluruh payload EwmacDecisionRecord; angka tetap string desimal yang sama.
    pub decision: serde_json::Value,
    /// Seluruh account decisions untuk sinyal ini, payload tersimpan apa adanya.
    pub accounts: Vec<serde_json::Value>,
}

/// Respons GET /v1/status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusResponse {
    pub api_version: &'static str,
    pub engine_version: String,
    pub schema_version: u32,
    /// RFC-3339 UTC waktu server saat permintaan diterima.
    pub server_time: String,
    /// Run strategi terakhir; None bila DB belum punya run sama sekali.
    pub last_run: Option<LastRunInfo>,
}

/// Ringkasan run strategi terakhir.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastRunInfo {
    pub run_id: String,
    pub strategy_id: String,
    pub instrument: String,
    pub started_at: String,
    /// "SUCCEEDED" / "FAILED" / "ABSTAIN" / "INCOMPLETE" (run tidak selesai).
    pub status: String,
    /// Jumlah keputusan baru di run ini; None bila run tidak selesai.
    pub new_decisions_count: Option<usize>,
}
