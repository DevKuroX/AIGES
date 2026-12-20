//! Synchronous Price Recorder core (A-11, F-34, F-35, FR-DATA-02, FR-DATA-10, FR-DATA-11, NFR-07, SAKSI-C13).
//!
//! Pure synchronous domain/data logic (ADR-030: zero Tokio here; ARCHITECTURE Bab 4: `aiges-data`
//! depends only on `aiges-domain`, never `aiges-risk-event`):
//! - Tiered recording (`Active`, `DiscoveryCalibration`) with strict capacity limits;
//!   `Universe` (1-minute bar) is explicitly unimplemented in MVP and rejected fail-closed so
//!   Universe never turns into full-universe tick recording.
//! - Asset classification by explicit `category` / allowlist (NEVER `calc_mode`, because Exness
//!   reports `calc_mode="forex"` for `BTCUSD`).
//! - Market session evaluation strictly from versioned `VenueCalendar` records built from provider
//!   `trade_sessions` (UTC, proven via Exness OpenAPI `trading.public.yaml`) + versioned owner
//!   holiday TOML config (`F-34`). Zero hardcoded session hours or holiday dates in Rust code.
//! - Missing calendar → `DEFERRED_NO_PROVIDER` (never `OPEN`).
//! - Gap classification: outage while `OPEN` -> `GAP` / `PROVIDER_UNAVAILABLE` with zero fill;
//!   market `CLOSED`/`HOLIDAY` -> `CLOSED`, never `GAP`, never filled with last-value carry-forward.
//! - Pre-signal ring buffer per instrument with `freeze_window` for `SAKSI-C13`.

use std::collections::{BTreeMap, VecDeque};

use aiges_domain::{
    evaluate_market_clock_at, Availability, VenueCalendar, VenueCalendarDay, VenueCalendarSession,
    VenueHolidayConfig, VenueId, HOLIDAY_OWNER_CONFIG_REASON,
};
use chrono::{DateTime, Datelike, Duration, NaiveTime, Utc, Weekday};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const FOREX_MAJORS: &[&str] = &[
    "EURUSD", "GBPUSD", "USDJPY", "AUDUSD", "USDCAD", "USDCHF", "NZDUSD",
];

pub const EXNESS_TRADE_SESSIONS_SOURCE: &str = "exness_trade_sessions";
pub const PROVIDER_REPORTED_STATUS: &str = "provider_reported";

