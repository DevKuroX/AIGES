//! Headless Price Recorder runtime (A-11, F-34, F-35, F-36, F-37, FR-DATA-02, FR-DATA-10, FR-DATA-11, FR-PLAT-01).
//!
//! Runs in the worker process (no UI), holds the per-data-dir `InstanceLock`, verifies
//! `.atks` segments (v1 and v2) on startup, enforces demo-only credentials + watchlist capacity
//! limits, builds and persists versioned `VenueCalendar` from Exness `trade_sessions` (UTC) +
//! versioned holiday TOML config (no hardcoded sessions/holidays), classifies `CLOSED` /
//! `DEFERRED_NO_PROVIDER` / `GAP` / `PROVIDER_UNAVAILABLE` without filling gaps, audits rejected
//! ticks in `tick_rejections`, maintains `PreSignalTickBuffer`, and flushes lossless `.atks` v2
//! frames to disk + SQLite index.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aiges_data::providers::exness::{
    rate_limiter::extract_ws_strike_threshold, ExnessBlockingClient,
};
use aiges_data::recorder::{
    classify_feed_interruption, classify_instrument, exness_instrument_venue_id,
    parse_exness_trade_sessions_to_calendar, FeedEventKind, InstrumentAssetClass,
    PreSignalTickBuffer, RecorderConfig, RecordingTier, WatchlistRegistry,
};
use aiges_domain::{load_venue_holidays_config, VenueCalendar, VenueHolidayConfig};
use aiges_storage::{SqliteMarketStore, StartupScanReport, StoredTick};
use chrono::{DateTime, NaiveDate, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio_tungstenite::tungstenite::Message;

use crate::exness_credentials::load_exness_demo_credentials;
use crate::exness_ws::{
    connect_and_subscribe_ticks, extract_tick_field_structure, parse_exness_ws_tick,
    WsTickParseOutcome,
};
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
    pub holidays_config: Option<PathBuf>,
    pub summary_out: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TickRateStats {
    pub total_ticks: u64,
    pub missing_event_ts: u64,
    pub active_seconds_observed: usize,
    pub median_per_sec: f64,
    pub p95_per_sec: f64,
    pub max_per_sec: u64,
    pub interval_ms_median: f64,
    pub interval_ms_p95: f64,
    pub interval_ms_max: f64,
    pub spread_pts_median: i64,
    pub spread_pts_p99: i64,
    pub spread_pts_max: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecorderRunSummary {
    pub started_utc: String,
    pub finished_utc: String,
    pub duration_seconds: f64,
    pub account_id_masked: String,
    pub negotiated_subprotocol: Option<String>,
    pub ws_strike_threshold: u32,
    pub holiday_config_version: Option<String>,
    pub holiday_config_sha256: Option<String>,
    pub provider_calendars_persisted: usize,
    /// Instruments whose provider `trade_sessions` could not be parsed or persisted (F-41).
    pub provider_calendar_errors: Vec<(String, String)>,
    pub startup_scan: StartupScanReport,
    pub registered_instruments: Vec<(String, String, String, u8)>,
    pub rejected_instruments: Vec<(String, String, String)>,
    pub disconnects_total: u32,
    pub reconnects_succeeded: u32,
    pub frames_flushed_total: u64,
    pub ticks_recorded_per_instrument: BTreeMap<String, TickRateStats>,
    pub ticks_rejected_total: u64,
    pub ticks_rejected_by_reason: BTreeMap<String, u64>,
    pub gap_events_recorded: usize,
    pub closed_events_recorded: usize,
    pub deferred_events_recorded: usize,
    pub pre_signal_buffer_counts: BTreeMap<String, usize>,
    pub sample_tick_field_structure: Option<serde_json::Value>,
}

fn percentile_u64(sorted: &[u64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)] as f64
}

fn percentile_i64(sorted: &[i64], p: f64) -> i64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn compute_rate_stats(
    total: u64,
    missing_event_ts: u64,
    per_sec_map: &BTreeMap<i64, u64>,
    intervals_us: &[i64],
    spreads_pts: &[i64],
) -> TickRateStats {
    let mut sec_vals: Vec<u64> = per_sec_map.values().copied().collect();
    sec_vals.sort_unstable();
    let mut iv_ms: Vec<u64> = intervals_us
        .iter()
        .filter(|&&d| d >= 0)
        .map(|&d| (d as u64) / 1_000)
        .collect();
    iv_ms.sort_unstable();
    let mut sp = spreads_pts.to_vec();
    sp.sort_unstable();

    TickRateStats {
        total_ticks: total,
        missing_event_ts,
        active_seconds_observed: sec_vals.len(),
        median_per_sec: percentile_u64(&sec_vals, 0.50),
        p95_per_sec: percentile_u64(&sec_vals, 0.95),
        max_per_sec: sec_vals.last().copied().unwrap_or(0),
        interval_ms_median: percentile_u64(&iv_ms, 0.50),
        interval_ms_p95: percentile_u64(&iv_ms, 0.95),
        interval_ms_max: iv_ms.last().copied().unwrap_or(0) as f64,
        spread_pts_median: percentile_i64(&sp, 0.50),
        spread_pts_p99: percentile_i64(&sp, 0.99),
        spread_pts_max: sp.last().copied().unwrap_or(0),
    }
}

/// Processes a single parsed WS tick outcome (`F-35`, `F-36`):
/// - `Accepted` -> pushes into pre-signal buffer + pending `.atks` v2 batch (never fills missing `event_ts_us`).
/// - `Rejected` -> audits into `tick_rejections` table + counters, NEVER enters `.atks` or buffer.
#[allow(clippy::too_many_arguments)]
pub fn apply_ws_tick_outcome(
    outcome: WsTickParseOutcome,
    store: &SqliteMarketStore,
    pre_signal_buf: &mut PreSignalTickBuffer,
    pending_batches: &mut BTreeMap<String, Vec<StoredTick>>,
    totals: &mut BTreeMap<String, u64>,
    missing_event_ts_counts: &mut BTreeMap<String, u64>,
    per_sec_counts: &mut BTreeMap<String, BTreeMap<i64, u64>>,
    last_rx_us: &mut BTreeMap<String, i64>,
    intervals_us: &mut BTreeMap<String, Vec<i64>>,
    spreads_pts: &mut BTreeMap<String, Vec<i64>>,
    ticks_rejected_total: &mut u64,
    ticks_rejected_by_reason: &mut BTreeMap<String, u64>,
) -> Result<Option<String>, String> {
    match outcome {
        WsTickParseOutcome::Accepted { instrument, tick } => {
            pre_signal_buf.push(&instrument, tick);
            *totals.entry(instrument.clone()).or_insert(0) += 1;
            if tick.event_ts_us.is_none() {
                *missing_event_ts_counts
                    .entry(instrument.clone())
                    .or_insert(0) += 1;
            }
            if let Some(&prev) = last_rx_us.get(&instrument) {
                intervals_us
                    .entry(instrument.clone())
                    .or_default()
                    .push(tick.receive_ts_us.saturating_sub(prev));
            }
            last_rx_us.insert(instrument.clone(), tick.receive_ts_us);
            spreads_pts
                .entry(instrument.clone())
                .or_default()
                .push(tick.ask_pts - tick.bid_pts);

            let sec_bucket = tick.receive_ts_us / 1_000_000;
            *per_sec_counts
                .entry(instrument.clone())
                .or_default()
                .entry(sec_bucket)
                .or_insert(0) += 1;
            pending_batches
                .entry(instrument.clone())
                .or_default()
                .push(StoredTick {
                    receive_ts_us: tick.receive_ts_us,
                    event_ts_us: tick.event_ts_us,
                    bid_pts: tick.bid_pts,
                    ask_pts: tick.ask_pts,
                });
            Ok(Some(instrument))
        }
        WsTickParseOutcome::Rejected(rej) => {
            let rx_dt =
                DateTime::<Utc>::from_timestamp_micros(rej.receive_ts_us).unwrap_or_else(Utc::now);
            store
                .record_tick_rejection(
                    &rej.instrument,
                    &rej.reason,
                    rx_dt,
                    rej.raw_bid.as_deref(),
                    rej.raw_ask.as_deref(),
                    rej.raw_event_ts.as_deref(),
                )
                .map_err(|e| e.to_string())?;
            *ticks_rejected_total += 1;
            *ticks_rejected_by_reason.entry(rej.reason).or_insert(0) += 1;
            Ok(None)
        }
        WsTickParseOutcome::IgnoredNonTick => Ok(None),
    }
}

/// Pure daily UTC rollover trigger for F-42 (owner decision 2.5):
/// returns true when `now_utc.date_naive() > *last_refresh_day`, updating `*last_refresh_day`
/// and invoking `on_refresh` without requiring a WebSocket reconnect.
pub fn check_daily_calendar_refresh_tick<F>(
    last_refresh_day: &mut NaiveDate,
    now_utc: DateTime<Utc>,
    on_refresh: F,
) -> bool
where
    F: FnOnce(DateTime<Utc>),
{
    let today_utc = now_utc.date_naive();
    if today_utc > *last_refresh_day {
        on_refresh(now_utc);
        *last_refresh_day = today_utc;
        true
    } else {
        false
    }
}

fn load_optional_holiday_config(
    explicit: Option<&PathBuf>,
) -> Result<Option<VenueHolidayConfig>, String> {
    if let Some(p) = explicit {
        return load_venue_holidays_config(p)
            .map(Some)
            .map_err(|e| format!("failed to load --holidays-config '{}': {e}", p.display()));
    }
    let default_path = PathBuf::from("config/venue_holidays.exness_fx_v0_1.toml");
    if default_path.exists() {
        return load_venue_holidays_config(&default_path)
            .map(Some)
            .map_err(|e| format!("failed to load default holiday config: {e}"));
    }
    Ok(None)
}

/// Picks the holiday overlay for one instrument's provider calendar (F-34, F-40).
///
/// Exness `trade_sessions` carries no holidays, so a forex major calendar built without the
/// versioned holiday config would mark 25 Dec / 1 Jan as OPEN. Fail closed instead.
fn holiday_overlay_for<'a>(
    sym: &str,
    asset_class: InstrumentAssetClass,
    holiday_cfg: Option<&'a VenueHolidayConfig>,
) -> Result<Option<&'a VenueHolidayConfig>, String> {
    if asset_class != InstrumentAssetClass::ForexMajor {
        return Ok(None);
    }
    match holiday_cfg {
        Some(cfg) => Ok(Some(cfg)),
        None => Err(format!(
            "BLOCKED: forex major '{sym}' requires a venue holiday config (F-34/F-40); \
             pass --holidays-config or run from the repo root so config/venue_holidays.exness_fx_v0_1.toml is found"
        )),
    }
}

