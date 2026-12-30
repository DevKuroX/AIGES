//! `ExnessMarketDataAdapter` and forex H1 bid/ask normalization + validation (A-06).
//!
//! - Implements [`MarketDataAdapter`] with explicit [`CapabilityDeclaration`].
//! - Parses every price from JSON text (never `f64`) onto the instrument's `point_digits` grid
//!   with the recorder's strict noise rule; real extra precision is quarantined.
//! - Skips (counts, never stores) candles whose period had not ended when the page was received.
//! - Emits two [`BarObservation`] rows per valid H1 candle (`BarPriceBasis::Bid` and
//!   `BarPriceBasis::Ask`), preserving Sunday session bars as-is.
//! - Quarantines `ask < bid`, `<= 0` prices, invalid OHLC, duplicate timestamps, and
//!   non-monotonic timestamps fail-closed.
//! - Marks bars after a gap with `DataQuality::Gap` unless every missing bar falls inside a
//!   closure reported by the provider's own `trade_sessions` (never hardcoded hours or dates).

use std::collections::HashSet;
use std::str::FromStr;

use aiges_domain::calendar::{VenueClosureKind, VenueRegularWeekEntry};
use aiges_domain::{
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument,
    CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal,
    DomainError, DomainResult, InstrumentRegistration, IntegrityReport, Listing, ListingId,
    ListingMarketProfile, MarketClass, Observation, ObservationKind, ObservationValue,
    PriceSemantic, ProfileOriginMode, ProfileValidity, ProvenanceRecord, QuarantineReason,
    QuarantineRecord, QuarantineSeverity, RawArtifact, Symbol, TickSizeTier, TimestampSet,
    VenueHolidayConfig, VenueHolidayEntry, VenueId, VenueSegment, VolumeKind,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::adapter::{
    AdapterObservationKind, AvailabilityCapability, BarFieldCapability, CapabilityDeclaration,
    CapabilitySupport, HistoricalDepthCapability, HistoricalRequest, LicenseStorageCapability,
    MarketDataAdapter, RateLimitCapability, TimestampCapability,
};
use crate::pipeline::IngestionBatch;
use crate::recorder::{parse_exness_trade_sessions_to_calendar, parse_price_json_to_points};

pub const EXNESS_ADAPTER_ID: &str = "exness-forex-h1-adapter-v0.1.0";
pub const EXNESS_PROVIDER_ID: &str = "exness";
pub const EXNESS_VENUE_ID: &str = "EXNESS_OTC";
pub const EXNESS_SOURCE_PRODUCT_H1: &str = "exness_forex_h1_bid_ask";
pub const EXNESS_SOURCE_PRODUCT_CRYPTO_H1: &str = "exness_crypto_cfd_h1_bid_ask";
pub const EXNESS_SOURCE_PRODUCT_STOCK_H1: &str = "exness_stock_cfd_h1_bid_ask";
pub const EXNESS_SCHEMA_VERSION: &str = "exness-trader-api-v1-candles-both";
pub const EXNESS_PIPELINE_VERSION: &str = "aiges-exness-p0a-v0.3.0";
/// Previous pipeline versions whose `raw_payload_pages` may lack currency fields in
/// `request_context_json` and may copy currency/class from the source DB listing during rebuild.
pub const EXNESS_LEGACY_PIPELINE_VERSIONS: &[&str] =
    &["aiges-exness-p0a-v0.1.0", "aiges-exness-p0a-v0.2.0"];

/// Parses a JSON string or number directly into [`Decimal`] from its exact decimal text
/// representation, never converting through `f64`.
pub fn parse_decimal_from_json_text(val: &serde_json::Value) -> Option<Decimal> {
    match val {
        serde_json::Value::String(s) => Decimal::from_str(s.trim()).ok(),
        serde_json::Value::Number(n) => Decimal::from_str(&n.to_string()).ok(),
        _ => None,
    }
}

/// Weekly closures taken from the provider's current `trade_sessions` (UTC). The provider only
/// reports today's schedule, so history is matched with the whole week shifted by at most one
/// hour (daylight saving). Holidays are not covered: a holiday closure stays a `GAP`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderWeeklySessions {
    /// Open windows in seconds from Monday 00:00 UTC, end inclusive.
    open_windows: Vec<(i64, i64)>,
}

const WEEK_SECONDS: i64 = 7 * 86_400;

impl ProviderWeeklySessions {
    /// `None` when the schedule cannot prove any closure (missing, malformed, or never open).
    /// Only entries that say `trading_disabled` count as closed; an unknown mode counts as open.
    pub fn from_trade_sessions(symbol: &str, trade_sessions: &serde_json::Value) -> Option<Self> {
        let mut entries = trade_sessions.clone();
        for entry in entries.as_array_mut()? {
            let closed = entry
                .get("trade_mode")
                .and_then(|v| v.as_str())
                .is_some_and(|m| m.eq_ignore_ascii_case("trading_disabled"));
            if !closed {
                entry
                    .as_object_mut()?
                    .insert("trade_mode".into(), "enabled".into());
            }
        }
        let monday = DateTime::<Utc>::from_timestamp(4 * 86_400, 0)?;
        let calendar =
            parse_exness_trade_sessions_to_calendar(symbol, &entries, monday, 6, None).ok()?;
        let mut open_windows = Vec::new();
        for (day, entry) in calendar.days.iter().enumerate() {
            let base = i64::try_from(day).ok()? * 86_400;
            for session in &entry.sessions {
                let seconds = |text: &str| {
                    NaiveTime::parse_from_str(text, "%H:%M:%S")
                        .ok()
                        .map(|t| base + i64::from(t.num_seconds_from_midnight()))
                };
                let window = (
                    seconds(&session.open_time_local)?,
                    seconds(&session.close_time_local)?,
                );
                if window.1 < window.0 {
                    return None;
                }
                open_windows.push(window);
            }
        }
        (!open_windows.is_empty()).then_some(Self { open_windows })
    }

    fn is_open_during(&self, start: DateTime<Utc>, step: Duration, shift_seconds: i64) -> bool {
        let from = (i64::from(start.weekday().num_days_from_monday()) * 86_400
            + i64::from(start.time().num_seconds_from_midnight())
            - shift_seconds)
            .rem_euclid(WEEK_SECONDS);
        let to = from + step.num_seconds();
        self.open_windows.iter().any(|(open, close)| {
            [0, WEEK_SECONDS]
                .iter()
                .any(|week| open + week < to && close + week >= from)
        })
    }
}

/// True when at least one bar slot in `[first_missing, end)` is not explained by a provider
/// closure. Without a usable schedule every missing slot is unexplained (`FR-DATA-02`).
pub fn has_unexplained_missing_bars(
    first_missing: DateTime<Utc>,
    end: DateTime<Utc>,
    step: Duration,
    sessions: Option<&ProviderWeeklySessions>,
) -> bool {
    if first_missing >= end {
        return false;
    }
    let Some(sessions) = sessions else {
        return true;
    };
    ![0, -3_600, 3_600].iter().any(|shift| {
        let mut slot = first_missing;
        while slot < end {
            if sessions.is_open_during(slot, step, *shift) {
                return false;
            }
            slot += step;
        }
        true
    })
}

/// Per-instrument historical gap calendar snapshot (`K-25`, `AUD-P0-DATA-15`, P0A-17 B9).
///
/// Contains only the `regular_week` and `closure` rows explicitly listing `instrument`.
/// Serialized into `request_context_json` for new pipeline pages so `rebuild-from-raw`
/// reproduces the exact same `data_quality` and digest even if the on-disk config changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoricalGapCalendar {
    pub instrument: String,
    pub config_version: String,
    pub regular_weeks: Vec<VenueRegularWeekEntry>,
    pub closures: Vec<VenueHolidayEntry>,
    /// When `true` (v0.4+), `explain_gap` skips ±1 h DST tolerance: every seasonal
    /// window is declared explicitly, so tolerance would hide real gaps (P0A-25-FIX A2).
    #[serde(default)]
    pub disable_dst_shift: bool,
}

