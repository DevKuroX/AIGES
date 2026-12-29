//! Venue trading calendar data model and pure Market Clock (ARCHITECTURE Bab 10.4, T0-14, F-34).
//!
//! Market Clock computes `Availability` per listing/venue from a venue calendar stored in
//! the database, never from hours or dates hardcoded in code. Each calendar version carries
//! explicit provenance (`source`, `calendar_version`, validity window, and `recorded_at`) so
//! point-in-time decisions only see calendars recorded at or before `decision_time`.
//!
//! When no calendar covers a venue/date, Market Clock returns `None` availability with status
//! `deferred_no_provider`; it never defaults to `OPEN` (`FR-EVENT-08`).

use chrono::{DateTime, NaiveDate, NaiveTime, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::identity::{ListingId, VenueId};
use crate::quality::Availability;

/// Status label recorded when no venue calendar covers the venue/date (`FR-EVENT-08`).
pub const DEFERRED_NO_PROVIDER: &str = "deferred_no_provider";

/// Reason label recorded when a date is marked closed by owner holiday config (`F-34`).
pub const HOLIDAY_OWNER_CONFIG_REASON: &str = "holiday_owner_config_unverified";

/// One optional trading session for a calendar day (e.g. a local-time or UTC open/close pair).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueCalendarSession {
    /// Order of the session within the day (1-based).
    pub sequence: u32,
    /// Open time (`HH:MM` or `HH:MM:SS`) in the calendar session's timezone.
    pub open_time_local: String,
    /// Close time (`HH:MM` or `HH:MM:SS`) in the calendar session's timezone.
    pub close_time_local: String,
    /// Timezone name the session times are expressed in (e.g. `"UTC"`).
    pub timezone: String,
}

/// Availability of one venue on one calendar date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueCalendarDay {
    pub calendar_date: NaiveDate,
    pub availability: Availability,
    /// Optional provenance/explanation note (e.g. `holiday_owner_config_unverified`).
    pub note: Option<String>,
    /// Optional trading sessions; empty when the source does not provide sessions.
    pub sessions: Vec<VenueCalendarSession>,
}

/// Versioned venue trading calendar with provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VenueCalendar {
    pub calendar_id: String,
    pub venue_id: VenueId,
    pub calendar_version: String,
    /// Source identifier (e.g. `exness_trade_sessions`, `legacy_hardcoded_unverified`).
    pub source: String,
    /// Source status label (e.g. `provider_reported`, `legacy_hardcoded_unverified`).
    pub source_status: String,
    /// First calendar date covered by this version.
    pub valid_from: NaiveDate,
    /// Last calendar date covered by this version (inclusive).
    pub valid_to: NaiveDate,
    /// Instant this calendar version was recorded in the database (UTC).
    pub recorded_at: DateTime<Utc>,
    pub days: Vec<VenueCalendarDay>,
}

impl VenueCalendar {
    /// True when `date` falls inside this calendar version's declared validity window.
    pub fn covers_date(&self, date: NaiveDate) -> bool {
        self.valid_from <= date && date <= self.valid_to
    }

    /// Day entry for `date`, if this calendar explicitly records that date.
    pub fn day_on(&self, date: NaiveDate) -> Option<&VenueCalendarDay> {
        self.days.iter().find(|day| day.calendar_date == date)
    }
}

/// Kind of scheduled venue closure (`K-25`, P0A-17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VenueClosureKind {
    FullDay,
    EarlyClose,
}

/// One UTC weekly trading session in a `[[regular_week]]` entry (`K-25`, P0A-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegularWeekSession {
    pub weekday: String,
    pub open_utc: String,
    pub close_utc: String,
}

/// Per-instrument regular weekly schedule with provenance and extrapolation boundary (`K-25`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueRegularWeekEntry {
    pub instruments: Vec<String>,
    pub valid_from: NaiveDate,
    pub valid_to: Option<NaiveDate>,
    /// First date backed by direct provider observation; earlier dates are `extrapolated`.
    pub evidence_from: NaiveDate,
    pub source: String,
    pub observed_utc: String,
    pub sessions: Vec<RegularWeekSession>,
}

