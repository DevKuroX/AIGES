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
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aiges_data::providers::exness::{
    rate_limiter::extract_ws_strike_threshold, ExnessBlockingClient,
};
use aiges_data::recorder::{
    classify_feed_interruption, classify_instrument, exness_instrument_venue_id,
    parse_exness_trade_sessions_to_calendar, FeedEventKind, InstrumentAssetClass,
    PreSignalTickBuffer, RecorderConfig, RecordingTier, WatchlistEntry, WatchlistRegistry,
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
    /// Subset of `gap_events_recorded` recorded at startup for the interval between the last
    /// verified persisted tick and this restart (`P0A-10-F2`).
    pub restart_gap_events_recorded: usize,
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
    let default_path = PathBuf::from("config/venue_holidays.exness_fx_v0_2.toml");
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
/// Official recorder data label per asset class (K-8: crypto CFD is the official Exness
/// venue, no longer `test_only_mechanics`). Old segments keep their recorded label.
pub fn data_label_for_asset_class(asset_class: InstrumentAssetClass) -> &'static str {
    match asset_class {
        InstrumentAssetClass::CryptoCfd => "live_crypto_cfd",
        InstrumentAssetClass::ForexMajor => "live_forex_major",
        InstrumentAssetClass::Other => "live_other",
    }
}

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
             pass --holidays-config or run from the repo root so config/venue_holidays.exness_fx_v0_2.toml is found"
        )),
    }
}

/// Per-instrument batching thresholds derived from [`RecorderConfig`] (owner decision P0A-10
/// Bab 3.3): flush when the pending buffer reaches `batch_size` ticks OR `interval` has elapsed
/// since the first tick of the current batch, whichever comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlushPolicy {
    pub batch_size: usize,
    pub interval: Duration,
}

impl FlushPolicy {
    pub fn from_config(config: &RecorderConfig) -> Self {
        Self {
            batch_size: config.flush_batch_size.max(1),
            interval: Duration::from_millis(config.flush_interval_ms.max(1)),
        }
    }

    pub fn buffer_full(&self, pending_len: usize) -> bool {
        pending_len >= self.batch_size
    }

