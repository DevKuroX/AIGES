//! Synchronous Price Recorder core (A-11, FR-DATA-02, FR-DATA-10, FR-DATA-11, NFR-07, SAKSI-C13).
//!
//! Pure synchronous domain/data logic (ADR-030: zero Tokio here):
//! - Tiered recording (`Active`, `DiscoveryCalibration`) with strict capacity limits;
//!   `Universe` (1-minute bar) is explicitly unimplemented in MVP and rejected fail-closed so
//!   Universe never turns into full-universe tick recording.
//! - Asset classification by explicit `category` / allowlist (NEVER `calc_mode`, because Exness
//!   reports `calc_mode="forex"` for `BTCUSD`).
//! - Market session state (`Open` vs `Closed` for Exness forex Sun 22:05–Fri 21:59 UTC + major
//!   holidays; 24/7 for active crypto CFD test mechanics).
//! - Gap classification: outage while `Open` -> `GAP` / `PROVIDER_UNAVAILABLE` with zero fill;
//!   market `Closed` -> `CLOSED`, never `GAP`, never filled with last-value carry-forward.
//! - Pre-signal ring buffer per instrument with `freeze_pre_signal_window` for `SAKSI-C13`.

use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Datelike, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const FOREX_MAJORS: &[&str] = &[
    "EURUSD", "GBPUSD", "USDJPY", "AUDUSD", "USDCAD", "USDCHF", "NZDUSD",
];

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarketSessionState {
    Open,
    Closed,
}

/// Exness forex session schedule (verified in PoC-05 `trade_sessions`):
/// Open Sunday 22:05 UTC through Friday 21:59 UTC, excluding Christmas Day (Dec 25) and
/// New Year's Day (Jan 1).
pub fn forex_session_state(utc: DateTime<Utc>) -> MarketSessionState {
    if (utc.month() == 12 && utc.day() == 25) || (utc.month() == 1 && utc.day() == 1) {
        return MarketSessionState::Closed;
    }
    let minutes_of_day = utc.hour() * 60 + utc.minute();
    match utc.weekday() {
        Weekday::Sat => MarketSessionState::Closed,
        Weekday::Sun => {
            if minutes_of_day >= 22 * 60 + 5 {
                MarketSessionState::Open
            } else {
                MarketSessionState::Closed
            }
        }
        Weekday::Fri => {
            if minutes_of_day < 22 * 60 {
                MarketSessionState::Open
            } else {
                MarketSessionState::Closed
            }
        }
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu => MarketSessionState::Open,
    }
}

pub fn session_state_for_asset(
    asset: InstrumentAssetClass,
    utc: DateTime<Utc>,
) -> MarketSessionState {
    match asset {
        InstrumentAssetClass::ForexMajor => forex_session_state(utc),
        InstrumentAssetClass::CryptoCfdTestOnly => MarketSessionState::Open,
        InstrumentAssetClass::Other => forex_session_state(utc),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FeedEventKind {
    Gap,
    ProviderUnavailable,
    Closed,
}

impl FeedEventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Gap => "GAP",
            Self::ProviderUnavailable => "PROVIDER_UNAVAILABLE",
            Self::Closed => "CLOSED",
        }
    }
}

