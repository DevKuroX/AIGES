//! Headless Price Recorder runtime (A-11, FR-DATA-02, FR-DATA-10, FR-DATA-11, FR-PLAT-01).
//!
//! Runs in the worker process (no UI), holds the per-data-dir `InstanceLock`, verifies
//! `.atks` segments on startup, enforces demo-only credentials + watchlist capacity limits,
//! classifies `CLOSED` vs `GAP`/`PROVIDER_UNAVAILABLE` without filling gaps, maintains the
//! `PreSignalTickBuffer`, and flushes lossless `.atks` frames to disk + SQLite index.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aiges_data::providers::exness::{
    rate_limiter::extract_ws_strike_threshold, ExnessBlockingClient,
};
use aiges_data::recorder::{
    classify_feed_interruption, classify_instrument, session_state_for_asset, InstrumentAssetClass,
    MarketSessionState, PreSignalTickBuffer, RecorderConfig, RecordingTier, WatchlistRegistry,
};
use aiges_storage::{SqliteMarketStore, StartupScanReport, StoredTick};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio_tungstenite::tungstenite::Message;

use crate::exness_credentials::load_exness_demo_credentials;
use crate::exness_ws::{connect_and_subscribe_ticks, parse_exness_ws_tick};
use crate::instance_lock::{InstanceLock, STOP_FILE_NAME};

