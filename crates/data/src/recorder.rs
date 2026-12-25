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

use aiges_domain::calendar::VenueClosureKind;
use aiges_domain::{
    evaluate_market_clock_at, Availability, VenueCalendar, VenueCalendarDay, VenueCalendarSession,
    VenueHolidayConfig, VenueId, HOLIDAY_OWNER_CONFIG_REASON,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Utc, Weekday};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::providers::exness::EXNESS_VENUE_ID;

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

/// Returns the `VenueId` of the venue calendar that belongs to an Exness listing.
///
/// Accepts ONLY a complete 4-part Exness listing ID:
/// `exness:EXNESS_OTC:<SYMBOL>:<contract_type>`.
///
/// - The provider segment must be `exness` (case-insensitive).
/// - The venue segment must be `EXNESS_OTC` (case-insensitive).
/// - The symbol must be non-empty, at most 64 chars, and ASCII alphanumeric only.
/// - The contract-type segment must be non-empty.
///
/// Bare symbols (e.g. `"EURUSD"`), listing IDs of other providers or venues, and
/// malformed symbols return `Err` (never panic). The returned venue ID is
/// `EXNESS:<SYMBOL>` (uppercased) — the venue ID under which the instrument's
/// provider-reported trading calendar is stored. `listing_id` and `EXNESS_VENUE_ID`
/// ("EXNESS_OTC") are **not** changed; only the calendar lookup key differs, so data
/// identity and digests stay stable.
pub fn exness_venue_calendar_id_for_listing(listing_id: &str) -> Result<VenueId, String> {
    let raw = listing_id.trim();
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.len() != 4 {
        return Err(format!(
            "listing ID '{raw}' must have exactly 4 ':'-separated parts (exness:EXNESS_OTC:<symbol>:<contract_type>)"
        ));
    }
    if !parts[0].eq_ignore_ascii_case("exness") {
        return Err(format!(
            "listing ID '{raw}' does not belong to the Exness provider"
        ));
    }
    if !parts[1].eq_ignore_ascii_case(EXNESS_VENUE_ID) {
        return Err(format!(
            "listing ID '{raw}' does not use venue {EXNESS_VENUE_ID}"
        ));
    }
    let symbol = parts[2];
    if symbol.is_empty() || symbol.len() > 64 || !symbol.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err(format!(
            "listing ID '{raw}' has an invalid symbol '{symbol}' (must be 1..=64 ASCII alphanumeric chars)"
        ));
    }
    if parts[3].trim().is_empty() {
        return Err(format!("listing ID '{raw}' has an empty contract type"));
    }
    Ok(exness_instrument_venue_id(symbol))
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
    CryptoCfd,
    Other,
}