impl VenueRegularWeekEntry {
    pub fn covers_instrument(&self, instrument: &str) -> bool {
        let norm = instrument.trim().to_ascii_uppercase();
        self.instruments.iter().any(|s| s == &norm)
    }

    pub fn covers_date(&self, date: NaiveDate) -> bool {
        self.valid_from <= date && self.valid_to.is_none_or(|to| date <= to)
    }

    pub fn is_extrapolated(&self, date: NaiveDate) -> bool {
        date < self.evidence_from
    }
}

/// One per-instrument closure (`full_day` or `early_close`) loaded from a versioned venue
/// calendar TOML config (`K-25`, `F-34`, P0A-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueHolidayEntry {
    pub instruments: Vec<String>,
    pub date: NaiveDate,
    pub kind: VenueClosureKind,
    /// UTC close time (`HH:MM:SS`, inclusive of the final second) iff `kind == EarlyClose`.
    pub close_utc: Option<String>,
    pub name: String,
    pub source: String,
    pub observed_utc: String,
    pub status: String,
    pub reason: String,
}

/// Alias emphasizing that v0.3 entries represent full-day or early-close venue closures.
pub type VenueClosureEntry = VenueHolidayEntry;

/// One `[[unverified_date]]` entry: a date that is not a declared closure but whose trading
/// status has not been confirmed by the provider. Callers should surface this as a warning,
/// never silently treat it as a normal day without data (`K-54`, P0A-25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnverifiedDateEntry {
    pub instruments: Vec<String>,
    pub date: NaiveDate,
    pub reason: String,
    pub source: String,
}

impl UnverifiedDateEntry {
    pub fn covers_instrument(&self, instrument: &str) -> bool {
        let norm = instrument.trim().to_ascii_uppercase();
        self.instruments.iter().any(|s| s == &norm)
    }
}

/// Versioned, SHA-256-hashed per-instrument venue calendar configuration (`K-25`, `F-34`, P0A-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueHolidayConfig {
    pub version: String,
    pub sha256: String,
    pub venue_id: String,
    pub source: String,
    pub source_url: String,
    pub accessed_utc: String,
    /// First and last date (inclusive) for which `holidays` (closures) is stated to be complete.
    pub valid_from: NaiveDate,
    pub valid_to: NaiveDate,
    pub regular_weeks: Vec<VenueRegularWeekEntry>,
    pub holidays: Vec<VenueHolidayEntry>,
    /// Dates whose trading status has not been confirmed by the provider.
    /// Not closures — the instrument is assumed to trade normally on these dates.
    /// Consumers may surface a warning. Populated only by v0.4 and later loaders (P0A-25).
    #[serde(default)]
    pub unverified_dates: Vec<UnverifiedDateEntry>,
    /// When `true`, `HistoricalGapCalendar::explain_gap` does not apply ±1 h DST tolerance
    /// because every seasonal window is declared explicitly in `[[regular_week]]` (P0A-25-FIX A2).
    /// v0.3 leaves this `false` (default) to preserve existing gap classification.
    #[serde(default)]
    pub disable_dst_shift: bool,
}

impl VenueHolidayConfig {
    /// Returns the closure (`full_day` or `early_close`) explicitly declared for
    /// `(instrument, date)`. Never matches another instrument or another year (`K-25`).
    pub fn holiday_on(&self, instrument: &str, date: NaiveDate) -> Option<&VenueHolidayEntry> {
        let norm = instrument.trim().to_ascii_uppercase();
        self.holidays
            .iter()
            .find(|h| h.date == date && h.instruments.iter().any(|s| s == &norm))
    }

    /// Returns the `regular_week` entry covering `(instrument, date)`, if any.
    pub fn regular_week_on(
        &self,
        instrument: &str,
        date: NaiveDate,
    ) -> Option<&VenueRegularWeekEntry> {
        self.regular_weeks
            .iter()
            .find(|rw| rw.covers_instrument(instrument) && rw.covers_date(date))
    }