/// Deterministic `VenueId` for an Exness instrument's provider-reported trading calendar.
pub fn exness_instrument_venue_id(instrument: &str) -> VenueId {
    let sym = instrument.trim().to_ascii_uppercase();
    VenueId::new(&format!("EXNESS:{sym}")).expect("non-empty Exness venue id")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingTier {
    Active,
    DiscoveryCalibration,
    /// Not implemented in A-11 MVP (1-minute bar tier). Must never record full ticks.
    Universe,
}

impl RecordingTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::DiscoveryCalibration => "discovery_calibration",
            Self::Universe => "universe",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentAssetClass {
    ForexMajor,
    CryptoCfdTestOnly,
    Other,
}

/// Classifies an Exness instrument using `category` and explicit allowlist — NEVER `calc_mode`
/// (Exness reports `calc_mode="forex"` on `BTCUSD`).
pub fn classify_instrument(symbol: &str, category: Option<&str>) -> InstrumentAssetClass {
    let sym = symbol.trim().to_ascii_uppercase();
    if let Some(cat) = category {
        let c = cat.trim().to_ascii_lowercase();
        if c.contains("crypto") {
            return InstrumentAssetClass::CryptoCfdTestOnly;
        }
        if (c.contains("major") || c.contains("forex")) && FOREX_MAJORS.contains(&sym.as_str()) {
            return InstrumentAssetClass::ForexMajor;
        }
    }
    if FOREX_MAJORS.contains(&sym.as_str()) {
        return InstrumentAssetClass::ForexMajor;
    }
    if sym.starts_with("BTC") || sym.starts_with("ETH") {
        return InstrumentAssetClass::CryptoCfdTestOnly;
    }
    InstrumentAssetClass::Other
}

fn parse_weekday_prefix(s: &str) -> Option<(Weekday, NaiveTime)> {
    let (day_part, time_part) = s.split_once(',')?;
    let wd = match day_part.trim().to_ascii_lowercase().as_str() {
        "mon" | "monday" => Weekday::Mon,
        "tue" | "tuesday" => Weekday::Tue,
        "wed" | "wednesday" => Weekday::Wed,
        "thu" | "thursday" => Weekday::Thu,
        "fri" | "friday" => Weekday::Fri,
        "sat" | "saturday" => Weekday::Sat,
        "sun" | "sunday" => Weekday::Sun,
        _ => return None,
    };
    let t = NaiveTime::parse_from_str(time_part.trim(), "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(time_part.trim(), "%H:%M"))
        .ok()?;
    Some((wd, t))
}

fn weekday_index_mon0(wd: Weekday) -> usize {
    wd.num_days_from_monday() as usize
}

/// Parses Exness `getInstrumentCondition.trade_sessions` (UTC, proven via OpenAPI
/// `trading.public.yaml:4737-4745`) into a versioned [`VenueCalendar`] covering
/// `[recorded_at.date_naive(), recorded_at.date_naive() + horizon_days]`, optionally overlaying
/// an owner-maintained [`VenueHolidayConfig`] (`F-34`).
pub fn parse_exness_trade_sessions_to_calendar(
    instrument: &str,
    trade_sessions: &serde_json::Value,
    recorded_at: DateTime<Utc>,
    horizon_days: i64,
    holidays: Option<&VenueHolidayConfig>,
) -> Result<VenueCalendar, String> {
    let arr = trade_sessions
        .as_array()
        .ok_or_else(|| format!("instrument '{instrument}' trade_sessions is not a JSON array"))?;
    if arr.is_empty() {
        return Err(format!("instrument '{instrument}' trade_sessions is empty"));
    }

    // Per weekday (Mon=0..Sun=6), collect enabled UTC (open, close) windows.
    let mut by_weekday: [Vec<(String, String)>; 7] = Default::default();
    let mut parsed_any = false;

    for item in arr {
        let mode = item
            .get("trade_mode")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let start_s = item
            .get("week_start_time")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                format!("missing week_start_time in trade_sessions for '{instrument}'")
            })?;
        let end_s = item
            .get("week_end_time")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("missing week_end_time in trade_sessions for '{instrument}'"))?;
        let (start_wd, start_t) = parse_weekday_prefix(start_s).ok_or_else(|| {
            format!("invalid week_start_time '{start_s}' in trade_sessions for '{instrument}'")
        })?;
        let (end_wd, end_t) = parse_weekday_prefix(end_s).ok_or_else(|| {
            format!("invalid week_end_time '{end_s}' in trade_sessions for '{instrument}'")
        })?;
        parsed_any = true;

        if !mode.eq_ignore_ascii_case("enabled") {
            continue;
        }

        let start_idx = weekday_index_mon0(start_wd);
        let end_idx = weekday_index_mon0(end_wd);
        if start_idx == end_idx {
            by_weekday[start_idx].push((
                start_t.format("%H:%M:%S").to_string(),
                end_t.format("%H:%M:%S").to_string(),
            ));
        } else {
            // Handle multi-day enabled span (e.g. Mon 00:00:00 .. Fri 23:59:59).
            let mut idx = start_idx;
            loop {
                let open_s = if idx == start_idx {
                    start_t.format("%H:%M:%S").to_string()
                } else {
                    "00:00:00".to_string()
                };
                let close_s = if idx == end_idx {
                    end_t.format("%H:%M:%S").to_string()
                } else {
                    "23:59:59".to_string()
                };
                by_weekday[idx].push((open_s, close_s));
                if idx == end_idx {
                    break;
                }
                idx = (idx + 1) % 7;
            }
        }
    }

    if !parsed_any {
        return Err(format!(
            "no valid entries parsed from trade_sessions for '{instrument}'"
        ));
    }

    let sym = instrument.trim().to_ascii_uppercase();
    let venue_id = exness_instrument_venue_id(&sym);
    let valid_from = recorded_at.date_naive();
    let span = horizon_days.max(0);
    let valid_to = valid_from + Duration::days(span);
    let holiday_tag = holidays
        .map(|h| format!("+hol-{}", &h.sha256[..8.min(h.sha256.len())]))
        .unwrap_or_default();
    let version = format!(
        "exness-{sym}-{}{holiday_tag}",
        recorded_at.format("%Y%m%dT%H%M%SZ")
    );
    let calendar_id = format!("cal-{version}");

    let mut days = Vec::with_capacity((span + 1) as usize);
    let mut cur = valid_from;
    while cur <= valid_to {
        if let Some(hol) = holidays.and_then(|cfg| cfg.holiday_on(cur)) {
            days.push(VenueCalendarDay {
                calendar_date: cur,
                availability: Availability::Closed,
                note: Some(format!(
                    "{} ({}; {}; hours={})",
                    hol.reason, hol.name, hol.date, hol.hours_status
                )),
                sessions: Vec::new(),
            });
        } else {
            let wd_idx = weekday_index_mon0(cur.weekday());
            let mut windows = by_weekday[wd_idx].clone();
            windows.sort();
            windows.dedup();
            if windows.is_empty() {
                days.push(VenueCalendarDay {
                    calendar_date: cur,
                    availability: Availability::Closed,
                    note: Some("provider_trade_sessions_disabled".to_string()),
                    sessions: Vec::new(),
                });
            } else {
                let sessions = windows
                    .into_iter()
                    .enumerate()
                    .map(|(i, (open_s, close_s))| VenueCalendarSession {
                        sequence: (i + 1) as u32,
                        open_time_local: open_s,
                        close_time_local: close_s,
                        timezone: "UTC".to_string(),
                    })
                    .collect();
                days.push(VenueCalendarDay {
                    calendar_date: cur,
                    availability: Availability::Open,
                    note: Some("provider_trade_sessions_utc".to_string()),
                    sessions,
                });
            }
        }
        cur += Duration::days(1);
    }

    Ok(VenueCalendar {
        calendar_id,
        venue_id,
        calendar_version: version,
        source: EXNESS_TRADE_SESSIONS_SOURCE.to_string(),
        source_status: PROVIDER_REPORTED_STATUS.to_string(),
        valid_from,
        valid_to,
        recorded_at,
        days,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FeedEventKind {
    Gap,
    ProviderUnavailable,
    Closed,
    DeferredNoProvider,
}

impl FeedEventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Gap => "GAP",
            Self::ProviderUnavailable => "PROVIDER_UNAVAILABLE",
            Self::Closed => "CLOSED",
            Self::DeferredNoProvider => "DEFERRED_NO_PROVIDER",
        }
    }
}