/// Classifies a feed silence/disconnect interval without ever fabricating fill ticks (NFR-07).
pub fn classify_feed_interruption(
    asset: InstrumentAssetClass,
    at_utc: DateTime<Utc>,
    is_disconnect: bool,
) -> FeedEventKind {
    if session_state_for_asset(asset, at_utc) == MarketSessionState::Closed {
        return FeedEventKind::Closed;
    }
    if is_disconnect {
        FeedEventKind::ProviderUnavailable
    } else {
        FeedEventKind::Gap
    }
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

/// Lossless live tick in integer points + integer UTC microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveTick {
    pub ts_us: i64,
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

/// Per-instrument ring buffer retaining the most recent `buffer_seconds` of ticks so
/// `SAKSI-C13` can freeze pre-signal observations from `T - n` to `T`.
/// Never fabricates synthetic ticks during gaps or closures.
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

    pub fn push_tick(&mut self, instrument: &str, tick: LiveTick) {
        // Reject invalid crossed/zero ticks instead of polluting pre-signal buffer.
        if tick.bid_pts <= 0 || tick.ask_pts < tick.bid_pts {
            return;
        }
        let q = self
            .by_instrument
            .entry(instrument.to_ascii_uppercase())
            .or_default();
        q.push_back(tick);
        let cutoff = tick.ts_us.saturating_sub(self.buffer_us);
        while let Some(front) = q.front() {
            if front.ts_us < cutoff {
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
                    .filter(|t| t.ts_us >= start_us && t.ts_us <= signal_time_us)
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
    use aiges_domain::utc_from_text;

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
        // 3rd active exceeds max_active=2 -> CapacityExceeded
        assert!(matches!(
            reg.register(
                "USDJPY",
                RecordingTier::Active,
                InstrumentAssetClass::ForexMajor,
                "live_fx",
                3
            ),
            Err(WatchlistError::CapacityExceeded { max: 2, .. })
        ));
        // Universe tier rejected fail-closed
        assert_eq!(
            reg.register(
                "AUDUSD",
                RecordingTier::Universe,
                InstrumentAssetClass::ForexMajor,
                "live_fx",
                5
            ),
            Err(WatchlistError::UniverseTierNotImplemented)
        );
    }

    #[test]
    fn crypto_classified_by_category_not_calc_mode() {
        // Exness reports calc_mode="forex" for BTCUSD, but category="Cryptocurrencies"
        assert_eq!(
            classify_instrument("BTCUSD", Some("Cryptocurrencies")),
            InstrumentAssetClass::CryptoCfdTestOnly
        );
        assert_eq!(
            classify_instrument("EURUSD", Some("Majors")),
            InstrumentAssetClass::ForexMajor
        );
    }

    #[test]
    fn closed_market_is_classified_as_closed_never_gap() {
        // Sunday 07:00 UTC -> Forex CLOSED, Crypto OPEN
        let sun_morning = utc_from_text("2026-12-20T07:00:00Z").unwrap();
        assert_eq!(
            classify_feed_interruption(InstrumentAssetClass::ForexMajor, sun_morning, true),
            FeedEventKind::Closed
        );
        assert_eq!(
            classify_feed_interruption(InstrumentAssetClass::CryptoCfdTestOnly, sun_morning, true),
            FeedEventKind::ProviderUnavailable
        );

        // Monday 12:00 UTC -> Forex OPEN -> disconnect is PROVIDER_UNAVAILABLE, silence is GAP
        let mon_noon = utc_from_text("2026-12-21T12:00:00Z").unwrap();
        assert_eq!(
            classify_feed_interruption(InstrumentAssetClass::ForexMajor, mon_noon, true),
            FeedEventKind::ProviderUnavailable
        );
        assert_eq!(
            classify_feed_interruption(InstrumentAssetClass::ForexMajor, mon_noon, false),
            FeedEventKind::Gap
        );
    }

    #[test]
    fn pre_signal_buffer_freezes_ticks_before_t_and_never_fills_gaps() {
        let mut buf = PreSignalTickBuffer::new(60);
        let t0 = 1_766_000_000_000_000i64;
        buf.push_tick(
            "EURUSD",
            LiveTick {
                ts_us: t0 - 20_000_000,
                bid_pts: 108_500,
                ask_pts: 108_510,
            },
        );
        buf.push_tick(
            "EURUSD",
            LiveTick {
                ts_us: t0 - 5_000_000,
                bid_pts: 108_505,
                ask_pts: 108_515,
            },
        );
        // Simulate gap: must NOT fabricate any tick!
        buf.on_gap_event("EURUSD");
        assert_eq!(buf.len_for("EURUSD"), 2);

        // Future tick after signal_time T must not leak into frozen pre-signal snapshot
        buf.push_tick(
            "EURUSD",
            LiveTick {
                ts_us: t0 + 1_000_000,
                bid_pts: 108_999,
                ask_pts: 109_009,
            },
        );

        let snap = buf.freeze_window("EURUSD", t0, 30);
        assert_eq!(snap.ticks.len(), 2);
        assert!(snap.ticks.iter().all(|t| t.ts_us <= t0));
        assert_eq!(snap.ticks[0].bid_pts, 108_500);
        assert_eq!(snap.ticks[1].bid_pts, 108_505);
    }
}