    /// True when `instrument` is explicitly listed in this calendar config (either in
    /// `regular_weeks` or `holidays`).
    pub fn has_instrument(&self, instrument: &str) -> bool {
        let norm = instrument.trim().to_ascii_uppercase();
        self.regular_weeks
            .iter()
            .any(|rw| rw.instruments.iter().any(|s| s == &norm))
            || self
                .holidays
                .iter()
                .any(|h| h.instruments.iter().any(|s| s == &norm))
    }

    /// True when "no closure entry" really means "no scheduled holiday/early close" for `date`.
    /// Outside the window the config states nothing, so callers must not treat the date as an
    /// ordinary trading day.
    pub fn covers_date(&self, date: NaiveDate) -> bool {
        self.valid_from <= date && date <= self.valid_to
    }
}

/// Returns all dates in `[start, end]` that are listed as `[[unverified_date]]` for `instrument`
/// in `config`, sorted ascending. Pure: no I/O, no system clock (P0A-25, K-54).
///
/// A date is included only when it falls inside `config.valid_from..=config.valid_to`,
/// making the result empty-and-safe outside the config window.
pub fn unverified_dates_between(
    config: &VenueHolidayConfig,
    instrument: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> Vec<NaiveDate> {
    if end < start {
        return vec![];
    }
    let norm = instrument.trim().to_ascii_uppercase();
    let mut dates: Vec<NaiveDate> = config
        .unverified_dates
        .iter()
        .filter(|u| {
            u.instruments.iter().any(|s| s == &norm)
                && u.date >= start
                && u.date <= end
                && config.covers_date(u.date)
        })
        .map(|u| u.date)
        .collect();
    dates.sort_unstable();
    dates
}

/// Output of Market Clock for one listing or venue at a decision instant (`ARCHITECTURE 10.4`).
///
/// `availability` is `None` whenever the venue calendar is missing for the venue/date
/// (or was not yet recorded at `decision_time`); it is never defaulted to `OPEN`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketClockAssessment {
    pub availability: Option<Availability>,
    pub calendar_status: String,
    pub calendar_id: Option<String>,
    pub calendar_version: Option<String>,
    pub calendar_source: Option<String>,
    pub calendar_source_status: Option<String>,
    pub reason: Option<String>,
}

fn deferred_no_provider(reason: String) -> MarketClockAssessment {
    MarketClockAssessment {
        availability: None,
        calendar_status: DEFERRED_NO_PROVIDER.to_string(),
        calendar_id: None,
        calendar_version: None,
        calendar_source: None,
        calendar_source_status: None,
        reason: Some(reason),
    }
}

fn select_latest_calendar<'a>(
    venue_id: &VenueId,
    date: NaiveDate,
    at_utc: DateTime<Utc>,
    calendars: &'a [VenueCalendar],
) -> Option<&'a VenueCalendar> {
    let mut applicable: Vec<&VenueCalendar> = calendars
        .iter()
        .filter(|cal| {
            &cal.venue_id == venue_id && cal.covers_date(date) && cal.recorded_at <= at_utc
        })
        .collect();
    if applicable.is_empty() {
        return None;
    }
    applicable.sort_by(|a, b| {
        a.recorded_at
            .cmp(&b.recorded_at)
            .then_with(|| a.calendar_version.cmp(&b.calendar_version))
            .then_with(|| a.calendar_id.cmp(&b.calendar_id))
    });
    applicable.last().copied()
}

