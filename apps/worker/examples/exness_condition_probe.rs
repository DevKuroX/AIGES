//! PoC alat: `getInstrumentCondition` untuk semua instrumen Exness (hanya GET).
//!
//! Tujuan P0A-12 (PoC Gate C): membuktikan jeda minimum per-operasi dan global
//! menghilangkan HTTP 429 pada beban yang dulu memicunya (337 request berurutan).
//!
//! Aturan:
//! - Hanya GET; tidak ada endpoint order atau mutasi state.
//! - Memakai `ExnessBlockingClient` produksi dan `aiges_worker::exness_credentials`.
//! - Memastikan akun demo sebelum request lain.
//! - Berhenti saat TOTAL 429 mencapai 5, bukan hanya 5 berturut-turut.
//! - Kurang dari 337 permintaan kondisi → keluar dengan error, bukan ringkasan sukses.
//! - Tidak mencetak nomor akun, API key, atau credential lain.
//! - Output ke stdout: JSON satu baris berisi ringkasan hasil (hanya bila valid).

use std::collections::HashMap;

use aiges_data::providers::exness::client::parse_available_instruments_json;
use aiges_data::providers::exness::{ExnessBlockingClient, ExnessClientError};
use aiges_worker::exness_credentials::load_exness_demo_credentials;
use serde_json::json;

/// Minimum number of `getInstrumentCondition` requests for a valid PoC run
/// (the load that triggered HTTP 429 in P0A-04).
const MIN_CONDITION_REQUESTS: usize = 337;
/// Stop the probe when the TOTAL number of HTTP 429 responses reaches this value
/// (not only consecutive 429s).
const TOTAL_429_ABORT: u64 = 5;

fn main() {
    let creds = match load_exness_demo_credentials() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("credential load failed: {e}");
            std::process::exit(1);
        }
    };

    let mut client = match ExnessBlockingClient::new(creds) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("client init failed: {e}");
            std::process::exit(1);
        }
    };

    // ── Discovery + demo guard ──
    if let Err(e) = client.discover_access_point() {
        eprintln!("discover_access_point failed: {e}");
        std::process::exit(1);
    }
    match client.verify_demo_account() {
        Ok(acct) => {
            if !acct.is_demo {
                eprintln!("REAL ACCOUNT REJECTED: demo guard");
                std::process::exit(1);
            }
            // Print masked account ID only (never the real number).
            eprintln!("account: {} (is_demo=true)", acct.account_id_masked);
        }
        Err(e) => {
            eprintln!("verify_demo_account failed: {e}");
            std::process::exit(1);
        }
    }

    // ── Fetch limits and apply ──
    if let Err(e) = client.get_and_apply_limits() {
        eprintln!("get_and_apply_limits failed: {e}");
        std::process::exit(1);
    }

    // ── Fetch instrument list (`{"instruments":["EURUSD", ...]}`) ──
    let instruments_json = match client.get_available_instruments() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("get_available_instruments failed: {e}");
            std::process::exit(1);
        }
    };
    let instruments = match parse_available_instruments_json(&instruments_json) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("invalid getAvailableInstrumentList response: {e}");
            std::process::exit(1);
        }
    };

    let total = instruments.len();
    eprintln!("instruments to probe: {total}");

    // ── Probe getInstrumentCondition for every instrument ──
    let mut condition_requests: usize = 0;
    let mut ok_count = 0u32;
    let mut err_count = 0u32;
    let mut rate_limit_abort = false;
    let mut category_counts: HashMap<String, u32> = HashMap::new();

    for sym in &instruments {
        condition_requests += 1;
        match client.get_instrument_condition(sym) {
            Ok(cond) => {
                let cat = cond
                    .get("category")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                *category_counts.entry(cat).or_insert(0) += 1;
                ok_count += 1;
            }
            Err(ExnessClientError::RepeatedRateLimit(n)) => {
                eprintln!("ABORT: {n} consecutive 429 responses; stopping probe");
                rate_limit_abort = true;
                err_count += 1;
                break;
            }
            Err(e) => {
                eprintln!("condition error for {sym}: {e}");
                err_count += 1;
            }
        }
        // Stop when the TOTAL number of 429 responses reaches the threshold,
        // not only when 5 arrive consecutively.
        let (_, total_429) = client.stats();
        if total_429 >= TOTAL_429_ABORT {
            eprintln!(
                "ABORT: total 429 responses reached {total_429} (threshold {TOTAL_429_ABORT}); stopping probe"
            );
            rate_limit_abort = true;
            break;
        }
    }

    let (requests_made, rate_limit_429_count) = client.stats();
    let retry_stats = client.retry_stats();

    if condition_requests < MIN_CONDITION_REQUESTS {
        eprintln!(
            "ERROR: only {condition_requests} getInstrumentCondition requests were made; at least {MIN_CONDITION_REQUESTS} are required for a valid PoC run"
        );
        std::process::exit(1);
    }

    let summary = json!({
        "instruments_total": total,
        "conditions_attempted": condition_requests,
        "conditions_ok": ok_count,
        "conditions_err": err_count,
        "rate_limit_abort": rate_limit_abort,
        "requests_made": requests_made,
        "rate_limit_429_count": rate_limit_429_count,
        "auth_1001_retries": retry_stats.auth_1001_retries,
        "body_read_retries": retry_stats.body_read_retries,
        "http_5xx_retries": retry_stats.http_5xx_retries,
        "transport_retries": retry_stats.transport_retries,
        "category_counts": category_counts,
    });
    println!("{}", serde_json::to_string(&summary).unwrap());
}