#[derive(Debug, Clone)]
pub struct RecorderRunParams {
    pub data_dir: PathBuf,
    pub db_file: String,
    pub active_instruments: Vec<String>,
    pub discovery_instruments: Vec<String>,
    pub config: RecorderConfig,
    pub duration_sec: u64,
    pub simulate_disconnects: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct TickRateStats {
    pub total_ticks: u64,
    pub active_seconds_observed: usize,
    pub median_per_sec: f64,
    pub p95_per_sec: f64,
    pub max_per_sec: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecorderRunSummary {
    pub started_utc: String,
    pub finished_utc: String,
    pub duration_seconds: f64,
    pub account_id_masked: String,
    pub negotiated_subprotocol: Option<String>,
    pub ws_strike_threshold: u32,
    pub startup_scan: StartupScanReport,
    pub registered_instruments: Vec<(String, String, String, u8)>,
    pub rejected_instruments: Vec<(String, String, String)>,
    pub disconnects_total: u32,
    pub reconnects_succeeded: u32,
    pub frames_flushed_total: u64,
    pub ticks_recorded_per_instrument: BTreeMap<String, TickRateStats>,
    pub gap_events_recorded: usize,
    pub closed_events_recorded: usize,
    pub pre_signal_buffer_counts: BTreeMap<String, usize>,
}

fn compute_rate_stats(total: u64, per_sec_map: &BTreeMap<i64, u64>) -> TickRateStats {
    if per_sec_map.is_empty() {
        return TickRateStats {
            total_ticks: total,
            active_seconds_observed: 0,
            median_per_sec: 0.0,
            p95_per_sec: 0.0,
            max_per_sec: 0,
        };
    }
    let mut vals: Vec<u64> = per_sec_map.values().copied().collect();
    vals.sort_unstable();
    let n = vals.len();
    let pct = |p: f64| -> f64 {
        let idx = ((n - 1) as f64 * p).round() as usize;
        vals[idx.min(n - 1)] as f64
    };
    TickRateStats {
        total_ticks: total,
        active_seconds_observed: n,
        median_per_sec: pct(0.50),
        p95_per_sec: pct(0.95),
        max_per_sec: vals[n - 1],
    }
}

pub fn run_price_recorder(params: RecorderRunParams) -> Result<RecorderRunSummary, String> {
    std::fs::create_dir_all(&params.data_dir)
        .map_err(|e| format!("failed to create data_dir: {e}"))?;
    let _lock = InstanceLock::acquire(&params.data_dir)?;
    let db_path = params.data_dir.join(&params.db_file);
    let segments_dir = params.data_dir.join("ticks");
    let mut store = SqliteMarketStore::open(&db_path).map_err(|e| e.to_string())?;

    // 1. Startup integrity scan for truncated/corrupt .atks segments
    let startup_scan = store
        .scan_and_verify_tick_segments_on_startup(&segments_dir)
        .map_err(|e| e.to_string())?;

    // 2. Load credentials from OS credential store (ADR-035) + fail-closed demo guard
    let creds = load_exness_demo_credentials()?;
    let account_masked = creds.masked_account_id();
    let mut client = ExnessBlockingClient::new(creds).map_err(|e| e.to_string())?;
    let access_point = client.discover_access_point().map_err(|e| e.to_string())?;
    client.verify_demo_account().map_err(|e| e.to_string())?;
    let limits_json = client.get_and_apply_limits().map_err(|e| e.to_string())?;
    let ws_strike_threshold = extract_ws_strike_threshold(&limits_json);

    // 3. Validate instrument conditions & register watchlist with capacity limits
    let mut watchlist = WatchlistRegistry::new(
        params.config.max_active_instruments,
        params.config.max_discovery_instruments,
    );
    let mut rejected_instruments = Vec::new();
    let now_utc = Utc::now();

    let requested: Vec<(String, RecordingTier)> = params
        .active_instruments
        .iter()
        .map(|s| (s.trim().to_ascii_uppercase(), RecordingTier::Active))
        .chain(params.discovery_instruments.iter().map(|s| {
            (
                s.trim().to_ascii_uppercase(),
                RecordingTier::DiscoveryCalibration,
            )
        }))
        .collect();

    for (sym, tier) in requested {
        let cond = client
            .get_instrument_condition(&sym)
            .map_err(|e| format!("getInstrumentCondition({sym}) failed: {e}"))?;
        let category = cond.get("category").and_then(|v| v.as_str());
        let asset_class = classify_instrument(&sym, category);
        let trade_mode = cond
            .get("trade_mode")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let point_digits = cond
            .get("point_digits")
            .and_then(|v| v.as_u64())
            .unwrap_or(5) as u8;

        // Weekend crypto mechanics guard: must verify trade_mode is active, never force.
        if asset_class == InstrumentAssetClass::CryptoCfdTestOnly
            && (trade_mode.eq_ignore_ascii_case("trading_disabled") || trade_mode.is_empty())
        {
            return Err(format!(
                "BLOCKED: crypto CFD '{sym}' trade_mode is '{trade_mode}' (not active)"
            ));
        }

        let data_label = match asset_class {
            InstrumentAssetClass::CryptoCfdTestOnly => "test_only_mechanics",
            InstrumentAssetClass::ForexMajor => "live_forex_major",
            InstrumentAssetClass::Other => "live_other",
        };

        if let Err(err) = watchlist.register(&sym, tier, asset_class, data_label, point_digits) {
            let reason = err.to_string();
            store
                .record_watchlist_rejection(&sym, tier.as_str(), &reason, now_utc)
                .map_err(|e| e.to_string())?;
            rejected_instruments.push((sym, tier.as_str().to_string(), reason));
        }
    }

    let registered_entries = watchlist.entries().to_vec();
    if registered_entries.is_empty() {
        return Err("no valid instruments registered in Price Recorder watchlist".to_string());
    }

    // Record CLOSED status explicitly for any instrument whose market is currently closed
    // (never as GAP, never filled with synthetic ticks).
    let mut closed_events_recorded = 0usize;
    let mut gap_events_recorded = 0usize;
    for entry in &registered_entries {
        if session_state_for_asset(entry.asset_class, now_utc) == MarketSessionState::Closed {
            store
                .record_tick_gap_event(
                    &entry.instrument,
                    "CLOSED",
                    now_utc,
                    now_utc,
                    "market closed at recorder startup (Exness schedule)",
                    now_utc,
                )
                .map_err(|e| e.to_string())?;
            closed_events_recorded += 1;
        }
    }

    // Reload credentials for WS signing (keeps ExnessBlockingClient & WS decoupled)
    let ws_creds = load_exness_demo_credentials()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to build Tokio runtime: {e}"))?;

    let stop_file = params.data_dir.join(STOP_FILE_NAME);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let ctrlc_flag = stop_flag.clone();

    let started_utc = Utc::now().to_rfc3339();
    let run_start = Instant::now();
    let total_deadline = run_start + Duration::from_secs(params.duration_sec.max(5));
    let sub_instruments: Vec<String> = registered_entries
        .iter()
        .map(|e| e.instrument.clone())
        .collect();
    let digits_map: BTreeMap<String, u8> = registered_entries
        .iter()
        .map(|e| (e.instrument.clone(), e.point_digits))
        .collect();

    let mut pre_signal_buf = PreSignalTickBuffer::new(params.config.pre_signal_buffer_seconds);
    let mut pending_batches: BTreeMap<String, Vec<StoredTick>> = BTreeMap::new();
    let mut per_sec_counts: BTreeMap<String, BTreeMap<i64, u64>> = BTreeMap::new();
    let mut totals: BTreeMap<String, u64> = BTreeMap::new();
    for e in &registered_entries {
        totals.insert(e.instrument.clone(), 0);
        per_sec_counts.insert(e.instrument.clone(), BTreeMap::new());
    }

    let mut negotiated_subprotocol: Option<String> = None;
    let mut disconnects_total = 0u32;
    let mut reconnects_succeeded = 0u32;
    let mut frames_flushed_total = 0u64;
    let mut simulated_done = 0u32;
    let sim_interval = if params.simulate_disconnects > 0 {
        Duration::from_secs(
            (params.duration_sec / u64::from(params.simulate_disconnects + 1)).max(8),
        )
    } else {
        Duration::from_secs(86_400)
    };
    let mut next_sim_disconnect = run_start + sim_interval;
    // ISO week-based year (%G, not %Y) so 2026-12-28..31 and 2027-01-01..03 stay in 2026-W53,
    // plus the run start so a restart after a crash never appends to a (possibly torn) older file.
    let run_started_utc = Utc::now();
    let period_tag = format!(
        "{}-r{}",
        run_started_utc.format("%G-W%V"),
        run_started_utc.format("%Y%m%dT%H%M%SZ")
    );

    let flush_all = |store: &mut SqliteMarketStore,
                     pending: &mut BTreeMap<String, Vec<StoredTick>>,
                     frames_flushed: &mut u64|
     -> Result<(), String> {
        for entry in &registered_entries {
            if let Some(buf) = pending.get_mut(&entry.instrument) {
                if !buf.is_empty() {
                    let seg_id = format!("{}-{}", entry.instrument, period_tag);
                    store
                        .append_tick_frame(
                            &segments_dir,
                            &seg_id,
                            &entry.instrument,
                            entry.tier.as_str(),
                            &entry.data_label,
                            entry.point_digits,
                            buf,
                        )
                        .map_err(|e| e.to_string())?;
                    *frames_flushed += 1;
                    buf.clear();
                }
            }
        }
        Ok(())
    };

    runtime.block_on(async {
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                ctrlc_flag.store(true, Ordering::SeqCst);
            }
        });

        let mut ws_strikes = 0u32;
        let mut last_flush = Instant::now();
        let flush_every = Duration::from_millis(params.config.flush_interval_ms.max(200));

        'outer: while Instant::now() < total_deadline
            && !stop_flag.load(Ordering::SeqCst)
            && !stop_file.exists()
        {
            let conn_res =
                connect_and_subscribe_ticks(&access_point, &ws_creds, &sub_instruments).await;
            let mut stream = match conn_res {
                Ok((s, subproto)) => {
                    if negotiated_subprotocol.is_none() {
                        negotiated_subprotocol = subproto;
                    }
                    if disconnects_total > 0 {
                        reconnects_succeeded += 1;
                    }
                    ws_strikes = 0;
                    s
                }
                Err(err) => {
                    ws_strikes += 1;
                    if ws_strikes >= ws_strike_threshold {
                        return Err(format!(
                            "WS strike threshold reached ({ws_strikes}/{ws_strike_threshold}): {err}"
                        ));
                    }
                    let backoff = Duration::from_millis((500u64 << ws_strikes.min(4)).min(10_000));
                    tokio::time::sleep(backoff).await;
                    continue;
                }
            };

            loop {
                if Instant::now() >= total_deadline
                    || stop_flag.load(Ordering::SeqCst)
                    || stop_file.exists()
                {
                    let _ = stream.close(None).await;
                    break 'outer;
                }

                // Trigger simulated disconnect if requested (for live action reconnect proof)
                if simulated_done < params.simulate_disconnects
                    && Instant::now() >= next_sim_disconnect
                {
                    simulated_done += 1;
                    next_sim_disconnect = Instant::now() + sim_interval;
                    let disc_start = Utc::now();
                    let _ = stream.close(None).await;
                    disconnects_total += 1;
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let disc_end = Utc::now();
                    for entry in &registered_entries {
                        let kind = classify_feed_interruption(entry.asset_class, disc_start, true);
                        pre_signal_buf.on_gap_event(&entry.instrument);
                        store
                            .record_tick_gap_event(
                                &entry.instrument,
                                kind.as_str(),
                                disc_start,
                                disc_end,
                                "simulated WS disconnect for reconnect verification",
                                disc_end,
                            )
                            .map_err(|e| e.to_string())?;
                        if kind == aiges_data::recorder::FeedEventKind::Closed {
                            closed_events_recorded += 1;
                        } else {
                            gap_events_recorded += 1;
                        }
                    }
                    break;
                }

                match tokio::time::timeout(Duration::from_millis(500), stream.next()).await {
                    Ok(Some(Ok(Message::Text(txt)))) => {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                            if let Some((inst, tick)) =
                                parse_exness_ws_tick(&val, |s| digits_map.get(s).copied())
                            {
                                pre_signal_buf.push_tick(&inst, tick);
                                *totals.entry(inst.clone()).or_insert(0) += 1;
                                let sec_bucket = tick.ts_us / 1_000_000;
                                *per_sec_counts
                                    .entry(inst.clone())
                                    .or_default()
                                    .entry(sec_bucket)
                                    .or_insert(0) += 1;
                                let buf = pending_batches.entry(inst.clone()).or_default();
                                buf.push(StoredTick {
                                    ts_us: tick.ts_us,
                                    bid_pts: tick.bid_pts,
                                    ask_pts: tick.ask_pts,
                                });
                                if buf.len() >= params.config.flush_batch_size {
                                    flush_all(
                                        &mut store,
                                        &mut pending_batches,
                                        &mut frames_flushed_total,
                                    )?;
                                    last_flush = Instant::now();
                                }
                            }
                        }
                    }
                    Ok(Some(Ok(Message::Ping(p)))) => {
                        let _ = stream.send(Message::Pong(p)).await;
                    }
                    Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) => {
                        let disc_start = Utc::now();
                        disconnects_total += 1;
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        let disc_end = Utc::now();
                        for entry in &registered_entries {
                            let kind =
                                classify_feed_interruption(entry.asset_class, disc_start, true);
                            pre_signal_buf.on_gap_event(&entry.instrument);
                            store
                                .record_tick_gap_event(
                                    &entry.instrument,
                                    kind.as_str(),
                                    disc_start,
                                    disc_end,
                                    "WS connection dropped; reconnecting",
                                    disc_end,
                                )
                                .map_err(|e| e.to_string())?;
                            if kind == aiges_data::recorder::FeedEventKind::Closed {
                                closed_events_recorded += 1;
                            } else {
                                gap_events_recorded += 1;
                            }
                        }
                        break;
                    }
                    Err(_) | Ok(Some(Ok(_))) => {}
                }

                if last_flush.elapsed() >= flush_every {
                    flush_all(&mut store, &mut pending_batches, &mut frames_flushed_total)?;
                    last_flush = Instant::now();
                }
            }
        }
        Ok::<(), String>(())
    })?;

    flush_all(&mut store, &mut pending_batches, &mut frames_flushed_total)?;
    let _ = std::fs::remove_file(&stop_file);

    let mut ticks_recorded_per_instrument = BTreeMap::new();
    let mut pre_signal_buffer_counts = BTreeMap::new();
    for entry in &registered_entries {
        let tot = totals.get(&entry.instrument).copied().unwrap_or(0);
        let stats = compute_rate_stats(
            tot,
            per_sec_counts
                .get(&entry.instrument)
                .unwrap_or(&BTreeMap::new()),
        );
        ticks_recorded_per_instrument.insert(entry.instrument.clone(), stats);
        pre_signal_buffer_counts.insert(
            entry.instrument.clone(),
            pre_signal_buf.len_for(&entry.instrument),
        );
    }

    Ok(RecorderRunSummary {
        started_utc,
        finished_utc: Utc::now().to_rfc3339(),
        duration_seconds: (run_start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        account_id_masked: account_masked,
        negotiated_subprotocol,
        ws_strike_threshold,
        startup_scan,
        registered_instruments: registered_entries
            .into_iter()
            .map(|e| {
                (
                    e.instrument,
                    e.tier.as_str().to_string(),
                    e.data_label,
                    e.point_digits,
                )
            })
            .collect(),
        rejected_instruments,
        disconnects_total,
        reconnects_succeeded,
        frames_flushed_total,
        ticks_recorded_per_instrument,
        gap_events_recorded,
        closed_events_recorded,
        pre_signal_buffer_counts,
    })
}
