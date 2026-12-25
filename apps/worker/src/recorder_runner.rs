//! Headless Price Recorder runtime (A-11, F-34, F-35, F-36, F-37, FR-DATA-02, FR-DATA-10, FR-DATA-11, FR-PLAT-01).
//!
//! Runs in the worker process (no UI), holds the per-data-dir `InstanceLock`, verifies
//! `.atks` segments (v1 and v2) on startup, enforces demo-only credentials + watchlist capacity
//! limits, builds and persists versioned `VenueCalendar` from Exness `trade_sessions` (UTC) +
//! versioned holiday TOML config (no hardcoded sessions/holidays), classifies `CLOSED` /
//! `DEFERRED_NO_PROVIDER` / `GAP` / `PROVIDER_UNAVAILABLE` without filling gaps, audits rejected
//! ticks in `tick_rejections`, maintains `PreSignalTickBuffer`, and flushes lossless `.atks` v2
//! frames to disk + SQLite index.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aiges_data::providers::exness::{
    rate_limiter::extract_ws_strike_threshold, ExnessBlockingClient, ExnessClientError,
    ExnessCredentials,
};
use aiges_data::recorder::{
    classify_feed_interruption, classify_instrument, exness_instrument_venue_id,
    parse_exness_trade_sessions_to_calendar_with_warnings, FeedEventKind, InstrumentAssetClass,
    PreSignalTickBuffer, RecorderConfig, RecordingTier, WatchlistEntry, WatchlistRegistry,
};
use aiges_domain::config::VENUE_CALENDAR_EXNESS_DEFAULT_PATH;
use aiges_domain::{load_venue_holidays_config, Clock, VenueCalendar, VenueHolidayConfig, VenueId};
use aiges_storage::{SqliteMarketStore, StartupScanReport, StoredTick};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio_tungstenite::tungstenite::Message;

use crate::clock::SystemClock;
use crate::exness_credentials::load_exness_demo_credentials;
use crate::exness_ws::{
    connect_and_subscribe_ticks, extract_tick_field_structure, parse_exness_ws_tick,
    WsConnectError, WsTickParseOutcome,
};
use crate::instance_lock::{
    acquire_engine_locks, canonicalize_db_path, clear_stale_stop_file, ReadyLock, STOP_FILE_NAME,
};

/// Horizon (days ahead, inclusive) projected when building provider venue calendars (`B3`).
pub const CALENDAR_PROJECTION_HORIZON_DAYS: i64 = 14;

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

/// Connection timing of the recorder loop. Tests inject short values; production uses `default()`.
#[derive(Debug, Clone)]
pub struct RecorderTiming {
    /// Upper bound for TCP + TLS + WS handshake + subscribe.
    pub connect_timeout: Duration,
    /// First reconnect delay; doubles per consecutive failure up to `backoff_max`.
    pub backoff_base: Duration,
    pub backoff_max: Duration,
    /// Pause after the provider rejected the handshake `ws_strike_threshold` times.
    pub strike_cooldown: Duration,
    /// A connection resets the backoff only after staying up this long.
    pub stable_after: Duration,
    /// Delay before retrying instruments whose daily calendar refresh failed.
    pub calendar_retry: Duration,
    /// A provider that answers pings has lost the connection when it stays silent this long
    /// after one.
    pub pong_timeout: Duration,
    /// Quiet majors are normal: P0A-01 measured up to 121 s between AUDUSD ticks in the Asian
    /// session. On a live connection only this many `gap_threshold_seconds` without a tick, for
    /// one instrument or for the whole feed, is recorded as `GAP`.
    pub silence_factor: i32,
}

impl Default for RecorderTiming {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(20),
            backoff_base: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            strike_cooldown: Duration::from_secs(900),
            stable_after: Duration::from_secs(30),
            calendar_retry: Duration::from_secs(600),
            pong_timeout: Duration::from_secs(10),
            silence_factor: 20,
        }
    }
}

impl RecorderTiming {
    fn backoff(&self, failures: u32) -> Duration {
        self.backoff_base
            .saturating_mul(1u32 << failures.saturating_sub(1).min(16))
            .min(self.backoff_max)
    }
}

pub type ConditionFetcher =
    Arc<dyn Fn(&str) -> Result<serde_json::Value, String> + Send + Sync + 'static>;

type CalendarFetchResults = Vec<(WatchlistEntry, Result<serde_json::Value, String>)>;

/// Everything the recorder loop needs from the provider session.
pub struct RecorderProvider {
    pub access_point: String,
    pub ws_creds: ExnessCredentials,
    pub account_masked: String,
    pub ws_strike_threshold: u32,
    /// Blocking `getInstrumentCondition`; never call it on an async thread (ADR-030).
    pub fetch_condition: ConditionFetcher,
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
    /// Calendar window expiry and provider-vs-config mismatch warnings (`P0A-17` B3, B6).
    pub calendar_warnings: Vec<String>,
    pub startup_scan: StartupScanReport,
    pub registered_instruments: Vec<(String, String, String, u8)>,
    pub rejected_instruments: Vec<(String, String, String)>,
    pub disconnects_total: u32,
    pub reconnects_succeeded: u32,
    pub connect_failures_total: u32,
    pub last_connect_error: Option<String>,
    /// Text messages that were valid JSON but not ticks (subscribe replies, provider errors).
    pub non_tick_messages_total: u64,
    /// Text messages that were not valid JSON, plus binary messages.
    pub malformed_messages_total: u64,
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
    let default_path = PathBuf::from(VENUE_CALENDAR_EXNESS_DEFAULT_PATH);
    if default_path.exists() {
        return load_venue_holidays_config(&default_path)
            .map(Some)
            .map_err(|e| format!("failed to load default venue calendar config: {e}"));
    }
    Ok(None)
}

