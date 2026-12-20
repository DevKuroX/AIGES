//! Venue trading calendar data model and pure Market Clock (ARCHITECTURE Bab 10.4, T0-14, F-34).
//!
//! Market Clock computes `Availability` per listing/venue from a venue calendar stored in
//! the database, never from hours or dates hardcoded in code. Each calendar version carries
//! explicit provenance (`source`, `calendar_version`, validity window, and `recorded_at`) so
//! point-in-time decisions only see calendars recorded at or before `decision_time`.
//!
//! When no calendar covers a venue/date, Market Clock returns `None` availability with status
//! `deferred_no_provider`; it never defaults to `OPEN` (`FR-EVENT-08`).

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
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

/// One holiday entry loaded from a versioned owner holiday TOML config (`F-34`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueHolidayEntry {
    pub date: NaiveDate,
    pub name: String,
    pub hours_status: String,
    pub reason: String,
}

/// Versioned, SHA-256-hashed holiday configuration for a venue without provider holiday feeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueHolidayConfig {
    pub version: String,
    pub sha256: String,
    pub venue_id: String,
    pub source: String,
    pub source_url: String,
    pub accessed_utc: String,
    pub holidays: Vec<VenueHolidayEntry>,
}

impl VenueHolidayConfig {
    pub fn holiday_on(&self, date: NaiveDate) -> Option<&VenueHolidayEntry> {
        self.holidays.iter().find(|h| h.date == date)
    }
}

/// Output of Market Clock for one listing or venue at a decision instant (`ARCHITECTURE 10.4`).
///
/// `availability` is `None` whenever the venue calendar is missing for the venue/date
/// (or was not yet recorded at `decision_time`); it is never defaulted to `OPEN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketClockAssessment {
    pub availability: Option<Availability>,
    pub calendar_status: String,
    pub calendar_id: Option<String>,
    pub calendar_version: Option<String>,
    pub calendar_source: Option<String>,
    pub reason: Option<String>,
}

fn deferred_no_provider(reason: String) -> MarketClockAssessment {
    MarketClockAssessment {
        availability: None,
        calendar_status: DEFERRED_NO_PROVIDER.to_string(),
        calendar_id: None,
        calendar_version: None,
        calendar_source: None,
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
/// - Day marked `OPEN` with non-UTC or unparseable sessions → fails closed as `deferred_no_provider`.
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
        if t >= open && t <= close {
            return MarketClockAssessment {
                availability: Some(Availability::Open),
                calendar_status: "open_session".to_string(),
                calendar_id: Some(cal.calendar_id.clone()),
                calendar_version: Some(cal.calendar_version.clone()),
                calendar_source: Some(cal.source.clone()),
                reason: None,
            };
        }
    }

    MarketClockAssessment {
        availability: Some(Availability::Closed),
        calendar_status: "outside_trading_session".to_string(),
        calendar_id: Some(cal.calendar_id.clone()),
        calendar_version: Some(cal.calendar_version.clone()),
        calendar_source: Some(cal.source.clone()),
        reason: Some(format!(
            "{at_utc} outside provider trade_sessions (calendar={} version={} source={})",
            cal.calendar_id, cal.calendar_version, cal.source
        )),
    }
}