fn weekday_from_short_label(label: &str) -> Option<Weekday> {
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

fn regular_week_open_windows(rw: &VenueRegularWeekEntry) -> Option<Vec<(i64, i64)>> {
    let mut windows = Vec::with_capacity(rw.sessions.len());
    for s in &rw.sessions {
        let wd = weekday_from_short_label(&s.weekday)?;
        let base = i64::from(wd.num_days_from_monday()) * 86_400;
        let open_t = NaiveTime::parse_from_str(s.open_utc.trim(), "%H:%M:%S").ok()?;
        let close_t = NaiveTime::parse_from_str(s.close_utc.trim(), "%H:%M:%S").ok()?;
        let open_s = base + i64::from(open_t.num_seconds_from_midnight());
        let close_s = base + i64::from(close_t.num_seconds_from_midnight());
        if close_s < open_s {
            return None;
        }
        windows.push((open_s, close_s));
    }
    (!windows.is_empty()).then_some(windows)
}

fn slot_open_in_windows(
    windows: &[(i64, i64)],
    start: DateTime<Utc>,
    step: Duration,
    shift_seconds: i64,
) -> bool {
    let from = (i64::from(start.weekday().num_days_from_monday()) * 86_400
        + i64::from(start.time().num_seconds_from_midnight())
        - shift_seconds)
        .rem_euclid(WEEK_SECONDS);
    let to = from + step.num_seconds();
    windows.iter().any(|(open, close)| {
        [0, WEEK_SECONDS]
            .iter()
            .any(|week| open + week < to && close + week >= from)
    })
}

impl HistoricalGapCalendar {
    /// Extracts the exact calendar slice for `instrument` from a loaded [`VenueHolidayConfig`].
    /// Instruments not listed in the config receive empty slices (never inheriting another
    /// instrument's schedule or closures, `K-25`).
    pub fn from_venue_calendar_config(instrument: &str, cfg: &VenueHolidayConfig) -> Self {
        let norm = instrument.trim().to_ascii_uppercase();
        let regular_weeks = cfg
            .regular_weeks
            .iter()
            .filter(|rw| rw.covers_instrument(&norm))
            .cloned()
            .collect();
        let closures = cfg
            .holidays
            .iter()
            .filter(|h| h.instruments.iter().any(|s| s == &norm))
            .cloned()
            .collect();
        Self {
            instrument: norm,
            config_version: cfg.version.clone(),
            regular_weeks,
            closures,
            disable_dst_shift: cfg.disable_dst_shift,
        }
    }

    fn closure_on(&self, date: NaiveDate) -> Option<&VenueHolidayEntry> {
        self.closures
            .iter()
            .find(|c| c.date == date && c.instruments.iter().any(|s| s == &self.instrument))
    }

    fn regular_week_on(&self, date: NaiveDate) -> Option<&VenueRegularWeekEntry> {
        self.regular_weeks
            .iter()
            .find(|rw| rw.covers_instrument(&self.instrument) && rw.covers_date(date))
    }

    /// Validates that this calendar slice has a valid `regular_week` registration for
    /// `self.instrument` covering every UTC calendar date in `start_date..=end_date` inclusive
    /// (`K-47`, P0A-23). Unrecorded holiday closures are NOT a reason to reject.
    pub fn validate_date_range(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> DomainResult<()> {
        let mut matching: Vec<&VenueRegularWeekEntry> = self
            .regular_weeks
            .iter()
            .filter(|rw| {
                rw.covers_instrument(&self.instrument) && regular_week_open_windows(rw).is_some()
            })
            .collect();
        if matching.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "instrument '{}' is not registered in venue calendar '{}' (no regular_week entry covering {}..={})",
                self.instrument, self.config_version, start_date, end_date
            )));
        }
        if end_date < start_date {
            return Err(DomainError::ValidationError(format!(
                "invalid calendar validation range for instrument '{}' in venue calendar '{}': {}..={}",
                self.instrument, self.config_version, start_date, end_date
            )));
        }
        matching.sort_by_key(|rw| rw.valid_from);
        let mut cursor = start_date;
        for rw in matching {
            if rw.valid_to.is_some_and(|to| to < cursor) {
                continue;
            }
            if rw.valid_from > cursor {
                return Err(DomainError::ValidationError(format!(
                    "venue calendar '{}' does not cover instrument '{}' on {} (requested range {}..={})",
                    self.config_version, self.instrument, cursor, start_date, end_date
                )));
            }
            match rw.valid_to {
                None => return Ok(()),
                Some(to) if to >= end_date => return Ok(()),
                Some(to) => {
                    cursor = to.succ_opt().ok_or_else(|| {
                        DomainError::ValidationError(format!(
                            "venue calendar '{}' validity upper bound overflow for instrument '{}'",
                            self.config_version, self.instrument
                        ))
                    })?;
                }
            }
        }
        Err(DomainError::ValidationError(format!(
            "venue calendar '{}' does not cover instrument '{}' on {} (requested range {}..={})",
            self.config_version, self.instrument, cursor, start_date, end_date
        )))
    }

    /// Evaluates every missing bar slot in `[first_missing, end)` against this instrument's
    /// calendar on each slot's own date (`closure` first, then `regular_week` with `±1h` DST
    /// shift). Returns `Some(bases)` when every missing slot is explained, or `None` when any
    /// slot is unexplained (`DataQuality::Gap`).
    pub fn explain_gap(
        &self,
        first_missing: DateTime<Utc>,
        end: DateTime<Utc>,
        step: Duration,
    ) -> Option<Vec<String>> {
        if first_missing >= end {
            return Some(Vec::new());
        }
        // v0.4+ declares every seasonal window explicitly: ±1 h tolerance is disabled
        // so a slot genuinely outside the declared window is correctly classified GAP.
        let shifts: &[i64] = if self.disable_dst_shift {
            &[0i64]
        } else {
            &[0i64, -3_600, 3_600]
        };
        for &shift in shifts {
            let mut slot = first_missing;
            let mut all_explained = true;
            let mut bases: Vec<String> = Vec::new();
            let mut push_basis = |b: String| {
                if !bases.contains(&b) {
                    bases.push(b);
                }
            };
            while slot < end {
                let slot_date = slot.date_naive();
                let mut slot_closed = false;
                if let Some(closure) = self.closure_on(slot_date) {
                    match closure.kind {
                        VenueClosureKind::FullDay => {
                            slot_closed = true;
                            push_basis(format!("closure:{slot_date}"));
                        }
                        VenueClosureKind::EarlyClose => {
                            if let Some(close_t) = closure
                                .close_utc
                                .as_deref()
                                .and_then(|s| NaiveTime::parse_from_str(s.trim(), "%H:%M:%S").ok())
                            {
                                if slot.time() > close_t {
                                    slot_closed = true;
                                    push_basis(format!("closure:{slot_date}"));
                                }
                            }
                        }
                    }
                }
                if !slot_closed {
                    let Some(rw) = self.regular_week_on(slot_date) else {
                        all_explained = false;
                        break;
                    };
                    let Some(windows) = regular_week_open_windows(rw) else {
                        all_explained = false;
                        break;
                    };
                    if slot_open_in_windows(&windows, slot, step, shift) {
                        all_explained = false;
                        break;
                    }
                    let label = if rw.is_extrapolated(slot_date) {
                        "regular_week_extrapolated"
                    } else {
                        "regular_week"
                    };
                    push_basis(label.to_string());
                }
                slot += step;
            }
            if all_explained {
                return Some(bases);
            }
        }
        None
    }
}

/// Schedule source used to classify missing bars during Exness normalization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExnessGapSchedule {
    /// K-25 / P0A-17: per-instrument historical calendar evaluated on each bar's own date.
    Historical(HistoricalGapCalendar),
    /// Pre-P0A-17 rebuild compatibility only (`EXNESS_LEGACY_PIPELINE_VERSIONS`).
    LegacyWeekly(ProviderWeeklySessions),
}

/// True when at least one bar slot in `[first_missing, end)` is not explained by `schedule`.
pub fn has_unexplained_missing_bars_with_schedule(
    first_missing: DateTime<Utc>,
    end: DateTime<Utc>,
    step: Duration,
    schedule: Option<&ExnessGapSchedule>,
) -> bool {
    explain_missing_bars_with_schedule(first_missing, end, step, schedule).is_none()
}

/// Returns `Some(basis)` when every missing slot in `[first_missing, end)` is explained by
/// `schedule`, or `None` when any slot is unexplained (`DataQuality::Gap`).
pub fn explain_missing_bars_with_schedule(
    first_missing: DateTime<Utc>,
    end: DateTime<Utc>,
    step: Duration,
    schedule: Option<&ExnessGapSchedule>,
) -> Option<String> {
    if first_missing >= end {
        return Some(String::new());
    }
    match schedule {
        None => None,
        Some(ExnessGapSchedule::Historical(cal)) => cal
            .explain_gap(first_missing, end, step)
            .map(|bases| bases.join(",")),
        Some(ExnessGapSchedule::LegacyWeekly(sessions)) => {
            if has_unexplained_missing_bars(first_missing, end, step, Some(sessions)) {
                None
            } else {
                Some(String::new())
            }
        }
    }
}

/// Provider facts required to validate candles, from `getInstrumentCondition` plus the
/// per-instrument historical calendar (`K-25`, P0A-17 B9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExnessBarConditions {
    pub point_digits: u8,
    pub gap_schedule: Option<ExnessGapSchedule>,
}

impl ExnessBarConditions {
    /// Fails closed when `point_digits` is absent or implausible. Does NOT use response
    /// `trade_sessions` for historical gap classification (`AUD-P0-DATA-15`, K-25).
    pub fn from_provider_condition(
        registration: &InstrumentRegistration,
        condition: &serde_json::Value,
    ) -> DomainResult<Self> {
        Self::from_provider_condition_with_calendar(registration, condition, None)
    }

    /// Same as [`Self::from_provider_condition`], attaching an explicit per-instrument
    /// [`HistoricalGapCalendar`] for non-crypto instruments. Crypto trades 24/7, so its
    /// schedule is always `None`.
    pub fn from_provider_condition_with_calendar(
        registration: &InstrumentRegistration,
        condition: &serde_json::Value,
        historical_calendar: Option<&HistoricalGapCalendar>,
    ) -> DomainResult<Self> {
        let symbol = registration.listing.symbol.as_str();
        let point_digits = condition
            .get("point_digits")
            .and_then(|v| v.as_u64())
            .and_then(|d| u8::try_from(d).ok())
            .filter(|d| *d <= 12)
            .ok_or_else(|| {
                DomainError::ValidationError(format!(
                    "provider condition for '{symbol}' has no valid 'point_digits' (fail-closed)"
                ))
            })?;
        let gap_schedule = match registration.instrument.market_class {
            MarketClass::Crypto => None,
            _ => historical_calendar
                .cloned()
                .map(ExnessGapSchedule::Historical),
        };
        Ok(Self {
            point_digits,
            gap_schedule,
        })
    }

    /// Legacy pre-P0A-17 constructor for rebuilding old `EXNESS_LEGACY_PIPELINE_VERSIONS` pages
    /// using the `trade_sessions` embedded in their `provider_condition`.
    pub fn from_legacy_provider_condition(
        registration: &InstrumentRegistration,
        condition: &serde_json::Value,
    ) -> DomainResult<Self> {
        let mut base = Self::from_provider_condition(registration, condition)?;
        if registration.instrument.market_class != MarketClass::Crypto {
            let symbol = registration.listing.symbol.as_str();
            base.gap_schedule = condition
                .get("trade_sessions")
                .and_then(|v| ProviderWeeklySessions::from_trade_sessions(symbol, v))
                .map(ExnessGapSchedule::LegacyWeekly);
        }
        Ok(base)
    }
}

/// Provider instrument category for Exness registration (A-07 P0A-03, P0A-05 prep).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExnessInstrumentCategory {
    Forex,
    Crypto,
    Stock,
}

/// Active ISO 4217 currency codes accepted for `MarketClass::Forex` (A-07, P0A-17).
///
/// Includes supranational currency codes (`XAF`, `XCD`, `XCG`, `XOF`, `XPF`) and excludes
/// precious metals (`XAU`, `XAG`, `XPT`, `XPD`), special/bond/test/unknown codes (`XDR`,
/// `XBA`..=`XBD`, `XSU`, `XUA`, `XTS`, `XXX`), energy codes (`XNG`), and non-ISO offshore
/// codes (`CNH`).
pub const ISO_4217_ACTIVE_CURRENCIES: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "ANG", "AOA", "ARS", "AUD", "AWG", "AZN", "BAM", "BBD", "BDT",
    "BGN", "BHD", "BIF", "BMD", "BND", "BOB", "BOV", "BRL", "BSD", "BTN", "BWP", "BYN", "BZD",
    "CAD", "CDF", "CHE", "CHF", "CHW", "CLF", "CLP", "CNY", "COP", "COU", "CRC", "CUP", "CVE",
    "CZK", "DJF", "DKK", "DOP", "DZD", "EGP", "ERN", "ETB", "EUR", "FJD", "FKP", "GBP", "GEL",
    "GHS", "GIP", "GMD", "GNF", "GTQ", "GYD", "HKD", "HNL", "HTG", "HUF", "IDR", "ILS", "INR",
    "IQD", "IRR", "ISK", "JMD", "JOD", "JPY", "KES", "KGS", "KHR", "KMF", "KPW", "KRW", "KWD",
    "KYD", "KZT", "LAK", "LBP", "LKR", "LRD", "LSL", "LYD", "MAD", "MDL", "MGA", "MKD", "MMK",
    "MNT", "MOP", "MRU", "MUR", "MVR", "MWK", "MXN", "MXV", "MYR", "MZN", "NAD", "NGN", "NIO",
    "NOK", "NPR", "NZD", "OMR", "PAB", "PEN", "PGK", "PHP", "PKR", "PLN", "PYG", "QAR", "RON",
    "RSD", "RUB", "RWF", "SAR", "SBD", "SCR", "SDG", "SEK", "SGD", "SHP", "SLE", "SOS", "SRD",
    "SSP", "STN", "SVC", "SYP", "SZL", "THB", "TJS", "TMT", "TND", "TOP", "TRY", "TTD", "TWD",
    "TZS", "UAH", "UGX", "USD", "USN", "UYI", "UYU", "UYW", "UZS", "VED", "VES", "VND", "VUV",
    "WST", "XAF", "XCD", "XCG", "XOF", "XPF", "YER", "ZAR", "ZMW", "ZWG",
];