pub fn run_price_recorder(params: RecorderRunParams) -> Result<RecorderRunSummary, String> {
    std::fs::create_dir_all(&params.data_dir)
        .map_err(|e| format!("failed to create data_dir: {e}"))?;
    let _lock = InstanceLock::acquire(&params.data_dir)?;
    let db_path = params.data_dir.join(&params.db_file);
    let segments_dir = params.data_dir.join("ticks");
    let mut store = SqliteMarketStore::open(&db_path).map_err(|e| e.to_string())?;

    let holiday_cfg = load_optional_holiday_config(params.holidays_config.as_ref())?;

    // 1. Startup integrity scan for truncated/corrupt .atks segments (v1 and v2)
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

    // 3. Validate instrument conditions, persist provider trade_sessions calendars (0002),
    //    and register watchlist with capacity limits (F-34).
    let mut watchlist = WatchlistRegistry::new(
        params.config.max_active_instruments,
        params.config.max_discovery_instruments,
    );
    let mut rejected_instruments = Vec::new();
    let mut provider_calendars_persisted = 0usize;
    let mut provider_calendar_errors: Vec<(String, String)> = Vec::new();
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
            continue;
        }

        // Persist provider trade_sessions into versioned 0002 venue_calendars (F-34).
        if let Some(ts_val) = cond.get("trade_sessions") {
            let hol_overlay = holiday_overlay_for(&sym, asset_class, holiday_cfg.as_ref())?;
            match parse_exness_trade_sessions_to_calendar(&sym, ts_val, now_utc, 14, hol_overlay) {
                Ok(cal) => {
                    store
                        .persist_venue_calendar(&cal)
                        .map_err(|e| e.to_string())?;
                    provider_calendars_persisted += 1;
                }
                Err(e) => provider_calendar_errors.push((sym.clone(), e)),
            }
        }
    }

    let registered_entries = watchlist.entries().to_vec();
    if registered_entries.is_empty() {
        return Err("no valid instruments registered in Price Recorder watchlist".to_string());
    }

    let mut calendars: Vec<VenueCalendar> =
        store.load_venue_calendars().map_err(|e| e.to_string())?;
    let mut last_calendar_refresh_day: NaiveDate = now_utc.date_naive();

    // Evaluate startup availability strictly from versioned VenueCalendar (F-34).
    let mut closed_events_recorded = 0usize;
    let mut gap_events_recorded = 0usize;
    let mut deferred_events_recorded = 0usize;
    for entry in &registered_entries {
        let venue = exness_instrument_venue_id(&entry.instrument);
        let (kind, reason) = classify_feed_interruption(&venue, now_utc, &calendars, false);
        match kind {
            FeedEventKind::Closed => {
                store
                    .record_tick_gap_event(
                        &entry.instrument,
                        kind.as_str(),
                        now_utc,
                        now_utc,
                        &reason,
                        now_utc,
                    )
                    .map_err(|e| e.to_string())?;
                closed_events_recorded += 1;
            }
            FeedEventKind::DeferredNoProvider => {
                store
                    .record_tick_gap_event(
                        &entry.instrument,
                        kind.as_str(),
                        now_utc,
                        now_utc,
                        &reason,
                        now_utc,
                    )
                    .map_err(|e| e.to_string())?;
                deferred_events_recorded += 1;
            }
            FeedEventKind::Gap | FeedEventKind::ProviderUnavailable => {}
        }
    }

    let ws_creds = load_exness_demo_credentials()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to build Tokio runtime: {e}"))?;

    let stop_file = params.data_dir.join(STOP_FILE_NAME);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let ctrlc_flag = stop_flag.clone();

    let run_started_utc = Utc::now();
    let started_utc = run_started_utc.to_rfc3339();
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
    let mut missing_event_ts_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut last_rx_us: BTreeMap<String, i64> = BTreeMap::new();
    let mut intervals_us: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut spreads_pts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut ticks_rejected_total = 0u64;
    let mut ticks_rejected_by_reason: BTreeMap<String, u64> = BTreeMap::new();
    let mut sample_tick_field_structure: Option<serde_json::Value> = None;

    for e in &registered_entries {
        totals.insert(e.instrument.clone(), 0);
        missing_event_ts_counts.insert(e.instrument.clone(), 0);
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
    // F-37: ISO week-based year (%G) + run start timestamp so a restart after a crash never
    // appends to a (possibly torn) older segment file.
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
                        let venue = exness_instrument_venue_id(&entry.instrument);
                        let (kind, reason) =
                            classify_feed_interruption(&venue, disc_start, &calendars, true);
                        pre_signal_buf.on_gap_event(&entry.instrument);
                        store
                            .record_tick_gap_event(
                                &entry.instrument,
                                kind.as_str(),
                                disc_start,
                                disc_end,
                                &format!("simulated WS disconnect ({reason})"),
                                disc_end,
                            )
                            .map_err(|e| e.to_string())?;
                        match kind {
                            FeedEventKind::Closed => closed_events_recorded += 1,
                            FeedEventKind::DeferredNoProvider => deferred_events_recorded += 1,
                            FeedEventKind::Gap | FeedEventKind::ProviderUnavailable => {
                                gap_events_recorded += 1;
                            }
                        }
                    }
                    break;
                }

                match tokio::time::timeout(Duration::from_millis(500), stream.next()).await {
                    Ok(Some(Ok(Message::Text(txt)))) => {
                        let receive_ts_us = Utc::now().timestamp_micros();
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                            let outcome = parse_exness_ws_tick(&val, receive_ts_us, |s| {
                                digits_map.get(s).copied()
                            });
                            if sample_tick_field_structure.is_none()
                                && matches!(outcome, WsTickParseOutcome::Accepted { .. })
                            {
                                sample_tick_field_structure =
                                    Some(extract_tick_field_structure(&val));
                            }
                            if let Some(inst) = apply_ws_tick_outcome(
                                outcome,
                                &store,
                                &mut pre_signal_buf,
                                &mut pending_batches,
                                &mut totals,
                                &mut missing_event_ts_counts,
                                &mut per_sec_counts,
                                &mut last_rx_us,
                                &mut intervals_us,
                                &mut spreads_pts,
                                &mut ticks_rejected_total,
                                &mut ticks_rejected_by_reason,
                            )? {
                                if pending_batches
                                    .get(&inst)
                                    .map(Vec::len)
                                    .unwrap_or(0)
                                    >= params.config.flush_batch_size
                                {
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
                            let venue = exness_instrument_venue_id(&entry.instrument);
                            let (kind, reason) =
                                classify_feed_interruption(&venue, disc_start, &calendars, true);
                            pre_signal_buf.on_gap_event(&entry.instrument);
                            store
                                .record_tick_gap_event(
                                    &entry.instrument,
                                    kind.as_str(),
                                    disc_start,
                                    disc_end,
                                    &format!("WS connection dropped ({reason})"),
                                    disc_end,
                                )
                                .map_err(|e| e.to_string())?;
                            match kind {
                                FeedEventKind::Closed => closed_events_recorded += 1,
                                FeedEventKind::DeferredNoProvider => deferred_events_recorded += 1,
                                FeedEventKind::Gap | FeedEventKind::ProviderUnavailable => {
                                    gap_events_recorded += 1;
                                }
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

                // F-42 (owner decision 2.5): daily calendar refresh driven by UTC day rollover
                // timer inside the active loop, independent of WS reconnects.
                check_daily_calendar_refresh_tick(&mut last_calendar_refresh_day, Utc::now(), |refresh_at| {
                    for entry in &registered_entries {
                        if let Ok(cond) = client.get_instrument_condition(&entry.instrument) {
                            if let Some(ts_val) = cond.get("trade_sessions") {
                                let hol_overlay = holiday_overlay_for(
                                    &entry.instrument,
                                    entry.asset_class,
                                    holiday_cfg.as_ref(),
                                )
                                .unwrap_or(None);
                                match parse_exness_trade_sessions_to_calendar(
                                    &entry.instrument,
                                    ts_val,
                                    refresh_at,
                                    14,
                                    hol_overlay,
                                ) {
                                    Ok(cal) => match store.persist_venue_calendar(&cal) {
                                        Ok(()) => provider_calendars_persisted += 1,
                                        Err(e) => provider_calendar_errors
                                            .push((entry.instrument.clone(), e.to_string())),
                                    },
                                    Err(e) => provider_calendar_errors
                                        .push((entry.instrument.clone(), e)),
                                }
                            }
                        }
                    }
                    if let Ok(reloaded) = store.load_venue_calendars() {
                        calendars = reloaded;
                    }
                });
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
        let miss = missing_event_ts_counts
            .get(&entry.instrument)
            .copied()
            .unwrap_or(0);
        let empty_sec = BTreeMap::new();
        let stats = compute_rate_stats(
            tot,
            miss,
            per_sec_counts.get(&entry.instrument).unwrap_or(&empty_sec),
            intervals_us
                .get(&entry.instrument)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
            spreads_pts
                .get(&entry.instrument)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        );
        ticks_recorded_per_instrument.insert(entry.instrument.clone(), stats);
        pre_signal_buffer_counts.insert(
            entry.instrument.clone(),
            pre_signal_buf.len_for(&entry.instrument),
        );
    }

    let summary = RecorderRunSummary {
        started_utc,
        finished_utc: Utc::now().to_rfc3339(),
        duration_seconds: (run_start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        account_id_masked: account_masked,
        negotiated_subprotocol,
        ws_strike_threshold,
        holiday_config_version: holiday_cfg.as_ref().map(|h| h.version.clone()),
        holiday_config_sha256: holiday_cfg.as_ref().map(|h| h.sha256.clone()),
        provider_calendars_persisted,
        provider_calendar_errors,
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
        ticks_rejected_total,
        ticks_rejected_by_reason,
        gap_events_recorded,
        closed_events_recorded,
        deferred_events_recorded,
        pre_signal_buffer_counts,
        sample_tick_field_structure,
    };

    if let Some(out_path) = &params.summary_out {
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(&summary)
            .map_err(|e| format!("failed to serialize summary JSON: {e}"))?;
        std::fs::write(out_path, format!("{json}\n"))
            .map_err(|e| format!("failed to write summary JSON '{}': {e}", out_path.display()))?;
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exness_ws::RejectedTick;

    #[test]
    fn forex_major_without_holiday_config_fails_closed() {
        let err = holiday_overlay_for("EURUSD", InstrumentAssetClass::ForexMajor, None)
            .expect_err("forex major without holiday config must be refused (F-40)");
        assert!(err.starts_with("BLOCKED:"), "{err}");
        assert!(err.contains("EURUSD"), "{err}");

        // Non-forex instruments never get the forex holiday overlay.
        let cfg = aiges_domain::load_venue_holidays_config_from_str(include_str!(
            "../../../config/venue_holidays.exness_fx_v0_1.toml"
        ))
        .unwrap();
        assert!(holiday_overlay_for(
            "BTCUSD",
            InstrumentAssetClass::CryptoCfdTestOnly,
            Some(&cfg)
        )
        .unwrap()
        .is_none());
        assert!(
            holiday_overlay_for("BTCUSD", InstrumentAssetClass::CryptoCfdTestOnly, None)
                .unwrap()
                .is_none()
        );
        let picked = holiday_overlay_for("EURUSD", InstrumentAssetClass::ForexMajor, Some(&cfg))
            .unwrap()
            .expect("forex major gets the holiday overlay");
        assert!(picked
            .holiday_on(chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap())
            .is_some());
    }

    #[test]
    fn rejected_tick_is_audited_in_sqlite_and_never_enters_recording() {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        let mut pre_buf = PreSignalTickBuffer::new(60);
        let mut pending = BTreeMap::new();
        let mut totals = BTreeMap::new();
        let mut missing_ev = BTreeMap::new();
        let mut per_sec = BTreeMap::new();
        let mut last_rx = BTreeMap::new();
        let mut intervals = BTreeMap::new();
        let mut spreads = BTreeMap::new();
        let mut rej_total = 0u64;
        let mut rej_by_reason = BTreeMap::new();

        let outcome = WsTickParseOutcome::Rejected(RejectedTick {
            instrument: "EURUSD".to_string(),
            reason: "crossed_quote".to_string(),
            receive_ts_us: 1_766_300_000_000_000,
            raw_bid: Some("1.08530".to_string()),
            raw_ask: Some("1.08520".to_string()),
            raw_event_ts: Some("2026-12-21T08:00:00Z".to_string()),
        });

        let accepted = apply_ws_tick_outcome(
            outcome,
            &store,
            &mut pre_buf,
            &mut pending,
            &mut totals,
            &mut missing_ev,
            &mut per_sec,
            &mut last_rx,
            &mut intervals,
            &mut spreads,
            &mut rej_total,
            &mut rej_by_reason,
        )
        .unwrap();

        assert!(accepted.is_none());
        assert_eq!(pre_buf.len_for("EURUSD"), 0);
        assert!(pending.is_empty());
        assert_eq!(rej_total, 1);
        assert_eq!(rej_by_reason.get("crossed_quote"), Some(&1));

        let rows = store.load_tick_rejections().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instrument, "EURUSD");
        assert_eq!(rows[0].reason, "crossed_quote");
        assert_eq!(rows[0].raw_bid.as_deref(), Some("1.08530"));
        assert_eq!(rows[0].raw_ask.as_deref(), Some("1.08520"));
    }

    #[test]
    fn daily_calendar_refresh_triggers_on_utc_day_rollover_without_reconnect() {
        let mut last_day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let mut refreshes = 0u32;

        // Same UTC day (23:59:59Z) -> no refresh
        let t1 = aiges_domain::utc_from_text("2026-12-20T23:59:59Z").unwrap();
        assert!(!check_daily_calendar_refresh_tick(
            &mut last_day,
            t1,
            |_| {
                refreshes += 1;
            }
        ));
        assert_eq!(refreshes, 0);

        // Next UTC day (00:00:01Z) on continuous connection -> refreshes once
        let t2 = aiges_domain::utc_from_text("2026-12-21T00:00:01Z").unwrap();
        assert!(check_daily_calendar_refresh_tick(&mut last_day, t2, |_| {
            refreshes += 1;
        }));
        assert_eq!(refreshes, 1);
        assert_eq!(last_day, NaiveDate::from_ymd_opt(2026, 12, 21).unwrap());

        // Later same new UTC day -> no duplicate refresh
        let t3 = aiges_domain::utc_from_text("2026-12-21T12:00:00Z").unwrap();
        assert!(!check_daily_calendar_refresh_tick(
            &mut last_day,
            t3,
            |_| {
                refreshes += 1;
            }
        ));
        assert_eq!(refreshes, 1);
    }
}