fn parse_hms_or_hm(raw: &str) -> Option<NaiveTime> {
    let s = raw.trim();
    NaiveTime::parse_from_str(s, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M"))
        .ok()
}

/// Evaluates whether UTC time `t` falls inside `[open, close + 1s)` (F-42, owner decision 2.4).
/// `close` formatted as `HH:MM:SS` remains OPEN through the entire final second (`.000..=.999`),
/// eliminating CLOSED flickers at day rollover (`23:59:59.500` -> `00:00:00.000`).
pub fn time_in_session_window(t: NaiveTime, open: NaiveTime, close: NaiveTime) -> bool {
    let t_ns = u64::from(t.num_seconds_from_midnight()) * 1_000_000_000 + u64::from(t.nanosecond());
    let open_ns = u64::from(open.num_seconds_from_midnight()) * 1_000_000_000;
    let close_exclusive_ns = (u64::from(close.num_seconds_from_midnight()) + 1) * 1_000_000_000;
    t_ns >= open_ns && t_ns < close_exclusive_ns
}

/// Pure Market Clock (day-level): computes `Availability` for one listing from venue calendar data.
///
/// No system clock and no I/O: `decision_date`, `decision_time`, and the calendar records are
/// all explicit inputs (`ARCHITECTURE 5.4`). When nothing applies, availability stays `None`
/// with status `deferred_no_provider` (`FR-EVENT-08`), never `OPEN`.
pub fn evaluate_market_clock(
    listing_id: &ListingId,
    venue_id: Option<&VenueId>,
    decision_date: NaiveDate,
    decision_time: DateTime<Utc>,
    calendars: &[VenueCalendar],
) -> MarketClockAssessment {
    let Some(venue_id) = venue_id else {
        return deferred_no_provider(format!(
            "listing {listing_id} has no registered venue; venue calendar unavailable for {decision_date} (deferred_no_provider; FR-EVENT-08)"
        ));
    };

    let Some(cal) = select_latest_calendar(venue_id, decision_date, decision_time, calendars)
    else {
        return deferred_no_provider(format!(
            "no venue calendar for venue {venue_id} covering {decision_date} recorded at or before {decision_time} (deferred_no_provider; FR-EVENT-08; OD-06 open)"
        ));
    };

    let Some(day) = cal.day_on(decision_date) else {
        return deferred_no_provider(format!(
            "venue calendar {} (venue {}) has no entry for {decision_date} (deferred_no_provider; FR-EVENT-08)",
            cal.calendar_id, cal.venue_id
        ));
    };

    let availability = day.availability;
    let calendar_status = match availability {
        Availability::Open => "open_trading_day",
        Availability::Closed | Availability::Holiday => "closed_holiday_or_weekend",
        Availability::HaltSuspended | Availability::Maintenance | Availability::Reopening => {
            "closed_venue_state"
        }
    }
    .to_string();
    let reason = if availability == Availability::Open {
        None
    } else if let Some(note) = &day.note {
        Some(format!(
            "{decision_date} venue {} availability is {} ({note}; calendar={} version={} source={})",
            cal.venue_id,
            availability.as_str(),
            cal.calendar_id,
            cal.calendar_version,
            cal.source
        ))
    } else {
        Some(format!(
            "{decision_date} venue {} availability is {} (calendar={} version={} source={})",
            cal.venue_id,
            availability.as_str(),
            cal.calendar_id,
            cal.calendar_version,
            cal.source
        ))
    };

    MarketClockAssessment {
        availability: Some(availability),
        calendar_status,
        calendar_id: Some(cal.calendar_id.clone()),
        calendar_version: Some(cal.calendar_version.clone()),
        calendar_source: Some(cal.source.clone()),
        calendar_source_status: Some(cal.source_status.clone()),
        reason,
    }
}

/// Pure Market Clock (intraday UTC session-level): evaluates `Availability` for `venue_id` at
/// exact UTC instant `at_utc` using the latest versioned `VenueCalendar` recorded at or before
/// `at_utc` (`F-34`, `FR-EVENT-01/07/08`).
///
/// - No calendar covering `(venue_id, date)` at `recorded_at <= at_utc` → `availability = None`
///   (`deferred_no_provider`), never `OPEN`.
/// - Day marked non-open (e.g. `CLOSED`/`HOLIDAY` from holiday config or provider disabled) →
///   returns that non-open availability with the day's note (e.g. `holiday_owner_config_unverified`).
/// - Day marked `OPEN` with UTC sessions → `OPEN` only if `at_utc.time()` falls inside an
///   enabled UTC session `[open_time_local, close_time_local]`, otherwise `CLOSED`.
/// - Day marked `OPEN` where any session is non-UTC, unparseable, or inverted (`open > close`)
///   → fails closed as `deferred_no_provider`, regardless of session order.
pub fn evaluate_market_clock_at(
    venue_id: &VenueId,
    at_utc: DateTime<Utc>,
    calendars: &[VenueCalendar],
) -> MarketClockAssessment {
    let date = at_utc.date_naive();
    let Some(cal) = select_latest_calendar(venue_id, date, at_utc, calendars) else {
        return deferred_no_provider(format!(
            "no venue calendar for venue {venue_id} covering {date} recorded at or before {at_utc} (deferred_no_provider; FR-EVENT-08)"
        ));
    };

    let Some(day) = cal.day_on(date) else {
        return deferred_no_provider(format!(
            "venue calendar {} (venue {}) has no entry for {date} (deferred_no_provider; FR-EVENT-08)",
            cal.calendar_id, cal.venue_id
        ));
    };

    if day.availability != Availability::Open {
        let reason = match &day.note {
            Some(note) => format!(
                "{note} (calendar={} version={} source={})",
                cal.calendar_id, cal.calendar_version, cal.source
            ),
            None => format!(
                "{date} venue {} availability is {} (calendar={} version={} source={})",
                cal.venue_id,
                day.availability.as_str(),
                cal.calendar_id,
                cal.calendar_version,
                cal.source
            ),
        };
        return MarketClockAssessment {
            availability: Some(day.availability),
            calendar_status: "closed_holiday_or_weekend".to_string(),
            calendar_id: Some(cal.calendar_id.clone()),
            calendar_version: Some(cal.calendar_version.clone()),
            calendar_source: Some(cal.source.clone()),
            calendar_source_status: Some(cal.source_status.clone()),
            reason: Some(reason),
        };
    }

    if day.sessions.is_empty() {
        return deferred_no_provider(format!(
            "venue calendar {} (venue {}) day {date} is OPEN without session windows (deferred_no_provider)",
            cal.calendar_id, cal.venue_id
        ));
    }

    let t = at_utc.time();
    let mut in_session = false;
    for s in &day.sessions {
        if !s.timezone.eq_ignore_ascii_case("UTC") {
            return deferred_no_provider(format!(
                "unsupported session timezone '{}' on calendar {} (only UTC is proven)",
                s.timezone, cal.calendar_id
            ));
        }
        let (Some(open), Some(close)) = (
            parse_hms_or_hm(&s.open_time_local),
            parse_hms_or_hm(&s.close_time_local),
        ) else {
            return deferred_no_provider(format!(
                "invalid session time window '{}..{}' on calendar {}",
                s.open_time_local, s.close_time_local, cal.calendar_id
            ));
        };
        if open > close {
            return deferred_no_provider(format!(
                "inverted session time window '{}..{}' on calendar {}",
                s.open_time_local, s.close_time_local, cal.calendar_id
            ));
        }
        in_session |= time_in_session_window(t, open, close);
    }
    if in_session {
        return MarketClockAssessment {
            availability: Some(Availability::Open),
            calendar_status: "open_session".to_string(),
            calendar_id: Some(cal.calendar_id.clone()),
            calendar_version: Some(cal.calendar_version.clone()),
            calendar_source: Some(cal.source.clone()),
            calendar_source_status: Some(cal.source_status.clone()),
            reason: None,
        };
    }

    MarketClockAssessment {
        availability: Some(Availability::Closed),
        calendar_status: "outside_trading_session".to_string(),
        calendar_id: Some(cal.calendar_id.clone()),
        calendar_version: Some(cal.calendar_version.clone()),
        calendar_source: Some(cal.source.clone()),
        calendar_source_status: Some(cal.source_status.clone()),
        reason: Some(format!(
            "{at_utc} outside provider trade_sessions (calendar={} version={} source={})",
            cal.calendar_id, cal.calendar_version, cal.source
        )),
    }
}

/// Per-venue Market Clock inventory entry for A-10 (`FR-EVENT-01/07/08`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueMarketClockEntry {
    pub venue_id: String,
    pub evaluated_at_utc: String,
    pub evaluation_mode: String,
    pub assessment: MarketClockAssessment,
}