pub fn is_iso_4217_active_currency(code: &str) -> bool {
    ISO_4217_ACTIVE_CURRENCIES.contains(&code)
}

/// Builds the canonical Exness [`ListingId`] for a symbol without requiring currency metadata
/// (used by read-only summary queries such as `intraday-summary`).
pub fn exness_listing_id(symbol: &str) -> DomainResult<(String, ListingId)> {
    let norm = symbol.trim().to_ascii_uppercase();
    if norm.is_empty() || norm.len() > 20 || !norm.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(DomainError::ValidationError(format!(
            "invalid Exness symbol '{symbol}': expected ASCII alphanumeric (1..=20 chars)"
        )));
    }
    let listing_id = ListingId::new(&format!(
        "{}:{}:{}:{}",
        EXNESS_PROVIDER_ID, EXNESS_VENUE_ID, norm, "SPOT"
    ))?;
    Ok((norm, listing_id))
}

fn required_condition_string<'a>(
    symbol: &str,
    condition: &'a serde_json::Value,
    field: &str,
) -> DomainResult<&'a str> {
    let Some(raw) = condition.get(field) else {
        return Err(DomainError::ValidationError(format!(
            "Exness condition for symbol '{symbol}' is missing required field '{field}'"
        )));
    };
    let Some(text) = raw.as_str() else {
        return Err(DomainError::ValidationError(format!(
            "Exness condition for symbol '{symbol}' field '{field}' must be a string, got {raw}"
        )));
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "Exness condition for symbol '{symbol}' field '{field}' must not be empty"
        )));
    }
    Ok(trimmed)
}

/// Maps the provider `category` field from `getInstrumentCondition` to a supported
/// instrument category. Unknown/unsupported categories return `None` (fail-closed).
/// Observed Exness categories (P0A-04 probe): Majors, Minors, Exotic, Crypto, Stocks,
/// plus unsupported Metals, Indices, Energies, Heartbeat, Other.
pub fn exness_category_from_provider(raw: Option<&str>) -> Option<ExnessInstrumentCategory> {
    let c = raw?.trim().to_ascii_lowercase();
    if c.is_empty() {
        return None;
    }
    if c.contains("crypto") {
        return Some(ExnessInstrumentCategory::Crypto);
    }
    if c.contains("stock") || c.contains("share") || c == "equity" || c == "equities" {
        return Some(ExnessInstrumentCategory::Stock);
    }
    if c.contains("major")
        || c.contains("minor")
        || c.contains("exotic")
        || c.contains("forex")
        || c.contains("cross")
    {
        return Some(ExnessInstrumentCategory::Forex);
    }
    None
}

/// Builds layered identity for an Exness instrument strictly from the full provider condition
/// (`category`, `base_currency`, `quote_currency`). Never slices currencies from the symbol and
/// never defaults to `USD` (`AUD-P0-DATA-10`, P0A-17).
pub fn exness_registration_from_condition(
    symbol: &str,
    condition: &serde_json::Value,
) -> DomainResult<InstrumentRegistration> {
    let (norm, listing_id) = exness_listing_id(symbol)?;
    let raw_category = required_condition_string(&norm, condition, "category")?;
    let category = exness_category_from_provider(Some(raw_category)).ok_or_else(|| {
        DomainError::ValidationError(format!(
            "unsupported or unknown Exness category '{raw_category}' for symbol '{norm}' (fail-closed)"
        ))
    })?;
    let base = required_condition_string(&norm, condition, "base_currency")?.to_ascii_uppercase();
    let quote = required_condition_string(&norm, condition, "quote_currency")?.to_ascii_uppercase();
    if !base.bytes().all(|b| b.is_ascii_alphanumeric()) || base.len() > 16 {
        return Err(DomainError::ValidationError(format!(
            "Exness condition for symbol '{norm}' has invalid field 'base_currency' value '{base}'"
        )));
    }
    let quote_ccy = CurrencyCode::new(&quote).map_err(|_| {
        DomainError::ValidationError(format!(
            "Exness condition for symbol '{norm}' has invalid field 'quote_currency' value '{quote}'"
        ))
    })?;

    let (market_class, source_product, label): (MarketClass, &str, &str) = match category {
        ExnessInstrumentCategory::Forex => {
            if norm.len() != 6 || !norm.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Err(DomainError::ValidationError(format!(
                    "invalid forex pair '{norm}': expected 6 ASCII letters (e.g. EURUSD)"
                )));
            }
            if base == quote {
                return Err(DomainError::ValidationError(format!(
                    "invalid forex pair '{norm}': base_currency and quote_currency must differ ('{base}')"
                )));
            }
            if !is_iso_4217_active_currency(&base) {
                return Err(DomainError::ValidationError(format!(
                    "'{norm}' is not a valid ISO 4217 forex pair: base_currency '{base}' is not an active ISO 4217 currency"
                )));
            }
            if !is_iso_4217_active_currency(&quote) {
                return Err(DomainError::ValidationError(format!(
                    "'{norm}' is not a valid ISO 4217 forex pair: quote_currency '{quote}' is not an active ISO 4217 currency"
                )));
            }
            (
                MarketClass::Forex,
                EXNESS_SOURCE_PRODUCT_H1,
                "Exness Demo OTC",
            )
        }
        ExnessInstrumentCategory::Crypto => (
            MarketClass::Crypto,
            EXNESS_SOURCE_PRODUCT_CRYPTO_H1,
            "Exness Crypto CFD (Demo)",
        ),
        ExnessInstrumentCategory::Stock => (
            MarketClass::Equity,
            EXNESS_SOURCE_PRODUCT_STOCK_H1,
            "Exness Stock CFD (Demo)",
        ),
    };

    let canonical_id = CanonicalInstrumentId::new(&norm)?;
    let underlying = CanonicalInstrumentId::new(&format!("{base}/{quote}"))?;
    let venue_id = VenueId::new(EXNESS_VENUE_ID)?;
    let provider_id = aiges_domain::ProviderId::new(EXNESS_PROVIDER_ID)?;
    let listing_symbol = Symbol::new(&norm)?;
    let segment = VenueSegment::new("SPOT")?;
    Ok(InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: canonical_id.clone(),
            market_class,
            underlying: Some(underlying),
            external_ids: vec![],
        },
        listing: Listing {
            listing_id,
            canonical_instrument_id: canonical_id,
            venue_id,
            provider_id,
            symbol: listing_symbol,
            segment: Some(segment),
            price_currency: quote_ccy.clone(),
            settlement_currency: quote_ccy,
            contract_type: ContractType::Cfd,
            // The provider states no listing date; never fabricate one.
            valid_from: None,
            valid_to: None,
        },
        name: Some(format!("{norm} {label}")),
        equity: None,
        delisting_or_maturity_date: None,
        source_product: source_product.to_string(),
    })
}

pub const EXNESS_FX_PROFILE_VERSION: &str = "market-profile-exness-fx-v0.1";
pub const EXNESS_CRYPTO_PROFILE_VERSION: &str = "market-profile-exness-crypto-v0.1";
pub const EXNESS_EQUITY_PROFILE_VERSION: &str = "market-profile-exness-equity-v0.1";
pub const EXNESS_PROFILE_SOURCE: &str = "exness:getInstrumentCondition";

fn required_positive_decimal(
    symbol: &str,
    condition: &serde_json::Value,
    field: &str,
) -> DomainResult<Decimal> {
    let Some(raw) = condition.get(field) else {
        return Err(DomainError::ValidationError(format!(
            "Exness condition for symbol '{symbol}' is missing required field '{field}'"
        )));
    };
    let Some(value) = parse_decimal_from_json_text(raw) else {
        return Err(DomainError::ValidationError(format!(
            "Exness condition for symbol '{symbol}' field '{field}' must be a valid decimal, got {raw}"
        )));
    };
    if value <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "Exness condition for symbol '{symbol}' field '{field}' must be > 0, got {value}"
        )));
    }
    Ok(value)
}

fn required_point_digits(symbol: &str, condition: &serde_json::Value) -> DomainResult<u8> {
    condition
        .get("point_digits")
        .and_then(|v| v.as_u64())
        .and_then(|d| u8::try_from(d).ok())
        .filter(|d| *d <= 12)
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Exness condition for symbol '{symbol}' has no valid 'point_digits' (fail-closed)"
            ))
        })
}

/// Builds a versioned `ListingMarketProfile` for Exness forex or crypto CFD strictly from the
/// provider `getInstrumentCondition` payload (P0A-07, D1-D5 Opsi A). Missing or invalid
/// contract fields fail closed; no default is fabricated.
pub fn exness_profile_from_condition(
    symbol: &str,
    condition: &serde_json::Value,
    observed_at: DateTime<Utc>,
    recorded_at: DateTime<Utc>,
    validity: ProfileValidity,
) -> DomainResult<ListingMarketProfile> {
    let registration = exness_registration_from_condition(symbol, condition)?;
    let norm = registration.listing.symbol.as_str().to_string();
    let point_digits = required_point_digits(&norm, condition)?;
    let contract_size = required_positive_decimal(&norm, condition, "contract_size")?;
    let lot_min = required_positive_decimal(&norm, condition, "volume_min")?;
    let lot_step = required_positive_decimal(&norm, condition, "volume_step")?;
    let lot_max = match condition.get("volume_max").filter(|v| !v.is_null()) {
        None => None,
        Some(raw) => {
            let Some(value) = parse_decimal_from_json_text(raw) else {
                return Err(DomainError::ValidationError(format!(
                    "Exness condition for symbol '{norm}' field 'volume_max' must be a valid decimal, got {raw}"
                )));
            };
            if value <= Decimal::ZERO {
                return Err(DomainError::ValidationError(format!(
                    "Exness condition for symbol '{norm}' field 'volume_max' must be > 0, got {value}"
                )));
            }
            Some(value)
        }
    };
    let base_raw = required_condition_string(&norm, condition, "base_currency")?;
    let base_currency = CurrencyCode::new(base_raw)?;
    let quote_currency = registration.listing.price_currency.clone();
    let (calendar_venue_id, profile_version) = match registration.instrument.market_class {
        MarketClass::Forex => (VenueId::new("EXNESS_FX")?, EXNESS_FX_PROFILE_VERSION),
        MarketClass::Crypto => (
            VenueId::new("EXNESS_CRYPTO")?,
            EXNESS_CRYPTO_PROFILE_VERSION,
        ),
        MarketClass::Equity => (VenueId::new("EXNESS_STOCK")?, EXNESS_EQUITY_PROFILE_VERSION),
        _ => (VenueId::new("EXNESS")?, EXNESS_FX_PROFILE_VERSION),
    };
    let origin_mode = if validity.valid_from >= observed_at {
        ProfileOriginMode::ObservedPointInTime
    } else {
        ProfileOriginMode::RetrospectiveStaticAssumption
    };
    let condition_text = serde_json::to_string(condition).map_err(|err| {
        DomainError::ValidationError(format!(
            "Exness condition for symbol '{norm}' cannot be serialized for hashing: {err}"
        ))
    })?;
    let spec_sha256 = hex::encode(Sha256::digest(condition_text.as_bytes()));
    let profile = ListingMarketProfile {
        listing_id: registration.listing.listing_id,
        canonical_instrument_id: registration.instrument.canonical_instrument_id,
        market_class: registration.instrument.market_class,
        venue_id: registration.listing.venue_id,
        provider_id: registration.listing.provider_id,
        symbol: registration.listing.symbol,
        contract_type: registration.listing.contract_type,
        base_currency,
        quote_currency: quote_currency.clone(),
        price_currency: quote_currency.clone(),
        settlement_currency: quote_currency,
        contract_size,
        lot_min,
        lot_step,
        lot_max,
        min_notional: None,
        point_digits: Some(point_digits),
        tick_tiers: vec![TickSizeTier {
            min_price_inclusive: Decimal::ZERO,
            max_price_exclusive: None,
            tick_size: Decimal::new(1, u32::from(point_digits)),
        }],
        session_timezone: "UTC".to_string(),
        calendar_venue_id,
        daily_price_limit_pct: None,
        profile_version: profile_version.to_string(),
        spec_sha256,
        source: EXNESS_PROFILE_SOURCE.to_string(),
        origin_mode,
        observed_at,
        recorded_at,
        valid_from: validity.valid_from,
        valid_to: validity.valid_to,
    };
    profile.validate()?;
    Ok(profile)
}