/// Checks whether the 14-day calendar projection starting at `now_utc` extends beyond the
/// configured venue calendar window (`AUD-P0-RESEARCH-23`, P0A-17 B3). Emits a warning only
/// when at least one non-crypto instrument is registered.
pub fn calendar_window_expiry_warning(
    entries: &[WatchlistEntry],
    now_utc: DateTime<Utc>,
    cfg: Option<&VenueHolidayConfig>,
) -> Option<String> {
    if !entries
        .iter()
        .any(|e| e.asset_class != InstrumentAssetClass::CryptoCfd)
    {
        return None;
    }
    let cfg = cfg?;
    let first_day = now_utc.date_naive();
    let last_day = first_day + chrono::Duration::days(CALENDAR_PROJECTION_HORIZON_DAYS);
    if !cfg.covers_date(first_day) || !cfg.covers_date(last_day) {
        Some(format!(
            "WARNING: venue calendar config '{}' expires on {} (14-day projection {}..={} extends beyond valid_to); publish an updated config before expiry",
            cfg.version, cfg.valid_to, first_day, last_day
        ))
    } else {
        None
    }
}

fn push_calendar_warning(warnings: &mut Vec<String>, warning: String) {
    eprintln!("{warning}");
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

/// Picks the venue calendar config overlay for one instrument (K-25, F-34, F-40).
///
/// Crypto trades 24/7 and never uses the non-crypto calendar config. Non-crypto instruments
/// require both a loaded config AND an explicit listing in that config (no wildcards).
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
    // Crypto trades through holidays. Everything else (majors, crosses, metals, indices) must
    // be explicitly listed in the per-instrument venue calendar config (K-25 / F-40).
    if asset_class == InstrumentAssetClass::CryptoCfd {
        return Ok(None);
    }
    match holiday_cfg {
        Some(cfg) if cfg.has_instrument(sym) => Ok(Some(cfg)),
        Some(cfg) => Err(format!(
            "BLOCKED: '{sym}' is not listed in venue calendar config '{}' (K-25/F-40); add an explicit instrument entry before recording",
            cfg.version
        )),
        None => Err(format!(
            "BLOCKED: '{sym}' requires a venue calendar config (K-25/F-34/F-40); \
             pass --holidays-config or run from the repo root so {VENUE_CALENDAR_EXNESS_DEFAULT_PATH} is found"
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

/// Part of a feed loss with one market state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedLossSlice {
    pub kind: FeedEventKind,
    pub reason: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// Cuts `[start, end)` at every calendar boundary (UTC midnight, session open/close, calendar
/// version change) and classifies each part, so open hours inside a loss are never judged by the
/// market state of a single instant. Adjacent parts of the same kind are merged.
pub fn split_feed_loss_by_session(
    venue: &VenueId,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    calendars: &[VenueCalendar],
    is_disconnect: bool,
) -> Vec<FeedLossSlice> {
    let calendars: Vec<VenueCalendar> = calendars
        .iter()
        .filter(|c| c.venue_id == *venue)
        .cloned()
        .collect();
    let mut cuts = vec![start];
    cuts.extend(calendars.iter().map(|c| c.recorded_at));
    let mut date = start.date_naive();
    while date <= end.date_naive() {
        let midnight = date.and_time(NaiveTime::MIN).and_utc();
        cuts.push(midnight);
        for session in calendars
            .iter()
            .filter_map(|c| c.day_on(date))
            .flat_map(|d| &d.sessions)
        {
            let at = |raw: &str| {
                NaiveTime::parse_from_str(raw.trim(), "%H:%M:%S")
                    .or_else(|_| NaiveTime::parse_from_str(raw.trim(), "%H:%M"))
                    .ok()
                    .map(|t| date.and_time(t).and_utc())
            };
            cuts.extend(at(&session.open_time_local));
            // The final second of a session is still OPEN (F-42).
            cuts.extend(at(&session.close_time_local).map(|t| t + chrono::Duration::seconds(1)));
        }
        let Some(next) = date.succ_opt() else { break };
        date = next;
    }
    cuts.retain(|c| *c == start || (*c > start && *c < end));
    cuts.sort_unstable();
    cuts.dedup();

    let mut slices: Vec<FeedLossSlice> = Vec::new();
    for (i, cut) in cuts.iter().enumerate() {
        let slice_end = cuts.get(i + 1).copied().unwrap_or(end.max(start));
        let (kind, reason) = classify_feed_interruption(venue, *cut, &calendars, is_disconnect);
        match slices.last_mut() {
            Some(last) if last.kind == kind => last.end = slice_end,
            _ => slices.push(FeedLossSlice {
                kind,
                reason,
                start: *cut,
                end: slice_end,
            }),
        }
    }
    slices
}

fn count_feed_event(counters: &mut GapEventCounters, kind: FeedEventKind) {
    match kind {
        FeedEventKind::Closed => counters.closed += 1,
        FeedEventKind::DeferredNoProvider => counters.deferred += 1,
        FeedEventKind::Gap | FeedEventKind::ProviderUnavailable => counters.gap += 1,
    }
}

/// Records a finished feed loss (disconnect or silent feed): flushes all pending ticks FIRST
/// (buffered ticks must never be dropped on disconnect, M4), then records the classified feed
/// events per instrument without filling gaps (NFR-07).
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
    is_disconnect: bool,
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
        pre_signal_buf.on_gap_event(&entry.instrument);
        for slice in
            split_feed_loss_by_session(&venue, disc_start, disc_end, calendars, is_disconnect)
        {
            store
                .record_tick_gap_event(
                    &entry.instrument,
                    slice.kind.as_str(),
                    slice.start,
                    slice.end,
                    &format!("{reason_prefix} ({})", slice.reason),
                    disc_end,
                )
                .map_err(|e| e.to_string())?;
            count_feed_event(counters, slice.kind);
        }
    }
    Ok(())
}

/// Records the open hours in which one instrument sent no tick for longer than `threshold`
/// although the feed itself was alive.
fn record_instrument_silence(
    store: &SqliteMarketStore,
    instrument: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    threshold: chrono::Duration,
    calendars: &[VenueCalendar],
    counters: &mut GapEventCounters,
) -> Result<(), String> {
    if end - start <= threshold {
        return Ok(());
    }
    let venue = exness_instrument_venue_id(instrument);
    for slice in split_feed_loss_by_session(&venue, start, end, calendars, false) {
        if slice.kind == FeedEventKind::Closed || slice.end - slice.start <= threshold {
            continue;
        }
        store
            .record_tick_gap_event(
                instrument,
                slice.kind.as_str(),
                slice.start,
                slice.end,
                &format!("instrument silent while feed alive ({})", slice.reason),
                end,
            )
            .map_err(|e| e.to_string())?;
        count_feed_event(counters, slice.kind);
    }
    Ok(())
}

/// Records a reasoned `GAP` for every OPEN interval between the last verified persisted tick of
/// a prior run and this restart (`P0A-10-F2`, M5), whatever the market state at restart. A crash
/// can lose at most the unflushed buffer window (`<= flush_interval_ms`); that interval is
/// recorded explicitly instead of disappearing silently. Closed hours are never recorded as
/// `GAP`; hours without any calendar are recorded as `DEFERRED_NO_PROVIDER`. Returns the number
/// of `GAP` rows.
pub fn record_restart_gaps(
    store: &mut SqliteMarketStore,
    segments_dir: &Path,
    entries: &[WatchlistEntry],
    restart_utc: DateTime<Utc>,
    calendars: &[VenueCalendar],
    max_unflushed_ms: u64,
) -> Result<usize, String> {
    let mut counters = GapEventCounters::default();
    let recorded = store.load_tick_gap_events().map_err(|e| e.to_string())?;
    for entry in entries {
        let Some(last_ts_us) = store
            .latest_verified_tick_receive_ts_us(&entry.instrument, segments_dir)
            .map_err(|e| e.to_string())?
        else {
            continue;
        };
        let Some(last_tick) = DateTime::<Utc>::from_timestamp_micros(last_ts_us) else {
            continue;
        };
        // An earlier restart without a new tick already recorded the time up to its own start.
        let gap_start = recorded
            .iter()
            .filter(|e| e.instrument == entry.instrument)
            .filter_map(|e| aiges_domain::utc_from_text(&e.end_utc).ok())
            .filter(|end| *end <= restart_utc)
            .fold(last_tick, DateTime::max);
        if restart_utc <= gap_start {
            continue;
        }
        let venue = exness_instrument_venue_id(&entry.instrument);
        for slice in split_feed_loss_by_session(&venue, gap_start, restart_utc, calendars, false) {
            if slice.kind == FeedEventKind::Closed {
                continue;
            }
            let reason = format!(
                "recorder_restart_gap_since_last_persisted_tick ({}; unflushed buffer window <= {max_unflushed_ms} ms)",
                slice.reason
            );
            store
                .record_tick_gap_event(
                    &entry.instrument,
                    slice.kind.as_str(),
                    slice.start,
                    slice.end,
                    &reason,
                    restart_utc,
                )
                .map_err(|e| e.to_string())?;
            count_feed_event(&mut counters, slice.kind);
        }
    }
    Ok(counters.gap)
}

/// Converts one `getInstrumentCondition` payload into a versioned provider calendar plus any
/// provider-vs-config mismatch warnings (`K-25`, P0A-17 B6).
fn calendar_from_condition(
    entry: &WatchlistEntry,
    cond: &serde_json::Value,
    recorded_at: DateTime<Utc>,
    holiday_cfg: Option<&VenueHolidayConfig>,
) -> Result<(VenueCalendar, Vec<String>), String> {
    let sessions = cond
        .get("trade_sessions")
        .ok_or_else(|| "getInstrumentCondition has no trade_sessions".to_string())?;
    let overlay = holiday_overlay_for(&entry.instrument, entry.asset_class, holiday_cfg)?;
    parse_exness_trade_sessions_to_calendar_with_warnings(
        &entry.instrument,
        sessions,
        recorded_at,
        CALENDAR_PROJECTION_HORIZON_DAYS,
        overlay,
    )
}

fn note_calendar_error(errors: &mut Vec<(String, String)>, instrument: &str, error: String) {
    let item = (instrument.to_string(), error);
    if !errors.contains(&item) {
        errors.push(item);
    }
}

/// Reads the provider's price precision; a missing or impossible value is never defaulted.
fn point_digits_from_condition(cond: &serde_json::Value) -> Result<u8, String> {
    match cond.get("point_digits").and_then(|v| v.as_u64()) {
        Some(d @ 0..=10) => Ok(d as u8),
        _ => Err(format!(
            "invalid point_digits {} (expected 0..=10)",
            cond.get("point_digits").unwrap_or(&serde_json::Value::Null)
        )),
    }
}

/// Stop conditions of the recorder: Ctrl+C, `engine.stop`, or the run deadline.
struct StopSignal {
    flag: Arc<AtomicBool>,
    file: PathBuf,
    deadline: Instant,
}

impl StopSignal {
    fn requested(&self) -> bool {
        Instant::now() >= self.deadline || self.flag.load(Ordering::SeqCst) || self.file.exists()
    }

    /// Runs `fut` until it finishes (`Some`) or a stop is requested (`None`).
    async fn or<F: std::future::Future>(&self, fut: F) -> Option<F::Output> {
        let stopped = async {
            while !self.requested() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::select! {
            out = fut => Some(out),
            () = stopped => None,
        }
    }
}

struct FeedOutage {
    start: DateTime<Utc>,
    is_disconnect: bool,
    reason: String,
}

/// Tracks when the feed was last proven alive. An outage starts at that instant and ends at the
/// first tick afterwards (or when every subscribed market is closed again).
struct FeedMonitor {
    /// Last tick, or last moment every market was closed. Answered pings do not count: they
    /// prove the connection, not that the provider is still sending ticks.
    alive_at: DateTime<Utc>,
    connected_at: DateTime<Utc>,
    outage: Option<FeedOutage>,
    last_tick: BTreeMap<String, DateTime<Utc>>,
}

impl FeedMonitor {
    fn new(entries: &[WatchlistEntry], now: DateTime<Utc>) -> Self {
        Self {
            alive_at: now,
            connected_at: now,
            outage: None,
            last_tick: entries
                .iter()
                .map(|e| (e.instrument.clone(), now))
                .collect(),
        }
    }

    fn begin_outage(&mut self, is_disconnect: bool, reason: String) {
        if self.outage.is_none() {
            self.outage = Some(FeedOutage {
                start: self.alive_at,
                is_disconnect,
                reason,
            });
        }
    }

    fn mark_alive(&mut self, now: DateTime<Utc>) {
        self.alive_at = now;
    }

    fn silent_for(&self, now: DateTime<Utc>) -> chrono::Duration {
        now - self.alive_at.max(self.connected_at)
    }
}

/// Read-only Exness demo session: credentials from the OS store (ADR-035), fail-closed demo
/// guard, provider limits.
fn connect_exness_demo() -> Result<RecorderProvider, String> {
    connect_exness_demo_with(load_exness_demo_credentials, ExnessBlockingClient::new)
}

/// Injectable inner implementation of [`connect_exness_demo`] so tests can supply fake
/// credentials and a local HTTPS test client while exercising the exact production sequence:
/// access point -> demo account check -> limits (`P0A-19`, `AUD-P0-WORKER-30`).
pub fn connect_exness_demo_with<F, B>(
    load_creds: F,
    build_client: B,
) -> Result<RecorderProvider, String>
where
    F: Fn() -> Result<ExnessCredentials, String>,
    B: FnOnce(ExnessCredentials) -> Result<ExnessBlockingClient, ExnessClientError>,
{
    let creds = load_creds()?;
    let account_masked = creds.masked_account_id();
    let mut client = build_client(creds).map_err(|e| e.to_string())?;
    let access_point = client.discover_access_point().map_err(|e| e.to_string())?;
    client.verify_demo_account().map_err(|e| e.to_string())?;
    let limits_json = client.get_and_apply_limits().map_err(|e| e.to_string())?;
    Ok(RecorderProvider {
        access_point,
        ws_creds: load_creds()?,
        account_masked,
        ws_strike_threshold: extract_ws_strike_threshold(&limits_json),
        fetch_condition: Arc::new(move |sym| {
            client
                .get_instrument_condition(sym)
                .map_err(|e| e.to_string())
        }),
    })
}

pub fn run_price_recorder(params: RecorderRunParams) -> Result<RecorderRunSummary, String> {
    run_price_recorder_with(
        params,
        RecorderTiming::default(),
        &SystemClock,
        connect_exness_demo,
    )
}

/// [`run_price_recorder`] with injectable timing, clock, and provider session. The demo-account
/// guard lives in the production session factory; only tests pass another one.
pub fn run_price_recorder_with(
    params: RecorderRunParams,
    timing: RecorderTiming,
    clock: &dyn Clock,
    connect_provider: impl FnOnce() -> Result<RecorderProvider, String>,
) -> Result<RecorderRunSummary, String> {
    std::fs::create_dir_all(&params.data_dir)
        .map_err(|e| format!("failed to create data_dir: {e}"))?;
    let canon_data_dir = std::fs::canonicalize(&params.data_dir).map_err(|e| {
        format!(
            "failed to canonicalize data_dir '{}': {e}",
            params.data_dir.display()
        )
    })?;
    let raw_db_path = canon_data_dir.join(&params.db_file);
    let (canon_db_path, canon_db_dir) = canonicalize_db_path(&raw_db_path)?;
    let _locks = acquire_engine_locks(&canon_data_dir, &canon_db_dir)?;
    clear_stale_stop_file(&canon_data_dir)?;
    let ready_lock = ReadyLock::acquire(&canon_data_dir)?;
    let segments_dir = canon_data_dir.join("ticks");
    let mut store = SqliteMarketStore::open(&canon_db_path).map_err(|e| e.to_string())?;

    let holiday_cfg = load_optional_holiday_config(params.holidays_config.as_ref())?;

    // 1. Startup integrity scan for truncated/corrupt .atks segments (v1 and v2)
    let startup_scan = store
        .scan_and_verify_tick_segments_on_startup(&segments_dir)
        .map_err(|e| e.to_string())?;

    // 2. Load credentials from OS credential store (ADR-035) + fail-closed demo guard
    let RecorderProvider {
        access_point,
        ws_creds,
        account_masked,
        ws_strike_threshold,
        fetch_condition,
    } = connect_provider()?;

    // 3. Validate instrument conditions, persist provider trade_sessions calendars (0002),
    //    and register watchlist with capacity limits (F-34).
    let mut watchlist = WatchlistRegistry::new(
        params.config.max_active_instruments,
        params.config.max_discovery_instruments,
    );
    let mut rejected_instruments = Vec::new();
    let mut provider_calendars_persisted = 0usize;
    let mut provider_calendar_errors: Vec<(String, String)> = Vec::new();
    let mut calendar_warnings: Vec<String> = Vec::new();
    let now_utc = clock.now();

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
        let cond = fetch_condition(&sym)
            .map_err(|e| format!("getInstrumentCondition({sym}) failed: {e}"))?;
        let category = cond.get("category").and_then(|v| v.as_str());
        let asset_class = classify_instrument(&sym, category);
        let trade_mode = cond
            .get("trade_mode")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if asset_class == InstrumentAssetClass::CryptoCfd
            && (trade_mode.eq_ignore_ascii_case("trading_disabled") || trade_mode.is_empty())
        {
            return Err(format!(
                "BLOCKED: crypto CFD '{sym}' trade_mode is '{trade_mode}' (not active)"
            ));
        }

        let data_label = data_label_for_asset_class(asset_class);

        let registered = point_digits_from_condition(&cond).and_then(|digits| {
            watchlist
                .register(&sym, tier, asset_class, data_label, digits)
                .map_err(|e| e.to_string())
        });
        if let Err(reason) = registered {
            store
                .record_watchlist_rejection(&sym, tier.as_str(), &reason, now_utc)
                .map_err(|e| e.to_string())?;
            rejected_instruments.push((sym, tier.as_str().to_string(), reason));
            continue;
        }

        // Persist provider trade_sessions into versioned 0002 venue_calendars (F-34, K-25).
        if let Some(ts_val) = cond.get("trade_sessions") {
            let hol_overlay = holiday_overlay_for(&sym, asset_class, holiday_cfg.as_ref())?;
            match parse_exness_trade_sessions_to_calendar_with_warnings(
                &sym,
                ts_val,
                now_utc,
                CALENDAR_PROJECTION_HORIZON_DAYS,
                hol_overlay,
            ) {
                Ok((cal, warnings)) => {
                    for w in warnings {
                        push_calendar_warning(&mut calendar_warnings, w);
                    }
                    store
                        .persist_venue_calendar(&cal)
                        .map_err(|e| e.to_string())?;
                    provider_calendars_persisted += 1;
                }
                Err(e) => provider_calendar_errors.push((sym.clone(), e)),
            }
        } else {
            provider_calendar_errors.push((
                sym.clone(),
                "getInstrumentCondition has no trade_sessions".to_string(),
            ));
        }
    }

    let registered_entries = watchlist.entries().to_vec();
    if registered_entries.is_empty() {
        return Err("no valid instruments registered in Price Recorder watchlist".to_string());
    }

    if let Some(warning) =
        calendar_window_expiry_warning(&registered_entries, now_utc, holiday_cfg.as_ref())
    {
        push_calendar_warning(&mut calendar_warnings, warning);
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

    // The restart gap ends at `now_utc`. For these instruments the time until the feed is back is
    // lost data too, however long the start takes (P0A-19-A1).
    let mut resumed_instruments: BTreeSet<String> = BTreeSet::new();
    for entry in &registered_entries {
        if store
            .latest_verified_tick_receive_ts_us(&entry.instrument, &segments_dir)
            .map_err(|e| e.to_string())?
            .is_some()
        {
            resumed_instruments.insert(entry.instrument.clone());
        }
    }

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

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to build Tokio runtime: {e}"))?;

    let stop_file = canon_data_dir.join(STOP_FILE_NAME);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let ctrlc_flag = stop_flag.clone();

    let run_started_utc = clock.now();
    let started_utc = run_started_utc.to_rfc3339();
    let run_start = Instant::now();
    let stop = StopSignal {
        flag: stop_flag,
        file: stop_file.clone(),
        deadline: run_start + Duration::from_secs(params.duration_sec.max(5)),
    };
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
    let mut connect_failures_total = 0u32;
    let mut last_connect_error: Option<String> = None;
    let mut non_tick_messages_total = 0u64;
    let mut malformed_messages_total = 0u64;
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

    let loop_result = runtime.block_on(async {
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                ctrlc_flag.store(true, Ordering::SeqCst);
            }
        });

        let mut provider_strikes = 0u32;
        // Consecutive failed connects or short-lived connections; drives the backoff.
        let mut failures = 0u32;
        let feed_threshold = chrono::Duration::seconds(params.config.gap_threshold_seconds.max(1));
        // One limit for a single instrument and for the whole feed (see `silence_factor`).
        let silence_limit = feed_threshold * timing.silence_factor;
        let ping_after = feed_threshold.to_std().unwrap_or_default();
        let silent_reason = format!(
            "feed silent for more than {} s",
            silence_limit.num_seconds()
        );
        // Learned from the provider: without pongs, a dead connection only shows as silence.
        let mut peer_answers_pings = false;
        let mut feed = FeedMonitor::new(&registered_entries, now_utc);
        let mut next_feed_check = Instant::now();
        let mut refresh_pending: Vec<WatchlistEntry> = Vec::new();
        let mut refresh_not_before = Instant::now();
        let mut refresh_task: Option<tokio::task::JoinHandle<CalendarFetchResults>> = None;
        let flush_policy = FlushPolicy::from_config(&params.config);
        // Timestamp of the first tick in the current pending batch, per instrument.
        let mut batch_started_at: BTreeMap<String, Instant> = BTreeMap::new();

        // Ends the current outage (if any) at `$now` for every instrument.
        macro_rules! end_outage {
            ($now:expr) => {
                if let Some(outage) = feed.outage.take() {
                    handle_feed_disconnect(
                        &mut store,
                        &segments_dir,
                        &period_tag,
                        &registered_entries,
                        &mut pending_batches,
                        &mut frames_flushed_total,
                        &calendars,
                        &mut pre_signal_buf,
                        outage.start,
                        $now,
                        outage.is_disconnect,
                        &outage.reason,
                        &mut gap_counters,
                    )?;
                    for at in feed.last_tick.values_mut() {
                        *at = $now;
                    }
                }
            };
        }
        macro_rules! begin_outage {
            ($is_disconnect:expr, $reason:expr) => {
                if feed.outage.is_none() {
                    // Buffered ticks go to disk before anything else can fail (M4).
                    flush_all_instruments(
                        &mut store,
                        &segments_dir,
                        &period_tag,
                        &registered_entries,
                        &mut pending_batches,
                        &mut frames_flushed_total,
                    )?;
                    batch_started_at.clear();
                    for (inst, at) in &feed.last_tick {
                        record_instrument_silence(
                            &store,
                            inst,
                            *at,
                            feed.alive_at,
                            silence_limit,
                            &calendars,
                            &mut gap_counters,
                        )?;
                    }
                    feed.begin_outage($is_disconnect, $reason);
                }
            };
        }

        'outer: while !stop.requested() {
            if failures > 0 {
                let mut delay = timing.backoff(failures);
                if provider_strikes >= ws_strike_threshold {
                    provider_strikes = 0;
                    delay = delay.max(timing.strike_cooldown);
                }
                if stop.or(tokio::time::sleep(delay)).await.is_none() {
                    break;
                }
            }
            let attempt = tokio::time::timeout(
                timing.connect_timeout,
                connect_and_subscribe_ticks(&access_point, &ws_creds, &sub_instruments),
            );
            let conn_res = match stop.or(attempt).await {
                None => {
                    begin_outage!(true, "stopped while connecting".to_string());
                    break;
                }
                Some(Ok(res)) => res,
                Some(Err(_)) => Err(WsConnectError::Network(format!(
                    "WS connect timed out after {:?}",
                    timing.connect_timeout
                ))),
            };
            let mut stream = match conn_res {
                Ok((s, subproto)) => {
                    if negotiated_subprotocol.is_none() {
                        negotiated_subprotocol = subproto;
                    }
                    if disconnects_total > 0 {
                        reconnects_succeeded += 1;
                    }
                    s
                }
                Err(err) => {
                    // Network trouble never ends the recording. Only handshakes the provider
                    // rejected count as strikes, and those lead to a long pause, not an exit.
                    if matches!(err, WsConnectError::Rejected(_)) {
                        provider_strikes += 1;
                    }
                    failures = failures.saturating_add(1);
                    connect_failures_total = connect_failures_total.saturating_add(1);
                    eprintln!("recorder: connect attempt failed ({failures} in a row): {err}");
                    begin_outage!(true, "WS connect failed".to_string());
                    last_connect_error = Some(err.to_string());
                    continue;
                }
            };
            feed.connected_at = clock.now();
            let mut last_pass = feed.connected_at;
            // Without an outage this is the first connect of the run. An instrument that was never
            // recorded starts here; a resumed one keeps the start of the run (P0A-19-A1).
            if feed.outage.is_none() {
                for (inst, at) in &mut feed.last_tick {
                    if *at < feed.connected_at && !resumed_instruments.contains(inst) {
                        *at = feed.connected_at;
                    }
                }
            }
            let connected = Instant::now();
            let mut link_heard = connected;
            let mut ping_sent: Option<Instant> = None;
            let mut ping_now = true;

            loop {
                if stop.requested() {
                    let _ = tokio::time::timeout(Duration::from_secs(1), stream.close(None)).await;
                    break 'outer;
                }
                if connected.elapsed() >= timing.stable_after {
                    failures = 0;
                    provider_strikes = 0;
                }

                if simulated_done < params.simulate_disconnects
                    && Instant::now() >= next_sim_disconnect
                {
                    simulated_done += 1;
                    next_sim_disconnect = Instant::now() + sim_interval;
                    let _ = tokio::time::timeout(Duration::from_secs(1), stream.close(None)).await;
                    disconnects_total += 1;
                    begin_outage!(true, "simulated WS disconnect".to_string());
                    stop.or(tokio::time::sleep(Duration::from_secs(2))).await;
                    break;
                }

                let read_timeout = Duration::from_millis(500);
                let before_read = clock.now();
                let received = tokio::time::timeout(read_timeout, stream.next()).await;
                // Before the message counts as a sign of life: the machine may have slept.
                // Time spent actively awaiting `stream.next()` up to `read_timeout` is reading
                // the feed, not a stall.
                let pass = clock.now();
                let read_timeout_chrono =
                    chrono::Duration::from_std(read_timeout).unwrap_or_default();
                if before_read - last_pass > feed_threshold
                    || pass - last_pass > feed_threshold + read_timeout_chrono
                {
                    begin_outage!(true, "recorder was not reading the feed".to_string());
                }
                last_pass = pass;
                if matches!(&received, Ok(Some(Ok(m))) if !m.is_close()) {
                    link_heard = Instant::now();
                    ping_sent = None;
                }
                match received {
                    Ok(Some(Ok(Message::Pong(_)))) => peer_answers_pings = true,
                    Ok(Some(Ok(Message::Text(txt)))) => {
                        let received_at = clock.now();
                        let receive_ts_us = received_at.timestamp_micros();
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                            let outcome = parse_exness_ws_tick(&val, receive_ts_us, |s| {
                                digits_map.get(s).copied()
                            });
                            if outcome == WsTickParseOutcome::IgnoredNonTick {
                                non_tick_messages_total += 1;
                            } else {
                                if feed.silent_for(received_at) > silence_limit {
                                    // The silence ended before the periodic check below
                                    // could see it.
                                    begin_outage!(false, silent_reason.clone());
                                }
                                end_outage!(received_at);
                                feed.mark_alive(received_at);
                            }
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
                                if let Some(prev) = feed.last_tick.insert(inst.clone(), received_at)
                                {
                                    record_instrument_silence(
                                        &store,
                                        &inst,
                                        prev,
                                        received_at,
                                        silence_limit,
                                        &calendars,
                                        &mut gap_counters,
                                    )?;
                                }
                                let pending_len =
                                    pending_batches.get(&inst).map(Vec::len).unwrap_or(0);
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
                        } else {
                            malformed_messages_total += 1;
                        }
                    }
                    Ok(Some(Ok(Message::Ping(p)))) => {
                        let _ = tokio::time::timeout(
                            Duration::from_secs(1),
                            stream.send(Message::Pong(p)),
                        )
                        .await;
                    }
                    Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) => {
                        disconnects_total += 1;
                        failures = failures.saturating_add(1);
                        begin_outage!(true, "WS connection dropped".to_string());
                        break;
                    }
                    Ok(Some(Ok(Message::Binary(_)))) => malformed_messages_total += 1,
                    Err(_) | Ok(Some(Ok(_))) => {}
                }

                // Feed-level silence (AUD-P0-WORKER-01). A quiet market and a dead connection
                // look the same, so a ping decides: closing a healthy connection on a quiet
                // market would itself lose ticks.
                if ping_now || (ping_sent.is_none() && link_heard.elapsed() >= ping_after) {
                    ping_now = false;
                    ping_sent = Some(Instant::now());
                    let ping = stream.send(Message::Ping(Vec::new().into()));
                    let _ = tokio::time::timeout(Duration::from_secs(1), ping).await;
                }
                if peer_answers_pings
                    && ping_sent.is_some_and(|at| at.elapsed() >= timing.pong_timeout)
                {
                    disconnects_total += 1;
                    failures = failures.saturating_add(1);
                    begin_outage!(true, "WS connection dead: ping not answered".to_string());
                    break;
                }
                if Instant::now() >= next_feed_check {
                    next_feed_check = Instant::now() + Duration::from_millis(500);
                    let now = clock.now();
                    let kinds: Vec<FeedEventKind> = registered_entries
                        .iter()
                        .map(|e| {
                            let venue = exness_instrument_venue_id(&e.instrument);
                            classify_feed_interruption(&venue, now, &calendars, false).0
                        })
                        .collect();
                    if kinds.iter().all(|k| *k == FeedEventKind::Closed) {
                        // Connected and nothing is expected: silence is normal.
                        end_outage!(now);
                        if ping_sent.is_none() || !peer_answers_pings {
                            feed.mark_alive(now);
                        }
                    } else if feed.silent_for(now) > silence_limit {
                        begin_outage!(false, silent_reason.clone());
                        disconnects_total += 1;
                        failures = failures.saturating_add(1);
                        let _ =
                            tokio::time::timeout(Duration::from_secs(1), stream.close(None)).await;
                        break;
                    }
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
                // timer inside the active loop, independent of WS reconnects. The HTTP calls are
                // blocking, so they run on a blocking thread and never stall the WS reader.
                check_daily_calendar_refresh_tick(
                    &mut last_calendar_refresh_day,
                    clock.now(),
                    |refresh_at| {
                        refresh_pending = registered_entries.clone();
                        refresh_not_before = Instant::now();
                        if let Some(warning) = calendar_window_expiry_warning(
                            &registered_entries,
                            refresh_at,
                            holiday_cfg.as_ref(),
                        ) {
                            push_calendar_warning(&mut calendar_warnings, warning);
                        }
                    },
                );
                if refresh_task.is_none()
                    && !refresh_pending.is_empty()
                    && Instant::now() >= refresh_not_before
                {
                    let fetch = fetch_condition.clone();
                    let batch = refresh_pending.clone();
                    refresh_task = Some(tokio::task::spawn_blocking(move || {
                        batch
                            .into_iter()
                            .map(|e| {
                                let cond = fetch(&e.instrument);
                                (e, cond)
                            })
                            .collect()
                    }));
                }
                if refresh_task.as_ref().is_some_and(|t| t.is_finished()) {
                    if let Some(task) = refresh_task.take() {
                        let results = task.await.unwrap_or_else(|e| {
                            note_calendar_error(
                                &mut provider_calendar_errors,
                                "*",
                                format!("calendar refresh task failed: {e}"),
                            );
                            Vec::new()
                        });
                        for (entry, cond) in results {
                            let stored = cond
                                .and_then(|c| {
                                    calendar_from_condition(
                                        &entry,
                                        &c,
                                        clock.now(),
                                        holiday_cfg.as_ref(),
                                    )
                                })
                                .and_then(|(cal, warnings)| {
                                    for w in warnings {
                                        push_calendar_warning(&mut calendar_warnings, w);
                                    }
                                    store
                                        .persist_venue_calendar(&cal)
                                        .map_err(|e| e.to_string())
                                });
                            match stored {
                                Ok(()) => {
                                    provider_calendars_persisted += 1;
                                    refresh_pending.retain(|e| e.instrument != entry.instrument);
                                }
                                Err(e) => note_calendar_error(
                                    &mut provider_calendar_errors,
                                    &entry.instrument,
                                    e,
                                ),
                            }
                        }
                        // Whatever is still pending failed and is retried the same day.
                        refresh_not_before = Instant::now() + timing.calendar_retry;
                        match store.load_venue_calendars() {
                            Ok(reloaded) => calendars = reloaded,
                            Err(e) => note_calendar_error(
                                &mut provider_calendar_errors,
                                "*",
                                e.to_string(),
                            ),
                        }
                    }
                }
            }
        }

        // An outage still open at shutdown ends now; the next start covers the rest.
        if feed.outage.is_some() {
            end_outage!(clock.now());
        } else {
            let now = clock.now();
            for (inst, at) in &feed.last_tick {
                record_instrument_silence(
                    &store,
                    inst,
                    *at,
                    now,
                    silence_limit,
                    &calendars,
                    &mut gap_counters,
                )?;
            }
        }
        Ok::<(), String>(())
    });
    // A calendar refresh may still be waiting for HTTP; do not hold the shutdown for it.
    runtime.shutdown_background();
    drop(ready_lock);
    loop_result?;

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
        finished_utc: clock.now().to_rfc3339(),
        duration_seconds: (run_start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        account_id_masked: account_masked,
        negotiated_subprotocol,
        ws_strike_threshold,
        holiday_config_version: holiday_cfg.as_ref().map(|h| h.version.clone()),
        holiday_config_sha256: holiday_cfg.as_ref().map(|h| h.sha256.clone()),
        provider_calendars_persisted,
        provider_calendar_errors,
        calendar_warnings,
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
        connect_failures_total,
        last_connect_error,
        non_tick_messages_total,
        malformed_messages_total,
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
    use aiges_data::recorder::parse_exness_trade_sessions_to_calendar;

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
            "../../../config/venue_calendar.exness_v0_3.toml"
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
            .holiday_on(
                "EURUSD",
                chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
            )
            .is_some());
        // Unlisted non-crypto instrument is refused BLOCKED (K-25 / B1).
        let unlisted =
            holiday_overlay_for("EURGBP", InstrumentAssetClass::Other, Some(&cfg)).unwrap_err();
        assert!(
            unlisted.starts_with("BLOCKED:") && unlisted.contains("EURGBP"),
            "{unlisted}"
        );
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
            true,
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

        // Restart on Tuesday while CLOSED: the lost open hours of Monday are still a GAP that
        // ends at the session close (AUD-P0-WORKER-04). The old test expected no row here.
        let tuesday = aiges_domain::utc_from_text("2026-12-22T10:00:00Z").unwrap();
        let n_closed = record_restart_gaps(
            &mut store,
            &seg_dir,
            std::slice::from_ref(&entry),
            tuesday,
            std::slice::from_ref(&cal),
            5_000,
        )
        .unwrap();
        assert_eq!(n_closed, 1);
        let gaps = store.load_tick_gap_events().unwrap();
        assert_eq!(gaps.len(), 2);
        assert_eq!(
            aiges_domain::utc_from_text(&gaps[1].end_utc).unwrap(),
            aiges_domain::utc_from_text("2026-12-22T00:00:00Z").unwrap()
        );

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&fresh_dir);
    }

    /// Provider week as in the Exness payload: Sun 22:05 .. Fri 21:59:59.
    fn fx_week_calendar() -> VenueCalendar {
        parse_exness_trade_sessions_to_calendar(
            "EURUSD",
            &serde_json::json!([
                { "trade_mode": "enabled", "week_start_time": "Sun, 22:05:00", "week_end_time": "Sun, 23:59:59" },
                { "trade_mode": "enabled", "week_start_time": "Mon, 00:00:00", "week_end_time": "Fri, 21:59:59" }
            ]),
            aiges_domain::utc_from_text("2026-12-14T00:00:00Z").unwrap(),
            14,
            None,
        )
        .unwrap()
    }

    fn slices(from: &str, to: &str, calendars: &[VenueCalendar]) -> Vec<(String, String, String)> {
        split_feed_loss_by_session(
            &exness_instrument_venue_id("EURUSD"),
            aiges_domain::utc_from_text(from).unwrap(),
            aiges_domain::utc_from_text(to).unwrap(),
            calendars,
            false,
        )
        .into_iter()
        .map(|s| {
            (
                s.kind.as_str().to_string(),
                s.start.format("%dT%H:%M:%S").to_string(),
                s.end.format("%dT%H:%M:%S").to_string(),
            )
        })
        .collect()
    }

    /// AUD-P0-WORKER-04: only the open hours of a loss are a GAP, whatever the state at its ends.
    #[test]
    fn feed_loss_is_cut_at_session_boundaries() {
        let cal = [fx_week_calendar()];
        let row = |k: &str, a: &str, b: &str| (k.to_string(), a.to_string(), b.to_string());
        // Crash Monday, restart Saturday: one GAP without holes at UTC midnight.
        assert_eq!(
            slices("2026-12-14T10:00:00Z", "2026-12-19T10:00:00Z", &cal),
            vec![
                row("GAP", "14T10:00:00", "18T22:00:00"),
                row("CLOSED", "18T22:00:00", "19T10:00:00"),
            ]
        );
        // Crash Friday, restart Monday: the weekend is not part of any GAP.
        assert_eq!(
            slices("2026-12-18T20:00:00Z", "2026-12-21T08:00:00Z", &cal),
            vec![
                row("GAP", "18T20:00:00", "18T22:00:00"),
                row("CLOSED", "18T22:00:00", "20T22:05:00"),
                row("GAP", "20T22:05:00", "21T08:00:00"),
            ]
        );
        // Hours no calendar covers are neither open nor closed.
        assert_eq!(
            slices("2026-12-13T12:00:00Z", "2026-12-14T01:00:00Z", &cal),
            vec![
                row("DEFERRED_NO_PROVIDER", "13T12:00:00", "14T00:00:00"),
                row("GAP", "14T00:00:00", "14T01:00:00"),
            ]
        );
    }

    #[test]
    fn restart_over_a_weekend_and_without_calendar_is_recorded_per_open_interval() {
        let dir = temp_dir("restart-weekend");
        let seg_dir = dir.join("ticks");
        let mut store = SqliteMarketStore::open(&dir.join("aiges.sqlite")).unwrap();
        let entry = eurusd_entry();
        let last = aiges_domain::utc_from_text("2026-12-18T20:00:00Z").unwrap();
        store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-prev",
                "EURUSD",
                "active",
                "live_forex_major",
                5,
                &[stored_tick(last.timestamp_micros())],
            )
            .unwrap();
        let monday = aiges_domain::utc_from_text("2026-12-21T08:00:00Z").unwrap();
        let entries = std::slice::from_ref(&entry);
        let n = record_restart_gaps(
            &mut store,
            &seg_dir,
            entries,
            monday,
            &[fx_week_calendar()],
            5_000,
        )
        .unwrap();
        assert_eq!(n, 2);
        assert_eq!(store.load_tick_gap_events().unwrap().len(), 2);

        // Without a calendar the loss is still visible, but never claimed as OPEN. It starts
        // where the previous restart ended.
        let tuesday = monday + chrono::Duration::days(1);
        let n = record_restart_gaps(&mut store, &seg_dir, entries, tuesday, &[], 5_000).unwrap();
        assert_eq!(n, 0);
        let rows = store.load_tick_gap_events().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].event_kind, "DEFERRED_NO_PROVIDER");
        assert_eq!(rows[2].start_utc, aiges_domain::utc_to_text(&monday));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instrument_silence_counts_open_hours_only() {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        let mut counters = GapEventCounters::default();
        let limit = chrono::Duration::seconds(300);
        let mut record = |from: &str, to: &str| {
            record_instrument_silence(
                &store,
                "EURUSD",
                aiges_domain::utc_from_text(from).unwrap(),
                aiges_domain::utc_from_text(to).unwrap(),
                limit,
                &[fx_week_calendar()],
                &mut counters,
            )
            .unwrap();
            counters.gap
        };
        // Exactly the limit, and a weekend with 2 + 4 open minutes around it: no GAP.
        assert_eq!(record("2026-12-15T10:00:00Z", "2026-12-15T10:05:00Z"), 0);
        assert_eq!(record("2026-12-18T21:58:00Z", "2026-12-20T22:09:00Z"), 0);
        assert_eq!(record("2026-12-15T10:00:00Z", "2026-12-15T10:05:01Z"), 1);
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let t = RecorderTiming::default();
        let secs: Vec<u64> = [1, 2, 3, 6, 7, 40, u32::MAX]
            .iter()
            .map(|n| t.backoff(*n).as_secs())
            .collect();
        assert_eq!(secs, vec![1, 2, 4, 32, 60, 60, 60]);
    }

    #[test]
    fn point_digits_are_never_defaulted() {
        let digits = |v: serde_json::Value| point_digits_from_condition(&v).ok();
        assert_eq!(digits(serde_json::json!({ "point_digits": 0 })), Some(0));
        assert_eq!(digits(serde_json::json!({ "point_digits": 3 })), Some(3));
        assert_eq!(digits(serde_json::json!({ "point_digits": 11 })), None);
        assert_eq!(digits(serde_json::json!({ "point_digits": 300 })), None);
        assert_eq!(digits(serde_json::json!({})), None);
    }
}