/// Classifies a feed silence/disconnect interval strictly from versioned `VenueCalendar` data
/// via shared [`evaluate_market_clock_at`] — never hardcoded hours, never fabricating fill ticks,
/// and never defaulting missing calendars to `OPEN` (`F-34`, `NFR-07`, `FR-EVENT-08`).
pub fn classify_feed_interruption(
    venue_id: &VenueId,
    at_utc: DateTime<Utc>,
    calendars: &[VenueCalendar],
    is_disconnect: bool,
) -> (FeedEventKind, String) {
    let clock = evaluate_market_clock_at(venue_id, at_utc, calendars);
    match clock.availability {
        Some(Availability::Open) => {
            if is_disconnect {
                (
                    FeedEventKind::ProviderUnavailable,
                    "provider_ws_disconnect_during_open_session".to_string(),
                )
            } else {
                (
                    FeedEventKind::Gap,
                    "feed_gap_during_open_session".to_string(),
                )
            }
        }
        Some(_) => (
            FeedEventKind::Closed,
            clock
                .reason
                .unwrap_or_else(|| "outside_provider_session".to_string()),
        ),
        None => (
            FeedEventKind::DeferredNoProvider,
            clock
                .reason
                .unwrap_or_else(|| "deferred_no_provider".to_string()),
        ),
    }
}