    pub fn interval_elapsed(&self, since_batch_start: Duration) -> bool {
        since_batch_start >= self.interval
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GapEventCounters {
    pub gap: usize,
    pub closed: usize,
    pub deferred: usize,
}

/// Flushes one instrument's pending ticks as a single `.atks` v2 frame. Returns `true` when a
/// frame was written (empty buffers are skipped, never written as empty frames).
pub fn flush_instrument_batch(
    store: &mut SqliteMarketStore,
    segments_dir: &Path,
    period_tag: &str,
    entry: &WatchlistEntry,
    buf: &mut Vec<StoredTick>,
) -> Result<bool, String> {
    if buf.is_empty() {
        return Ok(false);
    }
    let seg_id = format!("{}-{}", entry.instrument, period_tag);
    store
        .append_tick_frame(
            segments_dir,
            &seg_id,
            &entry.instrument,
            entry.tier.as_str(),
            &entry.data_label,
            entry.point_digits,
            buf,
        )
        .map_err(|e| e.to_string())?;
    buf.clear();
    Ok(true)
}

/// Flushes every registered instrument's pending buffer (disconnect, shutdown, segment change).
pub fn flush_all_instruments(
    store: &mut SqliteMarketStore,
    segments_dir: &Path,
    period_tag: &str,
    entries: &[WatchlistEntry],
    pending: &mut BTreeMap<String, Vec<StoredTick>>,
    frames_flushed: &mut u64,
) -> Result<(), String> {
    for entry in entries {
        if let Some(buf) = pending.get_mut(&entry.instrument) {
            if flush_instrument_batch(store, segments_dir, period_tag, entry, buf)? {
                *frames_flushed += 1;
            }
        }
    }
    Ok(())
}

/// Handles a WS disconnect (simulated or real): flushes all pending ticks FIRST (buffered ticks
/// must never be dropped on disconnect, M4), then records the classified feed event per
/// instrument without filling gaps (NFR-07).
#[allow(clippy::too_many_arguments)]
pub fn handle_feed_disconnect(
    store: &mut SqliteMarketStore,
    segments_dir: &Path,
    period_tag: &str,
    entries: &[WatchlistEntry],
    pending: &mut BTreeMap<String, Vec<StoredTick>>,
    frames_flushed: &mut u64,
    calendars: &[VenueCalendar],
    pre_signal_buf: &mut PreSignalTickBuffer,
    disc_start: DateTime<Utc>,
    disc_end: DateTime<Utc>,
    reason_prefix: &str,
    counters: &mut GapEventCounters,
) -> Result<(), String> {
    flush_all_instruments(
        store,
        segments_dir,
        period_tag,
        entries,
        pending,
        frames_flushed,
    )?;
    for entry in entries {
        let venue = exness_instrument_venue_id(&entry.instrument);
        let (kind, reason) = classify_feed_interruption(&venue, disc_start, calendars, true);
        pre_signal_buf.on_gap_event(&entry.instrument);
        store
            .record_tick_gap_event(
                &entry.instrument,
                kind.as_str(),
                disc_start,
                disc_end,
                &format!("{reason_prefix} ({reason})"),
                disc_end,
            )
            .map_err(|e| e.to_string())?;
        match kind {
            FeedEventKind::Closed => counters.closed += 1,
            FeedEventKind::DeferredNoProvider => counters.deferred += 1,
            FeedEventKind::Gap | FeedEventKind::ProviderUnavailable => counters.gap += 1,
        }
    }
    Ok(())
}

/// Records a reasoned `GAP` for the interval between the last verified persisted tick of a
/// prior run and this restart whenever the market is `OPEN` at restart (`P0A-10-F2`, M5). A
/// crash can lose at most the unflushed buffer window (`<= flush_interval_ms`); that interval is
/// recorded explicitly instead of disappearing silently. Closed/deferred markets are covered by
/// the existing startup classification and are never recorded as `GAP`.
pub fn record_restart_gaps(
    store: &mut SqliteMarketStore,
    segments_dir: &Path,
    entries: &[WatchlistEntry],
    restart_utc: DateTime<Utc>,
    calendars: &[VenueCalendar],
    max_unflushed_ms: u64,
) -> Result<usize, String> {
    let mut recorded = 0usize;
    for entry in entries {
        let Some(last_ts_us) = store
            .latest_verified_tick_receive_ts_us(&entry.instrument, segments_dir)
            .map_err(|e| e.to_string())?
        else {
            continue;
        };
        let Some(gap_start) = DateTime::<Utc>::from_timestamp_micros(last_ts_us) else {
            continue;
        };
        if restart_utc <= gap_start {
            continue;
        }
        let venue = exness_instrument_venue_id(&entry.instrument);
        let (kind, reason) = classify_feed_interruption(&venue, restart_utc, calendars, false);
        if kind != FeedEventKind::Gap {
            continue;
        }
        let gap_reason = format!(
            "recorder_restart_gap_since_last_persisted_tick ({reason}; unflushed buffer window <= {max_unflushed_ms} ms)"
        );
        store
            .record_tick_gap_event(
                &entry.instrument,
                FeedEventKind::Gap.as_str(),
                gap_start,
                restart_utc,
                &gap_reason,
                restart_utc,
            )
            .map_err(|e| e.to_string())?;
        recorded += 1;
    }
    Ok(recorded)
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

        if asset_class == InstrumentAssetClass::CryptoCfd
            && (trade_mode.eq_ignore_ascii_case("trading_disabled") || trade_mode.is_empty())
        {
            return Err(format!(
                "BLOCKED: crypto CFD '{sym}' trade_mode is '{trade_mode}' (not active)"
            ));
        }

        let data_label = data_label_for_asset_class(asset_class);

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

    // P0A-10 F2 (M5): a restart after a crash/shutdown records the interval since the last
    // verified persisted tick as a reasoned GAP while the market is OPEN (never silent loss).
    let restart_gap_events_recorded = record_restart_gaps(
        &mut store,
        &segments_dir,
        &registered_entries,
        now_utc,
        &calendars,
        params.config.flush_interval_ms,
    )?;

    // Evaluate startup availability strictly from versioned VenueCalendar (F-34).
    let mut gap_counters = GapEventCounters {
        gap: restart_gap_events_recorded,
        closed: 0,
        deferred: 0,
    };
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
                gap_counters.closed += 1;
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
                gap_counters.deferred += 1;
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

    runtime.block_on(async {
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                ctrlc_flag.store(true, Ordering::SeqCst);
            }
        });

        let mut ws_strikes = 0u32;
        let flush_policy = FlushPolicy::from_config(&params.config);
        // Timestamp of the first tick in the current pending batch, per instrument.
        let mut batch_started_at: BTreeMap<String, Instant> = BTreeMap::new();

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
                    handle_feed_disconnect(
                        &mut store,
                        &segments_dir,
                        &period_tag,
                        &registered_entries,
                        &mut pending_batches,
                        &mut frames_flushed_total,
                        &calendars,
                        &mut pre_signal_buf,
                        disc_start,
                        disc_end,
                        "simulated WS disconnect",
                        &mut gap_counters,
                    )?;
                    batch_started_at.clear();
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
                                let pending_len = pending_batches
                                    .get(&inst)
                                    .map(Vec::len)
                                    .unwrap_or(0);
                                if pending_len == 1 {
                                    // First tick of a new batch starts the flush timer.
                                    batch_started_at.insert(inst.clone(), Instant::now());
                                }
                                if flush_policy.buffer_full(pending_len) {
                                    if let (Some(entry), Some(buf)) = (
                                        registered_entries.iter().find(|e| e.instrument == inst),
                                        pending_batches.get_mut(&inst),
                                    ) {
                                        if flush_instrument_batch(
                                            &mut store,
                                            &segments_dir,
                                            &period_tag,
                                            entry,
                                            buf,
                                        )? {
                                            frames_flushed_total += 1;
                                        }
                                        batch_started_at.insert(inst.clone(), Instant::now());
                                    }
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
                        handle_feed_disconnect(
                            &mut store,
                            &segments_dir,
                            &period_tag,
                            &registered_entries,
                            &mut pending_batches,
                            &mut frames_flushed_total,
                            &calendars,
                            &mut pre_signal_buf,
                            disc_start,
                            disc_end,
                            "WS connection dropped",
                            &mut gap_counters,
                        )?;
                        batch_started_at.clear();
                        break;
                    }
                    Err(_) | Ok(Some(Ok(_))) => {}
                }