/// Classifies an Exness instrument using `category` and explicit allowlist — NEVER `calc_mode`
/// (Exness reports `calc_mode="forex"` on `BTCUSD`).
pub fn classify_instrument(symbol: &str, category: Option<&str>) -> InstrumentAssetClass {
    let sym = symbol.trim().to_ascii_uppercase();
    if let Some(cat) = category {
        let c = cat.trim().to_ascii_lowercase();
        if c.contains("crypto") {
            return InstrumentAssetClass::CryptoCfd;
        }
        if (c.contains("major") || c.contains("forex")) && FOREX_MAJORS.contains(&sym.as_str()) {
            return InstrumentAssetClass::ForexMajor;
        }
    }
    if FOREX_MAJORS.contains(&sym.as_str()) {
        return InstrumentAssetClass::ForexMajor;
    }
    if sym.starts_with("BTC") || sym.starts_with("ETH") {
        return InstrumentAssetClass::CryptoCfd;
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

fn sunday_week_start(date: NaiveDate) -> NaiveDate {
    let offset = i64::from(date.weekday().num_days_from_sunday());
    date - Duration::days(offset)
}

fn same_utc_sunday_week(a: NaiveDate, b: NaiveDate) -> bool {
    sunday_week_start(a) == sunday_week_start(b)
}

fn weekday_from_label(label: &str) -> Option<Weekday> {
    match label.trim() {
        "Mon" => Some(Weekday::Mon),
        "Tue" => Some(Weekday::Tue),
        "Wed" => Some(Weekday::Wed),
        "Thu" => Some(Weekday::Thu),
        "Fri" => Some(Weekday::Fri),
        "Sat" => Some(Weekday::Sat),
        "Sun" => Some(Weekday::Sun),
        _ => None,
    }
}

/// Parses Exness `getInstrumentCondition.trade_sessions` (UTC, proven via OpenAPI
/// `trading.public.yaml:4737-4745`) into a versioned [`VenueCalendar`] covering
/// `[recorded_at.date_naive(), recorded_at.date_naive() + horizon_days]`, optionally overlaying
/// a per-instrument [`VenueHolidayConfig`] (`K-25`, `F-34`, P0A-17).
pub fn parse_exness_trade_sessions_to_calendar(
    instrument: &str,
    trade_sessions: &serde_json::Value,
    recorded_at: DateTime<Utc>,
    horizon_days: i64,
    holidays: Option<&VenueHolidayConfig>,
) -> Result<VenueCalendar, String> {
    let (cal, _warnings) = parse_exness_trade_sessions_to_calendar_with_warnings(
        instrument,
        trade_sessions,
        recorded_at,
        horizon_days,
        holidays,
    )?;
    Ok(cal)
}

/// Same as [`parse_exness_trade_sessions_to_calendar`], also returning any provider-vs-config
/// mismatch warnings (`K-25`, P0A-17 B6). When provider `trade_sessions` and the venue calendar
/// config disagree on a day, the earliest close wins and a warning naming both sources is emitted.
pub fn parse_exness_trade_sessions_to_calendar_with_warnings(
    instrument: &str,
    trade_sessions: &serde_json::Value,
    recorded_at: DateTime<Utc>,
    horizon_days: i64,
    holidays: Option<&VenueHolidayConfig>,
) -> Result<(VenueCalendar, Vec<String>), String> {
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
    let mut warnings = Vec::new();
    let mut cur = valid_from;
    while cur <= valid_to {
        let wd_idx = weekday_index_mon0(cur.weekday());
        let mut windows = by_weekday[wd_idx].clone();
        windows.sort();
        windows.dedup();
        let in_current_week = same_utc_sunday_week(cur, valid_from);

        if let Some(cfg) = holidays {
            if let Some(closure) = cfg.holiday_on(&sym, cur) {
                match closure.kind {
                    VenueClosureKind::FullDay => {
                        if in_current_week && !windows.is_empty() {
                            warnings.push(format!(
                                "WARNING: calendar mismatch for {sym} on {cur}: provider ({EXNESS_TRADE_SESSIONS_SOURCE}) reports open sessions while config '{}' ({}) declares full_day closure; applying earliest close (CLOSED)",
                                cfg.version, closure.source
                            ));
                        }
                        days.push(VenueCalendarDay {
                            calendar_date: cur,
                            availability: Availability::Closed,
                            note: Some(format!(
                                "{} ({}; {}; status={}; source={})",
                                closure.reason,
                                closure.name,
                                closure.date,
                                closure.status,
                                closure.source
                            )),
                            sessions: Vec::new(),
                        });
                    }
                    VenueClosureKind::EarlyClose => {
                        let cfg_close_str = closure.close_utc.as_deref().ok_or_else(|| {
                            format!(
                                "early_close closure for '{sym}' on {cur} missing close_utc"
                            )
                        })?;
                        let cfg_close =
                            NaiveTime::parse_from_str(cfg_close_str, "%H:%M:%S").map_err(|e| {
                                format!(
                                    "invalid close_utc '{cfg_close_str}' for '{sym}' on {cur}: {e}"
                                )
                            })?;
                        if windows.is_empty() {
                            if in_current_week {
                                warnings.push(format!(
                                    "WARNING: calendar mismatch for {sym} on {cur}: provider ({EXNESS_TRADE_SESSIONS_SOURCE}) reports full-day closed while config '{}' ({}) declares early_close at {cfg_close_str}; applying earliest close (CLOSED)",
                                    cfg.version, closure.source
                                ));
                            }
                            days.push(VenueCalendarDay {
                                calendar_date: cur,
                                availability: Availability::Closed,
                                note: Some(format!(
                                    "provider_trade_sessions_disabled (earlier than config early_close {cfg_close_str}; source={})",
                                    closure.source
                                )),
                                sessions: Vec::new(),
                            });
                        } else {
                            let provider_max_close = windows
                                .iter()
                                .filter_map(|(_, c)| NaiveTime::parse_from_str(c, "%H:%M:%S").ok())
                                .max();
                            if in_current_week
                                && provider_max_close.is_some_and(|pc| pc != cfg_close)
                            {
                                let pc_str = provider_max_close
                                    .map(|t| t.format("%H:%M:%S").to_string())
                                    .unwrap_or_default();
                                let effective = provider_max_close
                                    .map(|pc| pc.min(cfg_close))
                                    .unwrap_or(cfg_close)
                                    .format("%H:%M:%S")
                                    .to_string();
                                warnings.push(format!(
                                    "WARNING: calendar mismatch for {sym} on {cur}: provider ({EXNESS_TRADE_SESSIONS_SOURCE}) closes at {pc_str} while config '{}' ({}) declares early_close at {cfg_close_str}; applying earliest close ({effective})",
                                    cfg.version, closure.source
                                ));
                            }
                            let mut clamped = Vec::new();
                            for (open_s, close_s) in &windows {
                                let open_t = NaiveTime::parse_from_str(open_s, "%H:%M:%S")
                                    .map_err(|e| format!("invalid open time '{open_s}': {e}"))?;
                                let close_t = NaiveTime::parse_from_str(close_s, "%H:%M:%S")
                                    .map_err(|e| format!("invalid close time '{close_s}': {e}"))?;
                                if open_t > cfg_close {
                                    continue;
                                }
                                let eff_close = close_t.min(cfg_close);
                                clamped.push((
                                    open_t.format("%H:%M:%S").to_string(),
                                    eff_close.format("%H:%M:%S").to_string(),
                                ));
                            }
                            if clamped.is_empty() {
                                days.push(VenueCalendarDay {
                                    calendar_date: cur,
                                    availability: Availability::Closed,
                                    note: Some(format!(
                                        "{} ({}; close_utc={cfg_close_str})",
                                        closure.reason, closure.name
                                    )),
                                    sessions: Vec::new(),
                                });
                            } else {
                                let sessions = clamped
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
                                    note: Some(format!(
                                        "{} ({}; close_utc={cfg_close_str}; source={})",
                                        closure.reason, closure.name, closure.source
                                    )),
                                    sessions,
                                });
                            }
                        }
                    }
                }
                cur += Duration::days(1);
                continue;
            }
        }

        // No closure entry for (sym, cur) in config.
        if in_current_week {
            if let Some(cfg) = holidays {
                if let Some(rw) = cfg.regular_week_on(&sym, cur) {
                    let cfg_max_close = rw
                        .sessions
                        .iter()
                        .filter(|s| weekday_from_label(&s.weekday) == Some(cur.weekday()))
                        .filter_map(|s| NaiveTime::parse_from_str(&s.close_utc, "%H:%M:%S").ok())
                        .max();
                    let prov_max_close = windows
                        .iter()
                        .filter_map(|(_, c)| NaiveTime::parse_from_str(c, "%H:%M:%S").ok())
                        .max();
                    if cfg_max_close != prov_max_close {
                        let prov_desc = prov_max_close
                            .map(|t| t.format("%H:%M:%S").to_string())
                            .unwrap_or_else(|| "CLOSED".to_string());
                        let cfg_desc = cfg_max_close
                            .map(|t| t.format("%H:%M:%S").to_string())
                            .unwrap_or_else(|| "CLOSED".to_string());
                        warnings.push(format!(
                            "WARNING: calendar mismatch for {sym} on {cur}: provider ({EXNESS_TRADE_SESSIONS_SOURCE}) close={prov_desc} differs from config '{}' regular_week ({}) close={cfg_desc}; applying earliest close",
                            cfg.version, rw.source
                        ));
                    }
                }
            }
        }

        if windows.is_empty() {
            days.push(VenueCalendarDay {
                calendar_date: cur,
                availability: Availability::Closed,
                note: Some("provider_trade_sessions_disabled".to_string()),
                sessions: Vec::new(),
            });
        } else if holidays.is_none_or(|cfg| cfg.covers_date(cur)) {
            // Apply earliest close if config regular_week in current week closes earlier.
            let cfg_close_limit = if in_current_week {
                holidays
                    .and_then(|cfg| cfg.regular_week_on(&sym, cur))
                    .map(|rw| {
                        rw.sessions
                            .iter()
                            .filter(|s| weekday_from_label(&s.weekday) == Some(cur.weekday()))
                            .filter_map(|s| {
                                NaiveTime::parse_from_str(&s.close_utc, "%H:%M:%S").ok()
                            })
                            .max()
                    })
            } else {
                None
            };
            let effective_windows: Vec<(String, String)> = match cfg_close_limit {
                Some(None) => Vec::new(),
                Some(Some(limit)) => windows
                    .into_iter()
                    .filter_map(|(open_s, close_s)| {
                        let open_t = NaiveTime::parse_from_str(&open_s, "%H:%M:%S").ok()?;
                        let close_t = NaiveTime::parse_from_str(&close_s, "%H:%M:%S").ok()?;
                        if open_t > limit {
                            return None;
                        }
                        Some((
                            open_t.format("%H:%M:%S").to_string(),
                            close_t.min(limit).format("%H:%M:%S").to_string(),
                        ))
                    })
                    .collect(),
                None => windows,
            };
            if effective_windows.is_empty() {
                days.push(VenueCalendarDay {
                    calendar_date: cur,
                    availability: Availability::Closed,
                    note: Some("config_regular_week_closed".to_string()),
                    sessions: Vec::new(),
                });
            } else {
                let sessions = effective_windows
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
        // Otherwise the holiday config says nothing about this date: leave the day out, so
        // the Market Clock reports `deferred_no_provider` instead of OPEN (AUD-P0-RESEARCH-02).
        cur += Duration::days(1);
    }

    Ok((
        VenueCalendar {
            calendar_id,
            venue_id,
            calendar_version: version,
            source: EXNESS_TRADE_SESSIONS_SOURCE.to_string(),
            source_status: PROVIDER_REPORTED_STATUS.to_string(),
            valid_from,
            valid_to,
            recorded_at,
            days,
        },
        warnings,
    ))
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

/// Default tick-batching thresholds (owner decision P0A-10 Bab 3.3): an instrument's pending
/// buffer is flushed when it reaches [`DEFAULT_FLUSH_BATCH_SIZE`] ticks OR
/// [`DEFAULT_FLUSH_INTERVAL_MS`] milliseconds after its first buffered tick, whichever comes
/// first (plus disconnect, shutdown, and segment change). Owner-editable constants.
pub const DEFAULT_FLUSH_BATCH_SIZE: usize = 256;
pub const DEFAULT_FLUSH_INTERVAL_MS: u64 = 5_000;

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
            flush_batch_size: DEFAULT_FLUSH_BATCH_SIZE,
            flush_interval_ms: DEFAULT_FLUSH_INTERVAL_MS,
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

/// Maximum distance from a `digits`-decimal tick, expressed as `1 / N` tick, that is treated
/// as IEEE-754 double serialization noise from the provider. Live P0A-01 data (`P0A-01-F1`):
/// prices arrive as JSON numbers printed with ~17 significant digits from `points × 10^-digits`
/// (e.g. a 5-decimal price rendered with 16 fractional digits ending in `...0002`), max observed
/// deviation `5e-11` tick. Anything farther from a tick boundary than `1e-9` tick is real extra
/// precision and is REJECTED — never rounded silently (owner decision P0A-10 Bab 3.2).
pub const PRICE_FLOAT_NOISE_MAX_TICKS_DENOM: u128 = 1_000_000_000;

/// Parses exact decimal price string/number into integer points (never `f64`).
/// JSON numbers keep their exact wire text via serde_json `arbitrary_precision`.
pub fn parse_price_json_to_points(val: &serde_json::Value, digits: u8) -> Option<i64> {
    let text: String = match val {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return None,
    };
    parse_price_text_to_points(&text, digits)
}

/// Lossless decimal text -> integer points. Digits beyond `digits` are:
/// - trailing zeros -> truncated (no information);
/// - binary-float serialization noise within `1 / PRICE_FLOAT_NOISE_MAX_TICKS_DENOM` tick of a
///   `digits`-decimal value -> recovered to the nearest tick (exact decimal arithmetic);
/// - anything else (real extra precision) -> `None` (rejected, never rounded silently).
pub fn parse_price_text_to_points(text: &str, digits: u8) -> Option<i64> {
    let text = text.trim();
    let (neg, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole_s, frac_s) = match body.split_once('.') {
        Some((w, f)) => (w, f),
        None => (body, ""),
    };
    if whole_s.is_empty() || !whole_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = whole_s.parse().ok()?;
    let d = usize::from(digits);
    let mut frac_norm = frac_s.to_string();
    let mut round_up = false;
    if frac_norm.len() > d {
        let excess = &frac_norm[d..];
        if excess.bytes().any(|b| b != b'0') {
            let r: u128 = excess.parse().ok()?;
            let pow: u128 = 10u128.checked_pow(u32::try_from(excess.len()).ok()?)?;
            let dist = r.min(pow - r);
            if dist.checked_mul(PRICE_FLOAT_NOISE_MAX_TICKS_DENOM)? > pow {
                return None;
            }
            round_up = r > pow - r;
        }
        frac_norm.truncate(d);
    }
    while frac_norm.len() < d {
        frac_norm.push('0');
    }
    let frac: i64 = if frac_norm.is_empty() {
        0
    } else {
        frac_norm.parse().ok()?
    };
    let scale = 10i64.checked_pow(u32::from(digits))?;
    let mut pts = whole.checked_mul(scale)?.checked_add(frac)?;
    if round_up {
        pts = pts.checked_add(1)?;
    }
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
            InstrumentAssetClass::CryptoCfd
        );
        assert_eq!(
            classify_instrument("EURUSD", Some("Majors")),
            InstrumentAssetClass::ForexMajor
        );
    }

    #[test]
    fn provider_trade_sessions_and_holiday_config_drive_clock_without_hardcode() {
        const CALENDAR_TOML: &str =
            include_str!("../../../config/venue_calendar.exness_v0_3.toml");
        let holidays = load_venue_holidays_config_from_str(CALENDAR_TOML).unwrap();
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

        // Dec 25 2026 (Christmas) -> CLOSED with provider-verified holiday reason (K-25)
        let fri_after = utc_from_text("2026-12-25T10:00:00Z").unwrap();
        let (k, reason) = classify_feed_interruption(&venue, fri_after, &cals, true);
        assert_eq!(k, FeedEventKind::Closed);
        assert!(
            reason.contains("holiday_provider_trade_sessions"),
            "Christmas 2026 must carry provider-verified holiday reason, got: {reason}"
        );

        // Jan 1 2027 (New Year) -> CLOSED with unverified owner config reason (K-25)
        let new_year = utc_from_text("2027-01-01T10:00:00Z").unwrap();
        let (k_ny, reason_ny) = classify_feed_interruption(&venue, new_year, &cals, true);
        assert_eq!(k_ny, FeedEventKind::Closed);
        assert!(
            reason_ny.contains(HOLIDAY_OWNER_CONFIG_REASON),
            "New Year 2027 must carry holiday_owner_config_unverified reason, got: {reason_ny}"
        );
    }

    /// AUD-P0-RESEARCH-02: a trading weekday the holiday config does not cover is deferred,
    /// never OPEN; provider-closed days stay CLOSED.
    #[test]
    fn dates_outside_holiday_config_coverage_are_deferred_not_open() {
        let holidays = load_venue_holidays_config_from_str(include_str!(
            "../../../config/venue_calendar.exness_v0_3.toml"
        ))
        .unwrap();
        let venue = exness_instrument_venue_id("EURUSD");
        let clock = |recorded: &str, at: &str, cfg: Option<&VenueHolidayConfig>| {
            let cal = parse_exness_trade_sessions_to_calendar(
                "EURUSD",
                &synthetic_exness_fx_sessions(),
                utc_from_text(recorded).unwrap(),
                14,
                cfg,
            )
            .unwrap();
            evaluate_market_clock_at(&venue, utc_from_text(at).unwrap(), &[cal]).availability
        };
        let cfg = Some(&holidays);
        let rec = "2026-12-23T00:00:00Z";
        assert_eq!(
            clock(rec, "2026-12-31T12:00:00Z", cfg),
            Some(Availability::Open)
        );
        assert_eq!(
            clock(rec, "2027-01-02T12:00:00Z", cfg),
            Some(Availability::Closed)
        );
        assert_eq!(
            clock(rec, "2027-01-04T12:00:00Z", cfg),
            Some(Availability::Open)
        );
        let rec_march = "2027-03-20T00:00:00Z";
        assert_eq!(
            clock(rec_march, "2027-03-25T12:00:00Z", cfg),
            Some(Availability::Open)
        );
        assert_eq!(clock(rec_march, "2027-03-26T12:00:00Z", cfg), None);
        assert_eq!(
            clock("2028-12-20T00:00:00Z", "2028-12-25T12:00:00Z", cfg),
            None
        );
        // Instruments without a holiday overlay (crypto CFD) are unaffected.
        assert_eq!(
            clock(rec, "2027-01-04T12:00:00Z", None),
            Some(Availability::Open)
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

    /// Mutation gap M12: ticks received after the signal are look-ahead and never frozen.
    #[test]
    fn freeze_window_excludes_ticks_after_signal_and_before_lookback() {
        let mut buf = PreSignalTickBuffer::new(300);
        let signal = 1_766_275_200_000_000i64;
        for offset in [-61_000_000, -60_000_000, 0, 1, 5_000_000] {
            buf.push(
                "EURUSD",
                LiveTick {
                    receive_ts_us: signal + offset,
                    event_ts_us: None,
                    bid_pts: 108_500,
                    ask_pts: 108_510,
                },
            );
        }
        let frozen: Vec<i64> = buf
            .freeze_window("EURUSD", signal, 60)
            .ticks
            .iter()
            .map(|t| t.receive_ts_us - signal)
            .collect();
        assert_eq!(frozen, [-60_000_000, 0]);
    }

    /// Mutation gap M10: a session without a stated `enabled` mode is never treated as open.
    #[test]
    fn empty_or_missing_trade_mode_is_not_open() {
        for entry in [
            json!({ "trade_mode": "", "week_start_time": "Mon, 00:00:00", "week_end_time": "Mon, 23:59:59" }),
            json!({ "week_start_time": "Mon, 00:00:00", "week_end_time": "Mon, 23:59:59" }),
        ] {
            let monday = utc_from_text("2026-12-21T01:00:00Z").unwrap();
            let cal =
                parse_exness_trade_sessions_to_calendar("EURUSD", &json!([entry]), monday, 0, None)
                    .unwrap();
            assert_eq!(cal.days[0].availability, Availability::Closed);
            assert!(cal.days[0].sessions.is_empty());
        }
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

    #[test]
    fn flush_config_defaults_are_named_256_ticks_and_5_seconds() {
        let cfg = RecorderConfig::default();
        assert_eq!(cfg.flush_batch_size, 256);
        assert_eq!(cfg.flush_interval_ms, 5_000);
        assert_eq!(cfg.flush_batch_size, DEFAULT_FLUSH_BATCH_SIZE);
        assert_eq!(cfg.flush_interval_ms, DEFAULT_FLUSH_INTERVAL_MS);
    }

    /// P0A-10 F1: provider JSON numbers are floats printed with ~17 significant digits
    /// (`points × 10^-digits`), e.g. a synthetic 5-decimal price arrives as
    /// `2.4681300000000004` or `0.8765400000000001`. These are valid quotes and must parse to
    /// exact points without loss. Literals are synthetic shapes, not live prices.
    #[test]
    fn accepts_provider_float_serialization_noise_without_loss() {
        let cases: &[(&str, u8, i64)] = &[
            ("2.4681300000000004", 5, 246_813),
            ("0.8765400000000001", 5, 87_654),
            ("123.45700000000001", 3, 123_457),
            // Below the tick by float noise (same 16-digit shape) -> recovers to nearest tick.
            ("2.4681299999999999", 5, 246_813),
            ("2.4681300000000005", 5, 246_813),
            // Exact trailing zeros / clean decimals keep working.
            ("2.46813", 5, 246_813),
            ("2.4681300", 5, 246_813),
            ("123.457", 3, 123_457),
            ("123.4", 3, 123_400),
        ];
        for &(literal, digits, expected_pts) in cases {
            let val: serde_json::Value = serde_json::from_str(literal).unwrap();
            assert_eq!(
                val.to_string(),
                literal,
                "serde_json arbitrary_precision must keep exact wire text"
            );
            assert_eq!(
                parse_price_json_to_points(&val, digits),
                Some(expected_pts),
                "literal {literal} digits {digits}"
            );
            assert_eq!(
                parse_price_text_to_points(literal, digits),
                Some(expected_pts),
                "literal {literal} digits {digits}"
            );
        }
    }

    /// P0A-10 F1/M2: real extra precision beyond `digits` is NEVER rounded or truncated
    /// silently — it is rejected so the caller counts it in `tick_rejections`.
    #[test]
    fn rejects_real_extra_precision_without_silent_rounding() {
        let cases: &[(&str, u8)] = &[
            ("2.468135", 5),       // genuine 6th decimal (0.5 tick)
            ("2.468130001", 5),    // genuine sub-tick extra precision (0.1 tick)
            ("2.4681300001", 5),   // 1e-4 tick beyond digits
            ("123.4575", 3),       // genuine 4th decimal on JPY pair
            ("123.4570000001", 3), // 1e-7 tick beyond digits
            ("2.46813e0", 5),      // exponent form is not a plain decimal -> fail closed
            ("abc", 5),
            ("", 5),
            (".5", 5),
            ("1.23", 19), // digits >= 19 overflows i64 scale -> fail-closed None, never panic
            ("1.23", 255),
        ];
        for &(literal, digits) in cases {
            assert_eq!(
                parse_price_text_to_points(literal, digits),
                None,
                "literal {literal} digits {digits} must be rejected, never rounded"
            );
        }
    }

    /// A3 / M7 / M9: only a complete 4-part `exness:EXNESS_OTC:<SYMBOL>:<contract>` listing ID
    /// is accepted; bare symbols, other providers/venues and malformed symbols return Err.
    #[test]
    fn venue_calendar_id_accepts_only_complete_exness_otc_listing_id() {
        // Valid full listing ID → EXNESS:<symbol>, not EXNESS_OTC (M7).
        let venue = exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:EURUSD:SPOT").unwrap();
        assert_eq!(venue.as_str(), "EXNESS:EURUSD");
        assert_ne!(venue.as_str(), "EXNESS_OTC");

        // Lowercase symbol is normalised to uppercase.
        assert_eq!(
            exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:eurusd:SPOT")
                .unwrap()
                .as_str(),
            "EXNESS:EURUSD",
            "lowercase symbol must be normalised"
        );

        // M9: BTCUSD maps to its own calendar, not to forex.
        assert_eq!(
            exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:BTCUSD:SPOT")
                .unwrap()
                .as_str(),
            "EXNESS:BTCUSD"
        );
        assert_ne!(
            exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:BTCUSD:SPOT")
                .unwrap()
                .as_str(),
            "EXNESS:EURUSD"
        );

        // Rejected inputs (all Err, never panic).
        for bad in [
            "exness:EXNESS_OTC:EUR USD:SPOT",      // space in symbol
            "exness:BINANCE:BTCUSDT:SPOT",         // wrong venue
            "BTCUSDT",                             // bare symbol
            "",                                    // empty
            "exness:EXNESS_OTC:EURUSD",            // 3 parts only
            "exness:EXNESS_OTC:EURUSD:SPOT:EXTRA", // 5 parts
            "exness:EXNESS_OTC::SPOT",             // empty symbol
            "exness:EXNESS_OTC:EURUSD:",           // empty contract type
            "other:EXNESS_OTC:EURUSD:SPOT",        // wrong provider
        ] {
            assert!(
                exness_venue_calendar_id_for_listing(bad).is_err(),
                "{bad:?} must be rejected"
            );
        }
        // Over-long symbol is rejected instead of panicking inside VenueId::new.
        let long_symbol = "A".repeat(200);
        let long_id = format!("exness:EXNESS_OTC:{long_symbol}:SPOT");
        assert!(exness_venue_calendar_id_for_listing(&long_id).is_err());
    }
}