pub fn exness_capability_declaration() -> CapabilityDeclaration {
    CapabilityDeclaration {
        adapter_id: EXNESS_ADAPTER_ID.to_string(),
        provider: EXNESS_PROVIDER_ID.to_string(),
        venue: EXNESS_VENUE_ID.to_string(),
        market_classes: vec![MarketClass::Forex, MarketClass::Crypto, MarketClass::Equity],
        supported_source_products: vec![
            EXNESS_SOURCE_PRODUCT_H1.to_string(),
            EXNESS_SOURCE_PRODUCT_CRYPTO_H1.to_string(),
            EXNESS_SOURCE_PRODUCT_STOCK_H1.to_string(),
        ],
        identity_fields: vec![
            "listing_id".to_string(),
            "canonical_instrument_id".to_string(),
            "provider_id".to_string(),
            "venue_id".to_string(),
            "symbol".to_string(),
        ],
        observation_kinds: vec![AdapterObservationKind::Bar],
        legacy_event_outputs: vec![],
        price_semantics: vec![PriceSemantic::Bid, PriceSemantic::Ask],
        bar_price_bases: vec![BarPriceBasis::Bid, BarPriceBasis::Ask],
        bar_fields: BarFieldCapability {
            prev_close: CapabilitySupport::Unsupported,
            open: CapabilitySupport::Full,
            high: CapabilitySupport::Full,
            low: CapabilitySupport::Full,
            close: CapabilitySupport::Full,
            volume: CapabilitySupport::Full,
            turnover: CapabilitySupport::Unsupported,
            trade_count: CapabilitySupport::Unsupported,
            bid: CapabilitySupport::Full,
            offer: CapabilitySupport::Full,
            isin: CapabilitySupport::Unsupported,
        },
        units: vec![
            "price:quote_currency_per_base_unit".to_string(),
            "volume_kind:tick".to_string(),
            "timeframe:H1".to_string(),
        ],
        timestamps: TimestampCapability {
            supported_fields: vec![
                "period_start".to_string(),
                "available_at".to_string(),
                "received_at".to_string(),
            ],
            exchange_timestamp_available: false,
            source_published_at_available: false,
            available_at_available: true,
            notes: vec![
                "available_at = candle period end (derived; the provider states no publish time)"
                    .to_string(),
                "UTC RFC 3339 candle timestamps; broker OTC feed (no central exchange timestamp)"
                    .to_string(),
            ],
        },
        availability: AvailabilityCapability {
            computes_market_availability: false,
            carries_availability_notes: true,
            trading_state_events_supported: false,
            notes: vec![
                "Gaps are GAP unless provider trade_sessions explain them; holidays are not covered"
                    .to_string(),
            ],
        },
        historical_depth: HistoricalDepthCapability {
            sample_only: false,
            notes: vec![
                "H1 bid/ask history from 2019-03-25 UTC on Exness Trader API demo".to_string(),
                "Sunday session H1 bars preserved as-is; D1 aggregation owned by B-11".to_string(),
            ],
        },
        license_storage: LicenseStorageCapability {
            license_status: "research_personal_no_redistribution".to_string(),
            storage_scope: "local_private_research_only".to_string(),
            redistribution: "prohibited".to_string(),
            notes: vec![
                "Accepted temporarily by owner (2026-12-20) for personal research without redistribution; formal Exness ToS confirmation required before P2 distribution"
                    .to_string(),
            ],
        },
        rate_limit: RateLimitCapability {
            network_access: true,
            requests_per_minute: Some(180),
            notes: vec![
                "Dynamic limits loaded from GET /limits with <= 0.75 headroom".to_string(),
            ],
        },
        known_limitations: vec![
            "demo_feed_unverified_vs_real".to_string(),
            "volume_is_broker_tick_count_not_central_exchange_volume".to_string(),
            "historical_swap_not_in_candles_estimated_via_OD22".to_string(),
            "read_only_get_endpoints_only_no_order_execution".to_string(),
        ],
    }
}

#[derive(Debug, Clone)]
pub struct ExnessMarketDataAdapter {
    capability: CapabilityDeclaration,
}

impl Default for ExnessMarketDataAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl ExnessMarketDataAdapter {
    pub fn new() -> Self {
        Self {
            capability: exness_capability_declaration(),
        }
    }
}

impl MarketDataAdapter for ExnessMarketDataAdapter {
    fn adapter_id(&self) -> &str {
        &self.capability.adapter_id
    }

    fn capability(&self) -> &CapabilityDeclaration {
        &self.capability
    }

    /// Reads an offline JSON file formatted as
    /// `{"instrument":"EURUSD","timeframe":"H1","point_digits":5,"candles":[...]}` with optional
    /// provider fields `category` and `trade_sessions` (for offline contract/capability tests). Live paginated backfill runs via the engine host
    /// job `backfill_provider_bars` using [`ExnessBlockingClient`] + [`normalize_and_validate_exness_page`].
    fn fetch_historical(&self, request: &HistoricalRequest) -> DomainResult<IngestionBatch> {
        let raw_bytes = std::fs::read(&request.source).map_err(|e| {
            DomainError::IoError(format!(
                "failed to read Exness fixture '{}': {e}",
                request.source
            ))
        })?;
        let val: serde_json::Value =
            serde_json::from_slice(&raw_bytes).map_err(|e| DomainError::ParseError {
                source_name: request.source.clone(),
                message: e.to_string(),
            })?;
        let instrument = val
            .get("instrument")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DomainError::ParseError {
                source_name: request.source.clone(),
                message: "missing 'instrument' field".to_string(),
            })?;
        let timeframe = val
            .get("timeframe")
            .and_then(|v| v.as_str())
            .unwrap_or("H1");
        let reg = exness_registration_from_condition(instrument, &val)?;
        let conditions = ExnessBarConditions::from_provider_condition(&reg, &val)?;
        let mut seen = HashSet::new();
        let mut last_ts = None;
        let norm = normalize_and_validate_exness_page(
            &reg,
            &conditions,
            timeframe,
            &request.source,
            &raw_bytes,
            &val,
            request.origin_class,
            request.received_at,
            &mut seen,
            &mut last_ts,
        )?;
        let observations: Vec<Observation> = norm.bars;
        let canonical_digest_sha256 = norm.artifact.sha256_hex.clone();
        let run_id = format!("exness-local-{}", &canonical_digest_sha256[..16]);
        let provenance = ProvenanceRecord {
            run_id: run_id.clone(),
            pipeline_version: EXNESS_PIPELINE_VERSION.to_string(),
            origin_class: request.origin_class,
            started_at: request.received_at,
            artifact_count: 1,
            canonical_digest_sha256: canonical_digest_sha256.clone(),
            explicit_limitations: self.capability.known_limitations.clone(),
        };
        let report = IntegrityReport {
            run_id,
            pipeline_version: EXNESS_PIPELINE_VERSION.to_string(),
            origin_class: request.origin_class,
            artifacts_ingested: 1,
            instruments_total: 1,
            instruments_with_verified_isin: 0,
            instruments_without_isin: 1,
            daily_bars_valid: 0,
            daily_bars_with_open: 0,
            daily_bars_missing_open: 0,
            daily_bars_unverified_zero_trade: 0,
            index_bars_valid: 0,
            corporate_actions_valid: 0,
            corporate_actions_post_ex_revisions: 0,
            trading_state_events_valid: 0,
            quarantine_total: norm.quarantine.len(),
            quarantine_by_reason: std::collections::BTreeMap::new(),
            canonical_digest_sha256,
            explicit_limitations: self.capability.known_limitations.clone(),
            p0a_gate_note: "Exness H1 intraday adapter offline fixture load".to_string(),
        };
        Ok(IngestionBatch {
            provenance,
            artifacts: vec![norm.artifact],
            instruments: vec![reg],
            daily_bars: vec![],
            index_bars: vec![],
            corporate_actions: vec![],
            trading_states: vec![],
            observations,
            quarantine: norm.quarantine,
            report,
        })
    }
}

/// Output of normalizing and validating a single Exness candle API page.
#[derive(Debug, Clone)]
pub struct ExnessPageNormalization {
    pub artifact: RawArtifact,
    pub bars: Vec<Observation>,
    pub quarantine: Vec<QuarantineRecord>,
    pub raw_candles_seen: usize,
    pub valid_candle_pairs: usize,
    pub weekday_gap_count: usize,
    /// Gaps fully explained by the provider's reported session closures.
    pub weekend_or_holiday_gap_count: usize,
    /// Candles whose period had not ended at `received_at`: counted, never stored.
    pub incomplete_bars_skipped: usize,
    /// Latest closed candle time in the page, including quarantined candles.
    pub last_closed_timestamp: Option<DateTime<Utc>>,
    pub last_valid_timestamp: Option<DateTime<Utc>>,
}

fn is_ohlc_valid(o: Decimal, h: Decimal, l: Decimal, c: Decimal) -> bool {
    o > Decimal::ZERO
        && h > Decimal::ZERO
        && l > Decimal::ZERO
        && c > Decimal::ZERO
        && h >= l
        && h >= o
        && h >= c
        && l <= o
        && l <= c
}

fn bar_period_for_timeframe(timeframe: &str) -> DomainResult<(BarPeriod, Duration)> {
    match timeframe {
        "M1" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 1)?,
            Duration::minutes(1),
        )),
        "M5" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 5)?,
            Duration::minutes(5),
        )),
        "M15" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 15)?,
            Duration::minutes(15),
        )),
        "M30" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 30)?,
            Duration::minutes(30),
        )),
        "H1" => Ok((BarPeriod::new(BarPeriodUnit::Hour, 1)?, Duration::hours(1))),
        "H4" => Ok((BarPeriod::new(BarPeriodUnit::Hour, 4)?, Duration::hours(4))),
        other => Err(DomainError::ValidationError(format!(
            "unsupported Exness intraday timeframe '{other}' (expected H1)"
        ))),
    }
}