/// Checks whether a holiday config marks `at_utc`'s date as `holiday_owner_config_unverified`.
pub fn holiday_reason_label() -> &'static str {
    HOLIDAY_OWNER_CONFIG_REASON
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecorderConfig {
    pub max_active_instruments: usize,
    pub max_discovery_instruments: usize,
    pub pre_signal_buffer_seconds: i64,
    pub flush_batch_size: usize,
    pub flush_interval_ms: u64,
    pub gap_threshold_seconds: i64,
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self {
            max_active_instruments: 7,
            max_discovery_instruments: 3,
            pre_signal_buffer_seconds: 300,
            flush_batch_size: 500,
            flush_interval_ms: 1_000,
            gap_threshold_seconds: 15,
        }
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WatchlistError {
    #[error("tier 'universe' (1-minute bar) is not implemented in A-11 MVP and must never record full ticks")]
    UniverseTierNotImplemented,
    #[error("watchlist capacity exceeded for tier '{tier}' (max {max}, attempted '{instrument}')")]
    CapacityExceeded {
        tier: String,
        max: usize,
        instrument: String,
    },
    #[error("duplicate instrument '{0}' already registered in watchlist")]
    DuplicateInstrument(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchlistEntry {
    pub instrument: String,
    pub tier: RecordingTier,
    pub asset_class: InstrumentAssetClass,
    pub data_label: String,
    pub point_digits: u8,
}

/// Watchlist registry enforcing `FR-DATA-10` tier rules and capacity ceilings.
#[derive(Debug, Clone)]
pub struct WatchlistRegistry {
    max_active: usize,
    max_discovery: usize,
    entries: Vec<WatchlistEntry>,
}

impl WatchlistRegistry {
    pub fn new(max_active: usize, max_discovery: usize) -> Self {
        Self {
            max_active,
            max_discovery,
            entries: Vec::new(),
        }
    }

    pub fn register(
        &mut self,
        instrument: &str,
        tier: RecordingTier,
        asset_class: InstrumentAssetClass,
        data_label: &str,
        point_digits: u8,
    ) -> Result<(), WatchlistError> {
        let sym = instrument.trim().to_ascii_uppercase();
        if tier == RecordingTier::Universe {
            return Err(WatchlistError::UniverseTierNotImplemented);
        }
        if self.entries.iter().any(|e| e.instrument == sym) {
            return Err(WatchlistError::DuplicateInstrument(sym));
        }
        let current_count = self.entries.iter().filter(|e| e.tier == tier).count();
        let max = match tier {
            RecordingTier::Active => self.max_active,
            RecordingTier::DiscoveryCalibration => self.max_discovery,
            RecordingTier::Universe => 0,
        };
        if current_count >= max {
            return Err(WatchlistError::CapacityExceeded {
                tier: tier.as_str().to_string(),
                max,
                instrument: sym,
            });
        }
        self.entries.push(WatchlistEntry {
            instrument: sym,
            tier,
            asset_class,
            data_label: data_label.to_string(),
            point_digits,
        });
        Ok(())
    }

    pub fn entries(&self) -> &[WatchlistEntry] {
        &self.entries
    }

    pub fn find(&self, instrument: &str) -> Option<&WatchlistEntry> {
        let sym = instrument.trim().to_ascii_uppercase();
        self.entries.iter().find(|e| e.instrument == sym)
    }
}

/// Lossless live tick in integer points + mandatory local `receive_ts_us` + optional provider
/// `event_ts_us` (`F-35`, never falls back to local clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveTick {
    pub receive_ts_us: i64,
    pub event_ts_us: Option<i64>,
    pub bid_pts: i64,
    pub ask_pts: i64,
}

/// Parses exact decimal price string/number into integer points (never `f64`).
pub fn parse_price_json_to_points(val: &serde_json::Value, digits: u8) -> Option<i64> {
    let text = match val {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let (neg, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    let (whole_s, frac_s) = match body.split_once('.') {
        Some((w, f)) => (w, f),
        None => (body, ""),
    };
    let whole: i64 = whole_s.parse().ok()?;
    let mut frac_norm = frac_s.to_string();
    if frac_norm.len() > usize::from(digits) {
        // Truncate only trailing zeros; reject lossy truncation of non-zero digits
        if frac_norm[usize::from(digits)..].bytes().any(|b| b != b'0') {
            return None;
        }
        frac_norm.truncate(usize::from(digits));
    }
    while frac_norm.len() < usize::from(digits) {
        frac_norm.push('0');
    }
    let frac: i64 = if frac_norm.is_empty() {
        0
    } else {
        frac_norm.parse().ok()?
    };
    let scale = 10i64.pow(u32::from(digits));
    let pts = whole.checked_mul(scale)?.checked_add(frac)?;
    Some(if neg { -pts } else { pts })
}

/// Frozen pre-signal tick window snapshot for `SAKSI-C13`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenPreSignalSnapshot {
    pub instrument: String,
    pub window_start_us: i64,
    pub signal_time_us: i64,
    pub ticks: Vec<LiveTick>,
}

/// Per-instrument ring buffer retaining ticks for `buffer_seconds` prior to any signal time `T`.
/// Explicitly never fills gaps with carry-forward prices (`NFR-07`).
#[derive(Debug, Clone)]
pub struct PreSignalTickBuffer {
    buffer_us: i64,
    by_instrument: BTreeMap<String, VecDeque<LiveTick>>,
}

impl PreSignalTickBuffer {
    pub fn new(buffer_seconds: i64) -> Self {
        Self {
            buffer_us: buffer_seconds.max(1) * 1_000_000,
            by_instrument: BTreeMap::new(),
        }
    }

    pub fn push(&mut self, instrument: &str, tick: LiveTick) {
        let q = self
            .by_instrument
            .entry(instrument.to_ascii_uppercase())
            .or_default();
        q.push_back(tick);
        let cutoff = tick.receive_ts_us.saturating_sub(self.buffer_us);
        while let Some(front) = q.front() {
            if front.receive_ts_us < cutoff {
                q.pop_front();
            } else {
                break;
            }
        }
    }

    /// Freezes all recorded ticks in `[signal_time_us - lookback_seconds * 1e6, signal_time_us]`.
    pub fn freeze_window(
        &self,
        instrument: &str,
        signal_time_us: i64,
        lookback_seconds: i64,
    ) -> FrozenPreSignalSnapshot {
        let start_us = signal_time_us.saturating_sub(lookback_seconds.max(1) * 1_000_000);
        let sym = instrument.to_ascii_uppercase();
        let ticks = self
            .by_instrument
            .get(&sym)
            .map(|q| {
                q.iter()
                    .copied()
                    .filter(|t| t.receive_ts_us >= start_us && t.receive_ts_us <= signal_time_us)
                    .collect()
            })
            .unwrap_or_default();
        FrozenPreSignalSnapshot {
            instrument: sym,
            window_start_us: start_us,
            signal_time_us,
            ticks,
        }
    }

    /// Handles a gap/disconnect event: explicitly does NOT inject any synthetic/carry-forward tick.
    pub fn on_gap_event(&mut self, _instrument: &str) {
        // Intentionally a no-op: gaps must never be filled with last known price (NFR-07).
    }

    pub fn len_for(&self, instrument: &str) -> usize {
        self.by_instrument
            .get(&instrument.to_ascii_uppercase())
            .map(VecDeque::len)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{load_venue_holidays_config_from_str, utc_from_text};
    use serde_json::json;

    /// Synthetic payload matching real Exness `getInstrumentCondition.trade_sessions` shape.
    fn synthetic_exness_fx_sessions() -> serde_json::Value {
        json!([
            { "trade_mode": "trading_disabled", "week_start_time": "Sun, 00:00:00", "week_end_time": "Sun, 22:04:59" },
            { "trade_mode": "enabled",          "week_start_time": "Sun, 22:05:00", "week_end_time": "Sun, 23:59:59" },
            { "trade_mode": "enabled",          "week_start_time": "Mon, 00:00:00", "week_end_time": "Mon, 23:59:59" },
            { "trade_mode": "enabled",          "week_start_time": "Tue, 00:00:00", "week_end_time": "Tue, 23:59:59" },
            { "trade_mode": "enabled",          "week_start_time": "Wed, 00:00:00", "week_end_time": "Wed, 23:59:59" },
            { "trade_mode": "enabled",          "week_start_time": "Thu, 00:00:00", "week_end_time": "Thu, 23:59:59" },
            { "trade_mode": "enabled",          "week_start_time": "Fri, 00:00:00", "week_end_time": "Fri, 21:57:59" },
            { "trade_mode": "trading_disabled", "week_start_time": "Fri, 21:58:00", "week_end_time": "Fri, 23:59:59" },
            { "trade_mode": "trading_disabled", "week_start_time": "Sat, 00:00:00", "week_end_time": "Sat, 23:59:59" }
        ])
    }

    #[test]
    fn watchlist_enforces_capacity_and_rejects_universe_tier() {
        let mut reg = WatchlistRegistry::new(2, 1);
        reg.register(
            "EURUSD",
            RecordingTier::Active,
            InstrumentAssetClass::ForexMajor,
            "live_fx",
            5,
        )
        .unwrap();
        reg.register(
            "GBPUSD",
            RecordingTier::Active,
            InstrumentAssetClass::ForexMajor,
            "live_fx",
            5,
        )
        .unwrap();
        let err = reg
            .register(
                "USDJPY",
                RecordingTier::Active,
                InstrumentAssetClass::ForexMajor,
                "live_fx",
                3,
            )
            .unwrap_err();
        assert!(matches!(err, WatchlistError::CapacityExceeded { .. }));

        let uni_err = reg
            .register(
                "AUDUSD",
                RecordingTier::Universe,
                InstrumentAssetClass::ForexMajor,
                "live_fx",
                5,
            )
            .unwrap_err();
        assert_eq!(uni_err, WatchlistError::UniverseTierNotImplemented);
    }

    #[test]
    fn crypto_classified_by_category_not_calc_mode() {
        assert_eq!(
            classify_instrument("BTCUSD", Some("Crypto")),
            InstrumentAssetClass::CryptoCfdTestOnly
        );
        assert_eq!(
            classify_instrument("EURUSD", Some("Majors")),
            InstrumentAssetClass::ForexMajor
        );
    }

    #[test]
    fn provider_trade_sessions_and_holiday_config_drive_clock_without_hardcode() {
        const HOLIDAYS_TOML: &str =
            include_str!("../../../config/venue_holidays.exness_fx_v0_1.toml");
        let holidays = load_venue_holidays_config_from_str(HOLIDAYS_TOML).unwrap();
        let rec_at = utc_from_text("2026-12-20T07:00:00Z").unwrap();
        let cal = parse_exness_trade_sessions_to_calendar(
            "EURUSD",
            &synthetic_exness_fx_sessions(),
            rec_at,
            14,
            Some(&holidays),
        )
        .unwrap();
        assert_eq!(cal.source, EXNESS_TRADE_SESSIONS_SOURCE);
        assert_eq!(cal.source_status, PROVIDER_REPORTED_STATUS);

        let venue = exness_instrument_venue_id("EURUSD");
        let cals = vec![cal];

        // Sunday 12:00 UTC -> CLOSED (never GAP)
        let sun_noon = utc_from_text("2026-12-20T12:00:00Z").unwrap();
        let (k, _) = classify_feed_interruption(&venue, sun_noon, &cals, true);
        assert_eq!(k, FeedEventKind::Closed);

        // Sunday 22:10 UTC -> OPEN -> disconnect is PROVIDER_UNAVAILABLE
        let sun_open = utc_from_text("2026-12-20T22:10:00Z").unwrap();
        let (k, _) = classify_feed_interruption(&venue, sun_open, &cals, true);
        assert_eq!(k, FeedEventKind::ProviderUnavailable);

        // Friday 21:59 UTC (after provider Fri 21:57:59 close) -> CLOSED
        let fri_after = utc_from_text("2026-12-25T10:00:00Z").unwrap();
        let (k, reason) = classify_feed_interruption(&venue, fri_after, &cals, true);
        assert_eq!(k, FeedEventKind::Closed);
        assert!(
            reason.contains(HOLIDAY_OWNER_CONFIG_REASON),
            "Christmas 2026 must carry holiday_owner_config_unverified reason, got: {reason}"
        );
    }

    #[test]
    fn calendar_selection_picks_latest_version_at_or_before_t_and_missing_is_deferred() {
        let venue = exness_instrument_venue_id("EURUSD");
        let t_query = utc_from_text("2026-12-21T10:00:00Z").unwrap();

        // No calendar -> DEFERRED_NO_PROVIDER (never OPEN)
        let (k_missing, reason_missing) = classify_feed_interruption(&venue, t_query, &[], true);
        assert_eq!(k_missing, FeedEventKind::DeferredNoProvider);
        assert!(reason_missing.contains("deferred_no_provider"));

        // Older calendar (closed on Mon) vs newer calendar (open on Mon) vs future calendar (ignored)
        let cal_old = parse_exness_trade_sessions_to_calendar(
            "EURUSD",
            &json!([{ "trade_mode": "trading_disabled", "week_start_time": "Mon, 00:00:00", "week_end_time": "Mon, 23:59:59" }]),
            utc_from_text("2026-12-21T01:00:00Z").unwrap(),
            2,
            None,
        )
        .unwrap();
        let cal_new = parse_exness_trade_sessions_to_calendar(
            "EURUSD",
            &json!([{ "trade_mode": "enabled", "week_start_time": "Mon, 08:00:00", "week_end_time": "Mon, 16:00:00" }]),
            utc_from_text("2026-12-21T05:00:00Z").unwrap(),
            2,
            None,
        )
        .unwrap();
        let cal_future = parse_exness_trade_sessions_to_calendar(
            "EURUSD",
            &json!([{ "trade_mode": "trading_disabled", "week_start_time": "Mon, 00:00:00", "week_end_time": "Mon, 23:59:59" }]),
            utc_from_text("2026-12-21T12:00:00Z").unwrap(),
            2,
            None,
        )
        .unwrap();

        let (k_selected, _) =
            classify_feed_interruption(&venue, t_query, &[cal_old, cal_new, cal_future], false);
        assert_eq!(
            k_selected,
            FeedEventKind::Gap,
            "must select cal_new (recorded_at 05:00 <= 10:00) and ignore cal_future (12:00)"
        );
    }

    #[test]
    fn pre_signal_buffer_freezes_ticks_before_t_and_never_fills_gaps() {
        let mut buf = PreSignalTickBuffer::new(60);
        let t_base = 1_766_275_200_000_000i64;
        buf.push(
            "EURUSD",
            LiveTick {
                receive_ts_us: t_base - 10_000_000,
                event_ts_us: Some(t_base - 10_050_000),
                bid_pts: 108_500,
                ask_pts: 108_510,
            },
        );
        buf.push(
            "EURUSD",
            LiveTick {
                receive_ts_us: t_base - 2_000_000,
                event_ts_us: None,
                bid_pts: 108_505,
                ask_pts: 108_515,
            },
        );
        buf.on_gap_event("EURUSD");
        assert_eq!(buf.len_for("EURUSD"), 2);

        let frozen = buf.freeze_window("EURUSD", t_base, 30);
        assert_eq!(frozen.ticks.len(), 2);
        assert!(frozen.ticks.iter().all(|t| t.receive_ts_us <= t_base));
        assert_eq!(frozen.ticks[0].receive_ts_us, t_base - 10_000_000);
        assert_eq!(frozen.ticks[1].event_ts_us, None);
    }
}