                // Time-based flush: per instrument, 5 s after its first buffered tick
                // (whichever comes first vs. the 256-tick batch limit).
                for entry in &registered_entries {
                    let pending_len = pending_batches
                        .get(&entry.instrument)
                        .map(Vec::len)
                        .unwrap_or(0);
                    if pending_len == 0 {
                        continue;
                    }
                    let elapsed = batch_started_at
                        .get(&entry.instrument)
                        .map(Instant::elapsed)
                        .unwrap_or_default();
                    if flush_policy.interval_elapsed(elapsed) {
                        if let Some(buf) = pending_batches.get_mut(&entry.instrument) {
                            if flush_instrument_batch(
                                &mut store,
                                &segments_dir,
                                &period_tag,
                                entry,
                                buf,
                            )? {
                                frames_flushed_total += 1;
                            }
                        }
                        batch_started_at.insert(entry.instrument.clone(), Instant::now());
                    }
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

    flush_all_instruments(
        &mut store,
        &segments_dir,
        &period_tag,
        &registered_entries,
        &mut pending_batches,
        &mut frames_flushed_total,
    )?;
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
        gap_events_recorded: gap_counters.gap,
        restart_gap_events_recorded,
        closed_events_recorded: gap_counters.closed,
        deferred_events_recorded: gap_counters.deferred,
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
    fn crypto_cfd_uses_official_venue_label_not_test_only_mechanics() {
        assert_eq!(
            data_label_for_asset_class(InstrumentAssetClass::CryptoCfd),
            "live_crypto_cfd"
        );
        assert_eq!(
            data_label_for_asset_class(InstrumentAssetClass::ForexMajor),
            "live_forex_major"
        );
        assert_ne!(
            data_label_for_asset_class(InstrumentAssetClass::CryptoCfd),
            "test_only_mechanics"
        );
    }

    #[test]
    fn forex_major_without_holiday_config_fails_closed() {
        let err = holiday_overlay_for("EURUSD", InstrumentAssetClass::ForexMajor, None)
            .expect_err("forex major without holiday config must be refused (F-40)");
        assert!(err.starts_with("BLOCKED:"), "{err}");
        assert!(err.contains("EURUSD"), "{err}");

        // Non-forex instruments never get the forex holiday overlay.
        let cfg = aiges_domain::load_venue_holidays_config_from_str(include_str!(
            "../../../config/venue_holidays.exness_fx_v0_2.toml"
        ))
        .unwrap();
        assert!(
            holiday_overlay_for("BTCUSD", InstrumentAssetClass::CryptoCfd, Some(&cfg))
                .unwrap()
                .is_none()
        );
        assert!(
            holiday_overlay_for("BTCUSD", InstrumentAssetClass::CryptoCfd, None)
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

    fn synthetic_open_monday_calendar() -> VenueCalendar {
        aiges_data::recorder::parse_exness_trade_sessions_to_calendar(
            "EURUSD",
            &serde_json::json!([{
                "trade_mode": "enabled",
                "week_start_time": "Mon, 00:00:00",
                "week_end_time": "Mon, 23:59:59"
            }]),
            aiges_domain::utc_from_text("2026-12-21T00:00:00Z").unwrap(),
            2,
            None,
        )
        .unwrap()
    }

    fn eurusd_entry() -> WatchlistEntry {
        WatchlistEntry {
            instrument: "EURUSD".to_string(),
            tier: RecordingTier::Active,
            asset_class: InstrumentAssetClass::ForexMajor,
            data_label: "live_forex_major".to_string(),
            point_digits: 5,
        }
    }

    fn stored_tick(ts_us: i64) -> StoredTick {
        StoredTick {
            receive_ts_us: ts_us,
            event_ts_us: Some(ts_us - 1_000),
            bid_pts: 108_500,
            ask_pts: 108_510,
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aiges-recorder-{tag}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn flush_policy_defaults_are_256_ticks_or_5_seconds() {
        let cfg = RecorderConfig::default();
        let policy = FlushPolicy::from_config(&cfg);
        assert_eq!(policy.batch_size, 256);
        assert_eq!(policy.interval, Duration::from_millis(5_000));
        assert!(!policy.buffer_full(255));
        assert!(policy.buffer_full(256));
        assert!(!policy.interval_elapsed(Duration::from_millis(4_999)));
        assert!(policy.interval_elapsed(Duration::from_millis(5_000)));
    }

    /// P0A-10 F2 (M3): 1000 ticks under the 256-tick / 5 s policy must produce 4 frames
    /// (256 + 256 + 256 + 232), never one frame per tick, and every tick must remain readable.
    #[test]
    fn batching_writes_one_frame_per_256_ticks_for_1000_ticks() {
        let dir = temp_dir("batching");
        let seg_dir = dir.join("ticks");
        let mut store = SqliteMarketStore::open(&dir.join("aiges.sqlite")).unwrap();
        let entry = eurusd_entry();
        let policy = FlushPolicy::from_config(&RecorderConfig::default());
        let mut pending: BTreeMap<String, Vec<StoredTick>> = BTreeMap::new();
        let mut frames_flushed = 0u64;
        let base_us = 1_766_300_000_000_000i64;

        for i in 0..1_000i64 {
            pending
                .entry(entry.instrument.clone())
                .or_default()
                .push(stored_tick(base_us + i * 1_000));
            let len = pending.get(&entry.instrument).map(Vec::len).unwrap_or(0);
            if policy.buffer_full(len)
                && flush_instrument_batch(
                    &mut store,
                    &seg_dir,
                    "r1",
                    &entry,
                    pending.get_mut(&entry.instrument).unwrap(),
                )
                .unwrap()
            {
                frames_flushed += 1;
            }
        }
        if flush_instrument_batch(
            &mut store,
            &seg_dir,
            "r1",
            &entry,
            pending.get_mut(&entry.instrument).unwrap(),
        )
        .unwrap()
        {
            frames_flushed += 1;
        }

        assert_eq!(frames_flushed, 4, "1000 ticks -> ceil(1000/256) = 4 frames");
        assert!(pending.get(&entry.instrument).unwrap().is_empty());
        let bytes = std::fs::read(seg_dir.join("EURUSD-r1.atks")).unwrap();
        let (ticks, frames, corrupt) = aiges_storage::verify_atks_bytes(&bytes);
        assert!(!corrupt);
        assert_eq!(frames, 4);
        assert_eq!(ticks.len(), 1_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P0A-10 F2 (M4): a disconnect must flush buffered ticks BEFORE recording the gap event.
    #[test]
    fn disconnect_flushes_pending_buffer_before_recording_gap() {
        let dir = temp_dir("disconnect");
        let seg_dir = dir.join("ticks");
        let mut store = SqliteMarketStore::open(&dir.join("aiges.sqlite")).unwrap();
        let entry = eurusd_entry();
        let calendars = vec![synthetic_open_monday_calendar()];
        let base_us = aiges_domain::utc_from_text("2026-12-21T09:59:00Z")
            .unwrap()
            .timestamp_micros();
        let mut pending: BTreeMap<String, Vec<StoredTick>> = BTreeMap::new();
        pending.insert(
            "EURUSD".to_string(),
            vec![
                stored_tick(base_us),
                stored_tick(base_us + 1_000),
                stored_tick(base_us + 2_000),
            ],
        );
        let mut frames_flushed = 0u64;
        let mut pre_buf = PreSignalTickBuffer::new(60);
        let mut counters = GapEventCounters::default();
        let disc_start = aiges_domain::utc_from_text("2026-12-21T10:00:00Z").unwrap();
        let disc_end = aiges_domain::utc_from_text("2026-12-21T10:00:02Z").unwrap();

        handle_feed_disconnect(
            &mut store,
            &seg_dir,
            "r1",
            std::slice::from_ref(&entry),
            &mut pending,
            &mut frames_flushed,
            &calendars,
            &mut pre_buf,
            disc_start,
            disc_end,
            "simulated WS disconnect",
            &mut counters,
        )
        .unwrap();

        assert_eq!(frames_flushed, 1, "disconnect must flush the pending batch");
        assert!(pending.get("EURUSD").unwrap().is_empty());
        let bytes = std::fs::read(seg_dir.join("EURUSD-r1.atks")).unwrap();
        let (ticks, frames, corrupt) = aiges_storage::verify_atks_bytes(&bytes);
        assert!(!corrupt);
        assert_eq!((frames, ticks.len()), (1, 3));
        assert_eq!(counters.gap, 1);
        let gaps = store.load_tick_gap_events().unwrap();
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].event_kind, "PROVIDER_UNAVAILABLE");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P0A-10 F2 (M5): after a restart, the interval between the last verified persisted tick
    /// and the restart is recorded as a reasoned GAP while the market is OPEN; never for a
    /// fresh data dir and never as GAP when the market is closed.
    #[test]
    fn restart_records_reasoned_gap_from_last_verified_tick_only_when_open() {
        let dir = temp_dir("restart-gap");
        let seg_dir = dir.join("ticks");
        let mut store = SqliteMarketStore::open(&dir.join("aiges.sqlite")).unwrap();
        let entry = eurusd_entry();
        let cal = synthetic_open_monday_calendar();
        let last_ts_us = aiges_domain::utc_from_text("2026-12-21T09:59:55Z")
            .unwrap()
            .timestamp_micros();
        store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-prev",
                "EURUSD",
                "active",
                "live_forex_major",
                5,
                &[stored_tick(last_ts_us - 1_000_000), stored_tick(last_ts_us)],
            )
            .unwrap();

        let restart = aiges_domain::utc_from_text("2026-12-21T10:00:00Z").unwrap();
        let n = record_restart_gaps(
            &mut store,
            &seg_dir,
            std::slice::from_ref(&entry),
            restart,
            std::slice::from_ref(&cal),
            5_000,
        )
        .unwrap();
        assert_eq!(n, 1);
        let gaps = store.load_tick_gap_events().unwrap();
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].instrument, "EURUSD");
        assert_eq!(gaps[0].event_kind, "GAP");
        assert_eq!(
            aiges_domain::utc_from_text(&gaps[0].start_utc).unwrap(),
            DateTime::<Utc>::from_timestamp_micros(last_ts_us).unwrap()
        );
        assert_eq!(
            aiges_domain::utc_from_text(&gaps[0].end_utc).unwrap(),
            restart
        );
        assert!(
            gaps[0]
                .reason
                .contains("recorder_restart_gap_since_last_persisted_tick"),
            "reason must identify the restart gap: {}",
            gaps[0].reason
        );
        assert!(gaps[0].reason.contains("<= 5000 ms"), "{}", gaps[0].reason);

        // Fresh data dir: no prior persisted tick -> no fabricated restart gap.
        let fresh_dir = temp_dir("restart-gap-fresh");
        let mut fresh_store = SqliteMarketStore::open(&fresh_dir.join("aiges.sqlite")).unwrap();
        let n_fresh = record_restart_gaps(
            &mut fresh_store,
            &fresh_dir.join("ticks"),
            std::slice::from_ref(&entry),
            restart,
            std::slice::from_ref(&cal),
            5_000,
        )
        .unwrap();
        assert_eq!(n_fresh, 0);
        assert!(fresh_store.load_tick_gap_events().unwrap().is_empty());

        // Market closed at restart (Saturday) -> not recorded as GAP.
        let saturday = aiges_domain::utc_from_text("2026-12-26T10:00:00Z").unwrap();
        let n_closed = record_restart_gaps(
            &mut store,
            &seg_dir,
            std::slice::from_ref(&entry),
            saturday,
            std::slice::from_ref(&cal),
            5_000,
        )
        .unwrap();
        assert_eq!(n_closed, 0);
        assert_eq!(store.load_tick_gap_events().unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&fresh_dir);
    }
}