/// Normalizes and validates one Exness candle API page (with `price_type=both`) into:
/// - one immutable [`RawArtifact`];
/// - two [`BarObservation`] rows (`Bid` and `Ask`) per valid candle;
/// - fail-closed [`QuarantineRecord`] entries for any malformed/invalid/crossed/duplicate/
///   non-monotonic candle;
/// - explicit gap classification (provider closure labeled, anything else `DataQuality::Gap`).
#[allow(clippy::too_many_arguments)]
pub fn normalize_and_validate_exness_page(
    registration: &InstrumentRegistration,
    conditions: &ExnessBarConditions,
    timeframe: &str,
    source_locator: &str,
    raw_bytes: &[u8],
    json: &serde_json::Value,
    origin_class: DataOriginClass,
    received_at: DateTime<Utc>,
    seen_timestamps: &mut HashSet<DateTime<Utc>>,
    last_valid_ts: &mut Option<DateTime<Utc>>,
) -> DomainResult<ExnessPageNormalization> {
    let (period, step_dur) = bar_period_for_timeframe(timeframe)?;
    let sha256_hex = hex::encode(Sha256::digest(raw_bytes));
    let artifact_id = format!("exness-{}-{}", timeframe, &sha256_hex[..24]);

    let artifact = RawArtifact {
        artifact_id: artifact_id.clone(),
        provider: EXNESS_PROVIDER_ID.to_string(),
        source_product: registration.source_product.clone(),
        file_name: source_locator.to_string(),
        file_size_bytes: raw_bytes.len() as u64,
        sha256_hex,
        origin_class,
        schema_version: EXNESS_SCHEMA_VERSION.to_string(),
        received_at,
        limitations: vec![
            "demo_feed_unverified_vs_real".to_string(),
            "research_personal_no_redistribution".to_string(),
        ],
    };

    let Some(arr) = json.get("candles").and_then(|v| v.as_array()) else {
        return Err(DomainError::ParseError {
            source_name: source_locator.to_string(),
            message: "Exness candles response missing 'candles' array".to_string(),
        });
    };

    let sym = registration.listing.symbol.as_str().to_string();
    let mut bars = Vec::with_capacity(arr.len() * 2);
    let mut quarantine = Vec::new();
    let mut valid_pairs = 0usize;
    let mut weekday_gap_count = 0usize;
    let mut weekend_or_holiday_gap_count = 0usize;
    let mut incomplete_bars_skipped = 0usize;
    let mut last_closed_timestamp: Option<DateTime<Utc>> = None;

    let push_q = |quarantine: &mut Vec<QuarantineRecord>,
                  idx: usize,
                  reason: QuarantineReason,
                  detail: String,
                  item: &serde_json::Value| {
        let raw_excerpt: String = item.to_string().chars().take(240).collect();
        quarantine.push(QuarantineRecord {
            source_product: registration.source_product.clone(),
            source_file: source_locator.to_string(),
            record_locator: format!("candles[{idx}]"),
            symbol: Some(sym.clone()),
            severity: QuarantineSeverity::Rejected,
            data_quality: DataQuality::Quarantined,
            reason,
            detail,
            raw_excerpt,
        });
    };

    for (idx, item) in arr.iter().enumerate() {
        let Some(raw_time) = item.get("time").and_then(|v| v.as_str()) else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                "candle missing 'time' string".to_string(),
                item,
            );
            continue;
        };
        let Ok(dt) = DateTime::parse_from_rfc3339(raw_time) else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                format!("unparseable RFC3339 candle time '{raw_time}'"),
                item,
            );
            continue;
        };
        let ts_utc = dt.with_timezone(&Utc);

        // H4 anchoring is not documented by the provider, so larger bars only need a whole hour.
        let grid_seconds = step_dur.num_seconds().min(3_600);
        if ts_utc.timestamp().rem_euclid(grid_seconds) != 0 || ts_utc.timestamp_subsec_nanos() != 0
        {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                format!("candle time {ts_utc} is not aligned to timeframe {timeframe}"),
                item,
            );
            continue;
        }
        let period_end = ts_utc + step_dur;
        // Still running when the page was received: not final, so never stored.
        if period_end > received_at {
            incomplete_bars_skipped += 1;
            continue;
        }
        last_closed_timestamp = last_closed_timestamp.max(Some(ts_utc));

        if seen_timestamps.contains(&ts_utc) {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::DuplicateRecord,
                format!("duplicate candle timestamp {ts_utc}"),
                item,
            );
            continue;
        }
        if let Some(prev) = *last_valid_ts {
            if ts_utc < prev {
                push_q(
                    &mut quarantine,
                    idx,
                    QuarantineReason::NonMonotonicTimestamp,
                    format!("non-monotonic candle timestamp {ts_utc} < previous {prev}"),
                    item,
                );
                continue;
            }
        }

        let (Some(bid_obj), Some(ask_obj)) = (item.get("bid"), item.get("ask")) else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::UnparseableRow,
                "candle missing separate 'bid' and 'ask' objects".to_string(),
                item,
            );
            continue;
        };

        let price = |v: &serde_json::Value| -> Option<Decimal> {
            parse_price_json_to_points(v, conditions.point_digits)
                .map(|points| Decimal::new(points, u32::from(conditions.point_digits)))
        };
        let parse_ohlc = |obj: &serde_json::Value| -> Option<(Decimal, Decimal, Decimal, Decimal)> {
            let o = obj.get("open").or_else(|| obj.get("o")).and_then(price)?;
            let h = obj.get("high").or_else(|| obj.get("h")).and_then(price)?;
            let l = obj.get("low").or_else(|| obj.get("l")).and_then(price)?;
            let c = obj.get("close").or_else(|| obj.get("c")).and_then(price)?;
            Some((o, h, l, c))
        };

        let (Some((bo, bh, bl, bc)), Some((ao, ah, al, ac))) =
            (parse_ohlc(bid_obj), parse_ohlc(ask_obj))
        else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::UnparseableRow,
                format!(
                    "candle bid/ask OHLC missing, non-decimal, or finer than {} digits",
                    conditions.point_digits
                ),
                item,
            );
            continue;
        };

        if bo <= Decimal::ZERO
            || bh <= Decimal::ZERO
            || bl <= Decimal::ZERO
            || bc <= Decimal::ZERO
            || ao <= Decimal::ZERO
            || ah <= Decimal::ZERO
            || al <= Decimal::ZERO
            || ac <= Decimal::ZERO
        {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::NegativeOrZeroPrice,
                format!("non-positive bid/ask OHLC at {ts_utc}"),
                item,
            );
            continue;
        }

        if !is_ohlc_valid(bo, bh, bl, bc) || !is_ohlc_valid(ao, ah, al, ac) {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::OhlcInvariantViolation,
                format!("OHLC invariant violated at {ts_utc}"),
                item,
            );
            continue;
        }

        if ao < bo || ah < bh || al < bl || ac < bc {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::CrossedBidOffer,
                format!(
                    "ask < bid at {ts_utc} (bid_close={bc}, ask_close={ac}, bid_open={bo}, ask_open={ao})"
                ),
                item,
            );
            continue;
        }

        let volume = match item.get("volume") {
            None | Some(serde_json::Value::Null) => None,
            Some(raw) => match parse_decimal_from_json_text(raw) {
                Some(v) if v >= Decimal::ZERO => Some(v),
                _ => {
                    push_q(
                        &mut quarantine,
                        idx,
                        QuarantineReason::UnparseableRow,
                        format!("unreadable or negative volume at {ts_utc}"),
                        item,
                    );
                    continue;
                }
            },
        };

        // Gap check against previous valid timestamp.
        let mut data_quality = DataQuality::Fresh;
        let mut availability_note: Option<String> = None;
        if let Some(prev) = *last_valid_ts {
            let delta = ts_utc - prev;
            if delta > step_dur {
                if let Some(basis) = explain_missing_bars_with_schedule(
                    prev + step_dur,
                    ts_utc,
                    step_dur,
                    conditions.gap_schedule.as_ref(),
                ) {
                    weekend_or_holiday_gap_count += 1;
                    availability_note = Some(if basis.is_empty() {
                        format!("weekend_or_holiday_gap:{}s", delta.num_seconds())
                    } else {
                        format!(
                            "weekend_or_holiday_gap:{}s;basis={basis}",
                            delta.num_seconds()
                        )
                    });
                } else {
                    weekday_gap_count += 1;
                    data_quality = DataQuality::Gap;
                    availability_note = Some(format!("weekday_gap:{}s", delta.num_seconds()));
                }
            }
        }

        let (volume_val, volume_kind_val) = match volume {
            Some(v) => (
                ObservationValue::present(v),
                ObservationValue::present(VolumeKind::Tick),
            ),
            None => (
                ObservationValue::missing("volume absent from Exness candle"),
                ObservationValue::missing("volume absent from Exness candle"),
            ),
        };

        let timestamps = TimestampSet {
            event_time: Some(ts_utc),
            source_published_at: None,
            received_at,
            // A closed bar stays valid information forever; its period is valid_from + `period`.
            available_at: Some(period_end),
            valid_from: Some(ts_utc),
            valid_to: None,
            source_time_raw: Some(raw_time.to_string()),
            recorded_at: None,
        };

        for (basis, (o, h, l, c)) in [
            (BarPriceBasis::Bid, (bo, bh, bl, bc)),
            (BarPriceBasis::Ask, (ao, ah, al, ac)),
        ] {
            let bar_payload = BarObservation {
                period,
                price_basis: ObservationValue::present(basis),
                adjustment_basis: ObservationValue::present(
                    aiges_domain::PriceAdjustmentBasis::RawUnadjusted,
                ),
                open: ObservationValue::present(o),
                high: ObservationValue::present(h),
                low: ObservationValue::present(l),
                close: ObservationValue::present(c),
                volume: volume_val.clone(),
                volume_kind: volume_kind_val.clone(),
                turnover: ObservationValue::missing("turnover not supplied by Exness candles"),
                trade_count: ObservationValue::missing(
                    "trade_count not supplied by Exness candles",
                ),
            };
            bars.push(Observation {
                listing_id: registration.listing.listing_id.clone(),
                kind: ObservationKind::Bar(bar_payload),
                unit: ObservationValue::present(registration.listing.price_currency.clone()),
                timestamps: timestamps.clone(),
                data_quality,
                availability: None,
                availability_note: availability_note.clone(),
                raw_reference: ObservationValue::present(artifact_id.clone()),
            });
        }

        seen_timestamps.insert(ts_utc);
        *last_valid_ts = Some(ts_utc);
        valid_pairs += 1;
    }

    Ok(ExnessPageNormalization {
        artifact,
        bars,
        quarantine,
        raw_candles_seen: arr.len(),
        valid_candle_pairs: valid_pairs,
        weekday_gap_count,
        weekend_or_holiday_gap_count,
        incomplete_bars_skipped,
        last_closed_timestamp,
        last_valid_timestamp: *last_valid_ts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::utc_from_text;
    use rust_decimal_macros::dec;
    use serde_json::json;

    #[test]
    fn capability_declaration_exposes_bid_ask_h1_license_and_demo_flag() {
        let adapter = ExnessMarketDataAdapter::new();
        let cap = adapter.capability();
        assert_eq!(cap.provider, "exness");
        assert_eq!(
            cap.market_classes,
            vec![MarketClass::Forex, MarketClass::Crypto, MarketClass::Equity]
        );
        assert_eq!(
            cap.bar_price_bases,
            vec![BarPriceBasis::Bid, BarPriceBasis::Ask]
        );
        assert_eq!(
            cap.license_storage.license_status,
            "research_personal_no_redistribution"
        );
        assert!(cap
            .known_limitations
            .iter()
            .any(|l| l == "demo_feed_unverified_vs_real"));
        assert!(cap.units.iter().any(|u| u == "volume_kind:tick"));
    }

    fn fx_cond(base: &str, quote: &str, category: &str) -> serde_json::Value {
        json!({
            "category": category,
            "base_currency": base,
            "quote_currency": quote,
            "point_digits": 5,
            "trade_sessions": fx_sessions()
        })
    }

    fn eur_reg() -> InstrumentRegistration {
        exness_registration_from_condition("EURUSD", &fx_cond("EUR", "USD", "Majors")).unwrap()
    }

    #[test]
    fn registration_by_provider_condition_maps_classes_and_rejects_unknown_or_non_iso() {
        // Non-ISO / non-fiat under forex category must be rejected.
        assert!(
            exness_registration_from_condition("BTCUSD", &fx_cond("BTC", "USD", "Majors")).is_err()
        );
        assert!(
            exness_registration_from_condition("ETHUSD", &fx_cond("ETH", "USD", "Majors")).is_err()
        );
        assert!(
            exness_registration_from_condition("XNGUSD", &fx_cond("XNG", "USD", "Majors")).is_err()
        );
        assert!(
            exness_registration_from_condition("XAUUSD", &fx_cond("XAU", "USD", "Exotic")).is_err()
        );
        assert!(
            exness_registration_from_condition("USDCNH", &fx_cond("USD", "CNH", "Exotic")).is_err()
        );
        assert!(
            exness_registration_from_condition("USDUSD", &fx_cond("USD", "USD", "Majors")).is_err()
        );
        // Supranational ISO 4217 X-currencies remain allowed.
        for x_ccy in ["XAF", "XCD", "XOF", "XPF"] {
            let sym = format!("USD{x_ccy}");
            let reg =
                exness_registration_from_condition(&sym, &fx_cond("USD", x_ccy, "Exotic")).unwrap();
            assert_eq!(reg.instrument.market_class, MarketClass::Forex);
            assert_eq!(reg.listing.price_currency.as_str(), x_ccy);
        }

        let eur = eur_reg();
        assert_eq!(eur.instrument.market_class, MarketClass::Forex);
        assert_eq!(eur.source_product, EXNESS_SOURCE_PRODUCT_H1);
        assert_eq!(eur.listing.price_currency.as_str(), "USD");
        assert_eq!(
            eur.instrument.underlying.as_ref().map(|u| u.as_str()),
            Some("EUR/USD")
        );

        let btc = exness_registration_from_condition(
            "BTCUSD",
            &json!({"category": "Crypto", "base_currency": "BTC", "quote_currency": "USD"}),
        )
        .unwrap();
        assert_eq!(btc.instrument.market_class, MarketClass::Crypto);
        assert_eq!(btc.listing.contract_type, ContractType::Cfd);
        assert_eq!(btc.listing.provider_id.as_str(), "exness");
        assert_eq!(btc.listing.venue_id.as_str(), "EXNESS_OTC");
        assert_eq!(btc.source_product, EXNESS_SOURCE_PRODUCT_CRYPTO_H1);
        assert_eq!(btc.listing.price_currency.as_str(), "USD");
        assert_eq!(
            btc.instrument.underlying.as_ref().map(|u| u.as_str()),
            Some("BTC/USD")
        );

        // Misleading symbol suffix must use provider quote_currency, never last 3 chars.
        let btcusdt = exness_registration_from_condition(
            "BTCUSDT",
            &json!({"category": "Crypto", "base_currency": "BTC", "quote_currency": "USDT"}),
        )
        .unwrap();
        assert_eq!(btcusdt.listing.price_currency.as_str(), "USDT");
        assert_eq!(btcusdt.listing.settlement_currency.as_str(), "USDT");
        assert_eq!(
            btcusdt.instrument.underlying.as_ref().map(|u| u.as_str()),
            Some("BTC/USDT")
        );

        let oneinch = exness_registration_from_condition(
            "1INCHEUR",
            &json!({"category": "Crypto", "base_currency": "1INCH", "quote_currency": "EUR"}),
        )
        .unwrap();
        assert_eq!(oneinch.listing.price_currency.as_str(), "EUR");
        assert_eq!(
            oneinch.instrument.underlying.as_ref().map(|u| u.as_str()),
            Some("1INCH/EUR")
        );

        let aapl = exness_registration_from_condition(
            "AAPL",
            &json!({"category": "Stocks", "base_currency": "AAPL", "quote_currency": "USD"}),
        )
        .unwrap();
        assert_eq!(aapl.instrument.market_class, MarketClass::Equity);
        assert_eq!(aapl.listing.price_currency.as_str(), "USD");
        assert_eq!(
            aapl.instrument.underlying.as_ref().map(|u| u.as_str()),
            Some("AAPL/USD")
        );

        assert_eq!(
            exness_registration_from_condition("EURUSD", &fx_cond("EUR", "USD", "Minors"))
                .unwrap()
                .instrument
                .market_class,
            MarketClass::Forex
        );

        // Unknown/unsupported/missing categories fail closed.
        for bad_cat in [
            json!({"category": "Metals", "base_currency": "XAU", "quote_currency": "USD"}),
            json!({"category": "Indices", "base_currency": "US30", "quote_currency": "USD"}),
            json!({"category": "Energies", "base_currency": "USOIL", "quote_currency": "USD"}),
            json!({"base_currency": "EUR", "quote_currency": "USD"}),
            json!({"category": "", "base_currency": "EUR", "quote_currency": "USD"}),
            json!({"category": "Heartbeat", "base_currency": "EUR", "quote_currency": "USD"}),
        ] {
            assert!(exness_registration_from_condition("EURUSD", &bad_cat).is_err());
        }

        // Missing, empty, or non-string currency/category fields fail and name symbol + field.
        for field in ["category", "base_currency", "quote_currency"] {
            let mut missing = fx_cond("EUR", "USD", "Majors");
            missing.as_object_mut().unwrap().remove(field);
            let err = exness_registration_from_condition("EURUSD", &missing)
                .unwrap_err()
                .to_string();
            assert!(err.contains("EURUSD") && err.contains(field), "{err}");

            let mut empty = fx_cond("EUR", "USD", "Majors");
            empty[field] = json!("   ");
            let err = exness_registration_from_condition("EURUSD", &empty)
                .unwrap_err()
                .to_string();
            assert!(err.contains("EURUSD") && err.contains(field), "{err}");

            let mut num = fx_cond("EUR", "USD", "Majors");
            num[field] = json!(123);
            let err = exness_registration_from_condition("EURUSD", &num)
                .unwrap_err()
                .to_string();
            assert!(err.contains("EURUSD") && err.contains(field), "{err}");
        }
    }

    #[test]
    fn decimal_parser_preserves_exact_text_precision_without_f64_loss() {
        // 19 significant digits exceeds IEEE-754 f64 (~15-17 digits) precision!
        let exact = json!("1.0876543210987654321");
        let parsed = parse_decimal_from_json_text(&exact).unwrap();
        assert_eq!(parsed.to_string(), "1.0876543210987654321");
    }

    /// Weekly FX schedule in the shape of `getInstrumentCondition.trade_sessions` (winter time).
    fn fx_sessions() -> serde_json::Value {
        json!([
            {"trade_mode":"trading_disabled","week_start_time":"Sun, 00:00:00","week_end_time":"Sun, 22:04:59"},
            {"trade_mode":"enabled","week_start_time":"Sun, 22:05:00","week_end_time":"Sun, 23:59:59"},
            {"trade_mode":"enabled","week_start_time":"Mon, 00:00:00","week_end_time":"Thu, 23:59:59"},
            {"trade_mode":"enabled","week_start_time":"Fri, 00:00:00","week_end_time":"Fri, 21:57:59"},
            {"trade_mode":"trading_disabled","week_start_time":"Fri, 21:58:00","week_end_time":"Sat, 23:59:59"}
        ])
    }

    fn repo_calendar_config() -> VenueHolidayConfig {
        aiges_domain::load_venue_holidays_config_from_str(include_str!(
            "../../../../../config/venue_calendar.exness_v0_3.toml"
        ))
        .expect("committed venue calendar v0.3 config must load")
    }

    fn conditions(reg: &InstrumentRegistration, digits: u8) -> ExnessBarConditions {
        let cfg = repo_calendar_config();
        let cal =
            HistoricalGapCalendar::from_venue_calendar_config(reg.listing.symbol.as_str(), &cfg);
        ExnessBarConditions::from_provider_condition_with_calendar(
            reg,
            &json!({"point_digits": digits, "trade_sessions": fx_sessions()}),
            Some(&cal),
        )
        .unwrap()
    }

    fn candle(time: &str, bid: &str, ask: &str, volume: &str) -> String {
        format!(
            r#"{{"time":"{time}","bid":{{"open":{bid},"high":{bid},"low":{bid},"close":{bid}}},"ask":{{"open":{ask},"high":{ask},"low":{ask},"close":{ask}}},"volume":{volume}}}"#
        )
    }

    fn normalize(
        reg: &InstrumentRegistration,
        conditions: &ExnessBarConditions,
        received_at: &str,
        candles: &[String],
    ) -> ExnessPageNormalization {
        let raw = format!(r#"{{"candles":[{}]}}"#, candles.join(","));
        normalize_and_validate_exness_page(
            reg,
            conditions,
            "H1",
            "synthetic",
            raw.as_bytes(),
            &serde_json::from_str(&raw).unwrap(),
            DataOriginClass::SyntheticFixture,
            utc_from_text(received_at).unwrap(),
            &mut HashSet::new(),
            &mut None,
        )
        .unwrap()
    }

    fn eur_page(received_at: &str, candles: &[String]) -> ExnessPageNormalization {
        let reg = eur_reg();
        normalize(&reg, &conditions(&reg, 5), received_at, candles)
    }

    fn bar(obs: &Observation) -> &BarObservation {
        match &obs.kind {
            ObservationKind::Bar(b) => b,
            _ => panic!("expected bar"),
        }
    }

    const NOW: &str = "2026-12-20T00:00:00Z";

    /// AUD-P0-DATA-01: provider float noise is recovered to the tick on every price field.
    #[test]
    fn float_noise_snaps_to_point_digits_and_equal_prices_are_not_crossed() {
        let out = eur_page(
            NOW,
            &[
                candle(
                    "2026-12-14T00:00:00Z",
                    "1.1310500000000001",
                    "1.1310600000000001",
                    "1",
                ),
                candle("2026-12-14T01:00:00Z", "1.1310500000000001", "1.13105", "1"),
                candle(
                    "2026-12-14T02:00:00Z",
                    "1.0663200000000002",
                    "1.0663299999999998",
                    "1",
                ),
            ],
        );
        assert!(out.quarantine.is_empty(), "{:?}", out.quarantine);
        let expected = [
            dec!(1.13105),
            dec!(1.13106),
            dec!(1.13105),
            dec!(1.13105),
            dec!(1.06632),
            dec!(1.06633),
        ];
        assert_eq!(out.bars.len(), expected.len());
        for (obs, want) in out.bars.iter().zip(expected) {
            let b = bar(obs);
            for field in [&b.open, &b.high, &b.low, &b.close] {
                assert_eq!(field.as_present().unwrap().to_string(), want.to_string());
            }
        }
    }

    /// AUD-P0-DATA-01: real extra precision is quarantined, never rounded.
    #[test]
    fn real_extra_precision_is_quarantined_and_digits_are_per_instrument() {
        let out = eur_page(
            NOW,
            &[
                candle("2026-12-14T00:00:00Z", "1.131055", "1.13106", "1"),
                candle("2026-12-14T01:00:00Z", "1.13105", "1.1310600001", "1"),
            ],
        );
        assert!(out.bars.is_empty());
        assert_eq!(out.quarantine.len(), 2);
        assert!(out
            .quarantine
            .iter()
            .all(|q| q.reason == QuarantineReason::UnparseableRow));

        let reg =
            exness_registration_from_condition("USDJPY", &fx_cond("USD", "JPY", "Majors")).unwrap();
        let jpy = [candle(
            "2026-12-14T00:00:00Z",
            "155.12345",
            "155.12355",
            "1",
        )];
        assert!(normalize(&reg, &conditions(&reg, 3), NOW, &jpy)
            .bars
            .is_empty());
        assert_eq!(
            normalize(&reg, &conditions(&reg, 5), NOW, &jpy).bars.len(),
            2
        );
    }

    #[test]
    fn provider_condition_without_usable_point_digits_fails_closed() {
        let reg = eur_reg();
        for bad in [
            json!({}),
            json!({"point_digits": null}),
            json!({"point_digits": -1}),
            json!({"point_digits": 261}),
        ] {
            assert!(
                ExnessBarConditions::from_provider_condition(&reg, &bad).is_err(),
                "{bad}"
            );
        }
    }

    /// AUD-P0-DATA-02: a candle is final only once its period has ended at receive time.
    #[test]
    fn running_candle_is_counted_and_skipped_until_exact_period_end() {
        let running = [candle("2026-12-14T10:00:00Z", "1.05", "1.06", "1")];
        for early in ["2026-12-14T10:30:00Z", "2026-12-14T10:59:59.999Z"] {
            let out = eur_page(early, &running);
            assert_eq!((out.bars.len(), out.incomplete_bars_skipped), (0, 1));
            assert!(out.quarantine.is_empty());
            assert_eq!(out.last_closed_timestamp, None);
        }
        let out = eur_page("2026-12-14T11:00:00Z", &running);
        assert_eq!((out.bars.len(), out.incomplete_bars_skipped), (2, 0));
    }

    /// AUD-P0-DATA-05: crypto never closes, even if a schedule claims otherwise.
    #[test]
    fn crypto_gap_on_saturday_or_christmas_is_gap() {
        let reg = exness_registration_from_condition(
            "BTCUSD",
            &json!({"category": "Crypto", "base_currency": "BTC", "quote_currency": "USD"}),
        )
        .unwrap();
        for (a, b) in [
            ("2026-12-19T03:00:00Z", "2026-12-19T15:00:00Z"),
            ("2025-12-25T03:00:00Z", "2025-12-25T05:00:00Z"),
        ] {
            let out = normalize(
                &reg,
                &conditions(&reg, 2),
                NOW,
                &[candle(a, "100", "101", "1"), candle(b, "100", "101", "1")],
            );
            assert_eq!(out.bars[2].data_quality, DataQuality::Gap);
            assert_eq!(
                (out.weekday_gap_count, out.weekend_or_holiday_gap_count),
                (1, 0)
            );
        }
    }

    /// AUD-P0-DATA-05: only a gap fully inside the provider's own closure is explained.
    #[test]
    fn forex_gap_is_explained_only_by_provider_sessions() {
        let quality = |prev: &str, next: &str, cond: &ExnessBarConditions| {
            let reg = eur_reg();
            let page = [
                candle(prev, "1.05", "1.06", "1"),
                candle(next, "1.05", "1.06", "1"),
            ];
            normalize(&reg, cond, NOW, &page).bars[2].data_quality
        };
        let reg = eur_reg();
        let cond = conditions(&reg, 5);
        // Normal weekend in winter, and in summer when the week runs one hour earlier in UTC.
        assert_eq!(
            quality("2026-12-11T21:00:00Z", "2026-12-13T22:00:00Z", &cond),
            DataQuality::Fresh
        );
        assert_eq!(
            quality("2026-07-10T20:00:00Z", "2026-07-12T21:00:00Z", &cond),
            DataQuality::Fresh
        );
        // Weekend plus lost trading time on either side.
        assert_eq!(
            quality("2026-12-09T10:00:00Z", "2026-12-14T00:00:00Z", &cond),
            DataQuality::Gap
        );
        assert_eq!(
            quality("2026-12-11T18:00:00Z", "2026-12-13T22:00:00Z", &cond),
            DataQuality::Gap
        );
        assert_eq!(
            quality("2026-12-11T21:00:00Z", "2026-12-14T01:00:00Z", &cond),
            DataQuality::Gap
        );
        // A single missing bar mid-week, and a holiday the schedule knows nothing about.
        assert_eq!(
            quality("2026-12-15T10:00:00Z", "2026-12-15T12:00:00Z", &cond),
            DataQuality::Gap
        );
        assert_eq!(
            quality("2025-12-24T21:00:00Z", "2025-12-25T23:00:00Z", &cond),
            DataQuality::Gap
        );

        // No schedule, an always-closed schedule, or an unstated mode proves nothing.
        for sessions in [
            serde_json::Value::Null,
            json!([{"trade_mode":"trading_disabled","week_start_time":"Mon, 00:00:00","week_end_time":"Sun, 23:59:59"}]),
            json!([{"week_start_time":"Mon, 00:00:00","week_end_time":"Sun, 23:59:59"}]),
        ] {
            let cond = ExnessBarConditions::from_provider_condition(
                &reg,
                &json!({"point_digits": 5, "trade_sessions": sessions}),
            )
            .unwrap();
            assert_eq!(
                quality("2026-12-11T21:00:00Z", "2026-12-13T22:00:00Z", &cond),
                DataQuality::Gap
            );
        }
    }

    /// AUD-P0-DATA-06: a closed bar is usable at and after its period end, never before.
    #[test]
    fn closed_exness_bar_is_point_in_time_usable_from_period_end() {
        use aiges_domain::PointInTime;
        let out = eur_page(NOW, &[candle("2026-12-14T10:00:00Z", "1.05", "1.06", "1")]);
        let at = |t: &str| {
            out.bars[0]
                .timestamps
                .point_in_time(utc_from_text(t).unwrap())
        };
        assert_eq!(at("2026-12-14T10:59:59Z"), PointInTime::NotYetAvailable);
        assert_eq!(at("2026-12-14T11:00:00Z"), PointInTime::Available);
        assert_eq!(at("2027-06-01T00:00:00Z"), PointInTime::Available);
    }

    /// AUD-P0-DATA-08: absent volume is `Missing`; unreadable or negative volume is quarantined.
    #[test]
    fn unreadable_or_negative_volume_is_quarantined_and_absent_volume_is_missing() {
        let out = eur_page(
            NOW,
            &[
                candle("2026-12-14T10:00:00Z", "1.05", "1.06", "\"abc\""),
                candle("2026-12-14T11:00:00Z", "1.05", "1.06", "-5"),
                candle("2026-12-14T12:00:00Z", "1.05", "1.06", "null"),
                candle("2026-12-14T13:00:00Z", "1.05", "1.06", "0"),
            ],
        );
        assert_eq!(out.quarantine.len(), 2);
        assert_eq!(out.bars.len(), 4);
        assert_eq!(bar(&out.bars[0]).volume.as_present(), None);
        assert_eq!(bar(&out.bars[2]).volume.as_present(), Some(&dec!(0)));
        assert_eq!(
            bar(&out.bars[2]).volume_kind.as_present(),
            Some(&VolumeKind::Tick)
        );
    }

    /// AUD-P0-DATA-09
    #[test]
    fn off_grid_candle_is_quarantined() {
        let out = eur_page(
            NOW,
            &[
                candle("2026-12-14T10:00:00Z", "1.05", "1.06", "1"),
                candle("2026-12-14T10:17:00Z", "1.05", "1.06", "1"),
            ],
        );
        assert_eq!(out.bars.len(), 2);
        assert_eq!(out.quarantine[0].reason, QuarantineReason::InvalidTimestamp);
    }

    /// Mutation gap M2: ask below bid on any single OHLC field is crossed.
    #[test]
    fn crossed_quote_is_detected_on_each_ohlc_field() {
        for field in ["open", "high", "low", "close"] {
            let bid = json!({"open":"1.05020","high":"1.05040","low":"1.05000","close":"1.05020"});
            let mut ask = bid.clone();
            ask[field] = json!(match field {
                "high" => "1.05030",
                "low" => "1.04990",
                _ => "1.05010",
            });
            let c = json!({"time":"2026-12-14T10:00:00Z","bid":bid,"ask":ask,"volume":1});
            let out = eur_page(NOW, &[c.to_string()]);
            assert_eq!(out.quarantine.len(), 1, "{field}");
            assert_eq!(out.quarantine[0].reason, QuarantineReason::CrossedBidOffer);
        }
    }

    /// AUD-P0-DATA-10 (part): metals are not forex, and no listing date is invented.
    #[test]
    fn metals_are_not_forex_and_listing_date_is_unknown() {
        assert!(
            exness_registration_from_condition("XAUUSD", &fx_cond("XAU", "USD", "Majors")).is_err()
        );
        let reg = eur_reg();
        assert_eq!(reg.listing.valid_from, None);
    }

    /// AUD-P0-DATA-10 (part): the adapter loads the crypto class it declares.
    #[test]
    fn adapter_loads_offline_crypto_fixture_by_provider_category() {
        let path =
            std::env::temp_dir().join(format!("aiges_exness_crypto_{}.json", std::process::id()));
        let raw = format!(
            r#"{{"instrument":"BTCUSD","category":"Crypto","base_currency":"BTC","quote_currency":"USD","point_digits":2,"timeframe":"H1","candles":[{}]}}"#,
            candle("2026-12-14T10:00:00Z", "100", "101", "1")
        );
        std::fs::write(&path, raw).unwrap();
        let batch = ExnessMarketDataAdapter::new().fetch_historical(&HistoricalRequest {
            source: path.to_string_lossy().into(),
            origin_class: DataOriginClass::SyntheticFixture,
            received_at: utc_from_text(NOW).unwrap(),
        });
        std::fs::remove_file(&path).unwrap();
        let batch = batch.unwrap();
        assert_eq!(
            batch.instruments[0].instrument.market_class,
            MarketClass::Crypto
        );
        assert_eq!(batch.observations.len(), 2);
    }

    #[test]
    fn normalizer_quarantines_crossed_ohlc_dup_non_monotonic_and_labels_gaps() {
        let reg = eur_reg();
        let page = json!({
            "candles": [
                // 0: valid Friday 21:00 UTC (last bar before the provider's Friday close)
                {
                    "time": "2026-12-11T21:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05060"},
                    "volume": 120
                },
                // 1: duplicate timestamp -> quarantined
                {
                    "time": "2026-12-11T21:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05060"},
                    "volume": 120
                },
                // 2: non-monotonic -> quarantined
                {
                    "time": "2026-12-11T20:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05060"},
                    "volume": 50
                },
                // 3: ask < bid (crossed) -> quarantined
                {
                    "time": "2026-12-11T22:00:00Z",
                    "bid": {"open": "1.05100", "high": "1.05200", "low": "1.05000", "close": "1.05150"},
                    "ask": {"open": "1.05050", "high": "1.05200", "low": "1.05000", "close": "1.05100"},
                    "volume": 80
                },
                // 4: invalid OHLC (high < close) -> quarantined
                {
                    "time": "2026-12-11T23:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05020", "low": "1.04900", "close": "1.05100"},
                    "ask": {"open": "1.05010", "high": "1.05030", "low": "1.04910", "close": "1.05110"},
                    "volume": 80
                },
                // 5: Sunday 22:00 UTC -> kept as-is, weekend gap labeled, FRESH
                {
                    "time": "2026-12-13T22:00:00Z",
                    "bid": {"open": "1.05050", "high": "1.05200", "low": "1.05000", "close": "1.05120"},
                    "ask": {"open": "1.05070", "high": "1.05220", "low": "1.05020", "close": "1.05140"},
                    "volume": 90
                },
                // 6: Monday 02:00 UTC (3h weekday gap from Sun 22:00 -> Mon 02:00) -> DataQuality::Gap
                {
                    "time": "2026-12-14T02:00:00Z",
                    "bid": {"open": "1.05120", "high": "1.05300", "low": "1.05100", "close": "1.05250"},
                    "ask": {"open": "1.05130", "high": "1.05310", "low": "1.05110", "close": "1.05260"},
                    "volume": 200
                }
            ]
        });
        let raw = serde_json::to_vec(&page).unwrap();
        let mut seen = HashSet::new();
        let mut last = None;
        let out = normalize_and_validate_exness_page(
            &reg,
            &conditions(&reg, 5),
            "H1",
            "synthetic-page-1",
            &raw,
            &page,
            DataOriginClass::SyntheticFixture,
            utc_from_text("2026-12-20T00:00:00Z").unwrap(),
            &mut seen,
            &mut last,
        )
        .unwrap();

        assert_eq!(out.valid_candle_pairs, 3);
        assert_eq!(out.bars.len(), 6); // 3 candles * 2 (Bid + Ask)
        assert_eq!(out.quarantine.len(), 4);
        assert_eq!(out.quarantine[0].reason, QuarantineReason::DuplicateRecord);
        assert_eq!(
            out.quarantine[1].reason,
            QuarantineReason::NonMonotonicTimestamp
        );
        assert_eq!(out.quarantine[2].reason, QuarantineReason::CrossedBidOffer);
        assert_eq!(
            out.quarantine[3].reason,
            QuarantineReason::OhlcInvariantViolation
        );
        assert_eq!(out.weekend_or_holiday_gap_count, 1);
        assert_eq!(out.weekday_gap_count, 1);

        // Sunday H1 bar preserved with FRESH quality and weekend label.
        assert_eq!(out.bars[2].data_quality, DataQuality::Fresh);
        assert!(out.bars[2]
            .availability_note
            .as_deref()
            .unwrap_or("")
            .starts_with("weekend_or_holiday_gap:"));
        if let ObservationKind::Bar(ref b) = out.bars[2].kind {
            assert_eq!(b.price_basis.as_present(), Some(&BarPriceBasis::Bid));
            assert_eq!(b.close.as_present(), Some(&dec!(1.05120)));
            assert_eq!(b.turnover.as_present(), None);
        } else {
            panic!("expected Bar observation");
        }

        // Bar after weekday gap marked DataQuality::Gap.
        assert_eq!(out.bars[4].data_quality, DataQuality::Gap);
        assert_eq!(out.bars[5].data_quality, DataQuality::Gap);
    }

    #[test]
    fn historical_gap_calendar_validate_date_range_checks_registration_and_full_coverage() {
        let d = |y, m, day| chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let cfg = repo_calendar_config();
        let eurgbp = HistoricalGapCalendar::from_venue_calendar_config("EURGBP", &cfg);
        let err = eurgbp
            .validate_date_range(d(2026, 12, 11), d(2026, 12, 14))
            .unwrap_err()
            .to_string();
        assert!(err.contains("EURGBP"));
        assert!(err.contains("exness_calendar_v0.3"));
        assert!(err.to_lowercase().contains("not registered"));

        let eurusd = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
        assert!(eurusd
            .validate_date_range(d(2019, 3, 25), d(2026, 12, 14))
            .is_ok());
        assert!(eurusd
            .validate_date_range(d(2023, 12, 25), d(2023, 12, 25))
            .is_ok());
        let err = eurusd
            .validate_date_range(d(2019, 3, 24), d(2019, 3, 26))
            .unwrap_err()
            .to_string();
        assert!(err.contains("EURUSD"));
        assert!(err.contains("exness_calendar_v0.3"));
        assert!(err.contains("2019-03-24"));

        // Contiguous multi-entry passes; 1-day gap between entries fails naming that exact date.
        let mut rw1 = eurusd.regular_weeks[0].clone();
        rw1.valid_from = d(2019, 3, 25);
        rw1.valid_to = Some(d(2022, 12, 31));
        let mut rw2 = rw1.clone();
        rw2.valid_from = d(2023, 1, 1);
        rw2.valid_to = None;
        let contiguous = HistoricalGapCalendar {
            instrument: "EURUSD".into(),
            config_version: "exness_calendar_v0.3".into(),
            regular_weeks: vec![rw2.clone(), rw1.clone()],
            closures: vec![],
            disable_dst_shift: false,
        };
        assert!(contiguous
            .validate_date_range(d(2022, 12, 25), d(2023, 1, 10))
            .is_ok());

        rw2.valid_from = d(2023, 1, 2);
        let gapped = HistoricalGapCalendar {
            regular_weeks: vec![rw1, rw2],
            ..contiguous
        };
        let err = gapped
            .validate_date_range(d(2022, 12, 25), d(2023, 1, 10))
            .unwrap_err()
            .to_string();
        assert!(err.contains("2023-01-01"));
    }
    fn fx_condition_with_contracts() -> serde_json::Value {
        json!({
            "category": "Majors",
            "base_currency": "EUR",
            "quote_currency": "USD",
            "point_digits": 5,
            "contract_size": "100000",
            "volume_min": "0.01",
            "volume_step": "0.01",
            "volume_max": "200",
            "trade_sessions": fx_sessions()
        })
    }

    #[test]
    fn p0a07_profile_extractor_reads_contract_fields_and_fails_closed() {
        let condition = fx_condition_with_contracts();
        let observed = utc_from_text("2026-12-30T02:05:20Z").unwrap();
        let recorded = utc_from_text("2026-12-30T02:06:00Z").unwrap();
        let validity = ProfileValidity {
            valid_from: utc_from_text("2019-01-01T00:00:00Z").unwrap(),
            valid_to: None,
        };
        let profile = exness_profile_from_condition(
            "EURUSD",
            &condition,
            observed,
            recorded,
            validity.clone(),
        )
        .unwrap();
        assert_eq!(profile.listing_id.as_str(), "exness:EXNESS_OTC:EURUSD:SPOT");
        assert_eq!(profile.venue_id.as_str(), "EXNESS_OTC");
        assert_eq!(profile.contract_size, dec!(100000));
        assert_eq!(profile.lot_min, dec!(0.01));
        assert_eq!(profile.lot_step, dec!(0.01));
        assert_eq!(profile.lot_max, Some(dec!(200)));
        assert_eq!(profile.min_notional, None);
        assert_eq!(profile.point_digits, Some(5));
        assert_eq!(profile.tick_tiers[0].tick_size, dec!(0.00001));
        assert_eq!(
            profile.origin_mode,
            ProfileOriginMode::RetrospectiveStaticAssumption
        );
        assert_eq!(profile.calendar_venue_id.as_str(), "EXNESS_FX");
        assert_eq!(profile.base_currency.as_str(), "EUR");
        assert_eq!(profile.quote_currency.as_str(), "USD");

        let mut missing_cs = condition.clone();
        missing_cs.as_object_mut().unwrap().remove("contract_size");
        let err = exness_profile_from_condition(
            "EURUSD",
            &missing_cs,
            observed,
            recorded,
            validity.clone(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("contract_size"), "{err}");
        let mut missing_min = condition.clone();
        missing_min.as_object_mut().unwrap().remove("volume_min");
        assert!(exness_profile_from_condition(
            "EURUSD",
            &missing_min,
            observed,
            recorded,
            validity.clone()
        )
        .is_err());
        let mut zero_cs = condition.clone();
        zero_cs["contract_size"] = json!("0");
        assert!(exness_profile_from_condition(
            "EURUSD",
            &zero_cs,
            observed,
            recorded,
            validity.clone()
        )
        .is_err());
        let mut missing_digits = condition;
        missing_digits
            .as_object_mut()
            .unwrap()
            .remove("point_digits");
        assert!(exness_profile_from_condition(
            "EURUSD",
            &missing_digits,
            observed,
            recorded,
            validity
        )
        .is_err());
    }

    #[test]
    fn p0a07_profile_extractor_keeps_crypto_cfd_contract_size_one() {
        let condition = json!({
            "category": "Crypto",
            "base_currency": "BTC",
            "quote_currency": "USD",
            "point_digits": 2,
            "contract_size": "1",
            "volume_min": "0.01",
            "volume_step": "0.01",
            "volume_max": "200"
        });
        let observed = utc_from_text("2026-12-30T02:05:24Z").unwrap();
        let recorded = utc_from_text("2026-12-30T02:06:00Z").unwrap();
        let validity = ProfileValidity {
            valid_from: utc_from_text("2019-01-01T00:00:00Z").unwrap(),
            valid_to: None,
        };
        let profile =
            exness_profile_from_condition("BTCUSD", &condition, observed, recorded, validity)
                .unwrap();
        assert_eq!(profile.market_class, MarketClass::Crypto);
        assert_eq!(profile.contract_size, dec!(1));
        assert_eq!(profile.profile_version, EXNESS_CRYPTO_PROFILE_VERSION);
        assert_eq!(profile.calendar_venue_id.as_str(), "EXNESS_CRYPTO");
    }
}