/// Evaluates Market Clock for every registered venue at `at_utc` (`A-10`).
///
/// - Every venue is evaluated at the instant `at_utc` by `evaluate_market_clock_at`.
/// - A calendar day without `sessions` (`evaluation_mode = day_level_calendar`, e.g. the IDX
///   legacy day calendar) can prove a closed day but never `OPEN` at an instant.
/// - Venues without any applicable calendar always report `deferred_no_provider` (`availability = None`).
pub fn evaluate_all_registered_venues(
    venues: &[VenueId],
    at_utc: DateTime<Utc>,
    calendars: &[VenueCalendar],
) -> Vec<VenueMarketClockEntry> {
    let date = at_utc.date_naive();
    let ts_text = at_utc.to_rfc3339();
    venues
        .iter()
        .map(|venue_id| {
            let has_intraday_sessions = select_latest_calendar(venue_id, date, at_utc, calendars)
                .and_then(|c| c.day_on(date))
                .map(|d| !d.sessions.is_empty())
                .unwrap_or(false);
            let mode = if has_intraday_sessions {
                "intraday_utc_sessions"
            } else {
                "day_level_calendar"
            };
            VenueMarketClockEntry {
                venue_id: venue_id.as_str().to_string(),
                evaluated_at_utc: ts_text.clone(),
                evaluation_mode: mode.to_string(),
                assessment: evaluate_market_clock_at(venue_id, at_utc, calendars),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provenance::utc_from_text;

    fn sample_fx_calendar(recorded_at: &str) -> VenueCalendar {
        let sun = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let mon = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let fri = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let fri_normal = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        VenueCalendar {
            calendar_id: "cal-exness-eurusd-v1".to_string(),
            venue_id: VenueId::new("EXNESS:EURUSD").unwrap(),
            calendar_version: "v1".to_string(),
            source: "exness_trade_sessions".to_string(),
            source_status: "provider_reported".to_string(),
            valid_from: fri_normal,
            valid_to: fri,
            recorded_at: utc_from_text(recorded_at).unwrap(),
            days: vec![
                VenueCalendarDay {
                    calendar_date: fri_normal,
                    availability: Availability::Open,
                    note: Some("provider_trade_sessions_utc".to_string()),
                    sessions: vec![VenueCalendarSession {
                        sequence: 1,
                        open_time_local: "00:00:00".to_string(),
                        close_time_local: "21:58:59".to_string(),
                        timezone: "UTC".to_string(),
                    }],
                },
                VenueCalendarDay {
                    calendar_date: sun,
                    availability: Availability::Open,
                    note: Some("provider_trade_sessions_utc".to_string()),
                    sessions: vec![VenueCalendarSession {
                        sequence: 1,
                        open_time_local: "22:05:00".to_string(),
                        close_time_local: "23:59:59".to_string(),
                        timezone: "UTC".to_string(),
                    }],
                },
                VenueCalendarDay {
                    calendar_date: mon,
                    availability: Availability::Open,
                    note: Some("provider_trade_sessions_utc".to_string()),
                    sessions: vec![VenueCalendarSession {
                        sequence: 1,
                        open_time_local: "00:00:00".to_string(),
                        close_time_local: "23:59:59".to_string(),
                        timezone: "UTC".to_string(),
                    }],
                },
                VenueCalendarDay {
                    calendar_date: fri,
                    availability: Availability::Closed,
                    note: Some(HOLIDAY_OWNER_CONFIG_REASON.to_string()),
                    sessions: vec![],
                },
            ],
        }
    }

    #[test]
    fn f42_session_boundaries_are_exclusive_at_next_second_without_midnight_flicker() {
        let cal = sample_fx_calendar("2026-12-18T00:00:00Z");
        let venue = VenueId::new("EXNESS:EURUSD").unwrap();
        let cals = vec![cal];

        // Sun 23:59:59.500 -> OPEN (seamless into Mon 00:00:00.000 OPEN)
        let sun_last_half_sec = utc_from_text("2026-12-20T23:59:59.500Z").unwrap();
        assert_eq!(
            evaluate_market_clock_at(&venue, sun_last_half_sec, &cals).availability,
            Some(Availability::Open)
        );
        let mon_midnight = utc_from_text("2026-12-21T00:00:00.000Z").unwrap();
        assert_eq!(
            evaluate_market_clock_at(&venue, mon_midnight, &cals).availability,
            Some(Availability::Open)
        );

        // Sun 22:04:59.500 -> CLOSED (before 22:05:00 open)
        let sun_before_open = utc_from_text("2026-12-20T22:04:59.500Z").unwrap();
        assert_eq!(
            evaluate_market_clock_at(&venue, sun_before_open, &cals).availability,
            Some(Availability::Closed)
        );

        // Fri 21:58:59.500 -> OPEN (within 21:58:59 exclusive +1s bound)
        let fri_last_sec = utc_from_text("2026-12-18T21:58:59.500Z").unwrap();
        assert_eq!(
            evaluate_market_clock_at(&venue, fri_last_sec, &cals).availability,
            Some(Availability::Open)
        );

        // Fri 21:59:00.000 -> CLOSED (exact exclusive boundary)
        let fri_closed = utc_from_text("2026-12-18T21:59:00.000Z").unwrap();
        assert_eq!(
            evaluate_market_clock_at(&venue, fri_closed, &cals).availability,
            Some(Availability::Closed)
        );

        // Holiday from config -> CLOSED with holiday_owner_config_unverified
        let xmas = utc_from_text("2026-12-25T12:00:00Z").unwrap();
        let xmas_eval = evaluate_market_clock_at(&venue, xmas, &cals);
        assert_eq!(xmas_eval.availability, Some(Availability::Closed));
        assert!(xmas_eval
            .reason
            .as_deref()
            .unwrap_or("")
            .contains(HOLIDAY_OWNER_CONFIG_REASON));
    }

    #[test]
    fn a10_venue_without_calendar_is_deferred_and_newer_calendar_activates_at_recorded_at() {
        let fx_venue = VenueId::new("EXNESS:EURUSD").unwrap();
        let uncalibrated = VenueId::new("CRYPTO:BINANCE").unwrap();

        let cal_v1 = sample_fx_calendar("2026-12-18T00:00:00Z");
        let mut cal_v2 = sample_fx_calendar("2026-12-21T10:00:00Z");
        cal_v2.calendar_id = "cal-exness-eurusd-v2".to_string();
        cal_v2.calendar_version = "v2".to_string();
        // v2 closes Monday (e.g. emergency maintenance) starting at recorded_at 10:00Z
        for d in &mut cal_v2.days {
            if d.calendar_date == NaiveDate::from_ymd_opt(2026, 12, 21).unwrap() {
                d.availability = Availability::Closed;
                d.sessions.clear();
            }
        }
        let cals = vec![cal_v1, cal_v2];

        // At 09:59Z (before v2 recorded_at) -> v1 still active (OPEN)
        let before_v2 = utc_from_text("2026-12-21T09:59:00Z").unwrap();
        let res_before = evaluate_market_clock_at(&fx_venue, before_v2, &cals);
        assert_eq!(res_before.availability, Some(Availability::Open));
        assert_eq!(res_before.calendar_version.as_deref(), Some("v1"));

        // At 10:00Z (at v2 recorded_at) -> v2 takes effect (CLOSED)
        let at_v2 = utc_from_text("2026-12-21T10:00:00Z").unwrap();
        let res_at = evaluate_market_clock_at(&fx_venue, at_v2, &cals);
        assert_eq!(res_at.availability, Some(Availability::Closed));
        assert_eq!(res_at.calendar_version.as_deref(), Some("v2"));

        // Inventory across registered venues: uncalibrated venue MUST be deferred_no_provider (never OPEN)
        let inv = evaluate_all_registered_venues(&[fx_venue, uncalibrated], before_v2, &cals);
        assert_eq!(inv.len(), 2);
        assert_eq!(inv[0].assessment.availability, Some(Availability::Open));
        assert_eq!(
            inv[0].assessment.calendar_source_status.as_deref(),
            Some("provider_reported")
        );
        assert_eq!(inv[1].assessment.availability, None);
        assert_eq!(inv[1].assessment.calendar_status, DEFERRED_NO_PROVIDER);
    }

    fn one_day_calendar(sessions: &[(&str, &str, &str)]) -> VenueCalendar {
        let mut cal = sample_fx_calendar("2026-12-18T00:00:00Z");
        let mon = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        for d in cal.days.iter_mut().filter(|d| d.calendar_date == mon) {
            d.sessions = sessions
                .iter()
                .enumerate()
                .map(|(i, (open, close, tz))| VenueCalendarSession {
                    sequence: i as u32 + 1,
                    open_time_local: open.to_string(),
                    close_time_local: close.to_string(),
                    timezone: tz.to_string(),
                })
                .collect();
        }
        cal
    }

    fn monday_10z(sessions: &[(&str, &str, &str)]) -> Option<Availability> {
        let at = utc_from_text("2026-12-21T10:00:00Z").unwrap();
        let venue = VenueId::new("EXNESS:EURUSD").unwrap();
        evaluate_market_clock_at(&venue, at, &[one_day_calendar(sessions)]).availability
    }

    /// AUD-P0-RESEARCH-15 (and mutation M11): one unusable session makes the whole day
    /// unverified, wherever it appears in the list.
    #[test]
    fn any_invalid_session_defers_the_day_regardless_of_order() {
        let good = ("09:00", "12:00", "UTC");
        assert_eq!(monday_10z(&[good]), Some(Availability::Open));
        for bad in [
            ("bad", "12:00", "UTC"),
            ("13:00", "", "UTC"),
            ("22:00", "05:00", "UTC"),
            ("09:00", "12:00", "Asia/Jakarta"),
        ] {
            assert_eq!(monday_10z(&[bad]), None, "{bad:?} alone");
            assert_eq!(monday_10z(&[good, bad]), None, "{bad:?} last");
            assert_eq!(monday_10z(&[bad, good]), None, "{bad:?} first");
        }
    }

    /// AUD-P0-RESEARCH-13: the instant-level inventory never claims OPEN from a day-level
    /// calendar that has no session hours; closed days stay closed.
    #[test]
    fn inventory_does_not_report_open_without_session_hours() {
        let venue = VenueId::new("EXNESS:EURUSD").unwrap();
        let cals = [one_day_calendar(&[])];
        let at = |raw: &str| {
            let t = utc_from_text(raw).unwrap();
            let inv = evaluate_all_registered_venues(std::slice::from_ref(&venue), t, &cals);
            (inv[0].evaluation_mode.clone(), inv[0].assessment.clone())
        };
        let (mode, open_day) = at("2026-12-21T20:00:00Z");
        assert_eq!(mode, "day_level_calendar");
        assert_eq!(open_day.availability, None);
        assert_eq!(open_day.calendar_status, DEFERRED_NO_PROVIDER);
        assert_eq!(
            at("2026-12-25T20:00:00Z").1.availability,
            Some(Availability::Closed)
        );
    }

    /// A venue calendar speaks only for its declared window, both ends inclusive.
    #[test]
    fn venue_calendar_window_is_inclusive_at_both_ends() {
        let cal = one_day_calendar(&[]);
        let day = |s: &str| s.parse::<NaiveDate>().unwrap();
        assert!(cal.covers_date(day("2026-12-18")) && cal.covers_date(day("2026-12-25")));
        assert!(!cal.covers_date(day("2026-12-17")) && !cal.covers_date(day("2026-12-26")));
    }

    /// AUD-P0-RESEARCH-14: every valid venue id (up to 128 characters) can be inventoried.
    #[test]
    fn inventory_accepts_the_longest_valid_venue_id() {
        let venue = VenueId::new(&"V".repeat(128)).unwrap();
        let t = utc_from_text("2026-12-21T20:00:00Z").unwrap();
        let inv = evaluate_all_registered_venues(&[venue], t, &[]);
        assert_eq!(inv[0].assessment.availability, None);
    }
}
