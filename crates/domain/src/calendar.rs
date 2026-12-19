//! Venue trading calendar data model (ARCHITECTURE Bab 10.4, T0-14, G-06).
//!
//! Market Clock computes `Availability` per listing from a venue calendar stored in
//! the database, never from a list of dates hardcoded in code. Each calendar version
//! carries explicit provenance (`source`, `calendar_version`, validity window, and
//! `recorded_at`) so point-in-time decisions only see calendars recorded at or before
//! `decision_time`.
//!
//! The official calendar source per market is `OD-06` (still open). When no calendar
//! covers a venue/date, Market Clock returns `None` availability with status
//! `deferred_no_provider`; it never defaults to `OPEN` (`FR-EVENT-08`).

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::identity::VenueId;
use crate::quality::Availability;

/// One optional trading session for a calendar day (e.g. a local-time open/close pair).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueCalendarSession {
    /// Order of the session within the day (1-based).
    pub sequence: u32,
    /// Local open time (`HH:MM`) in the calendar day's timezone.
    pub open_time_local: String,
    /// Local close time (`HH:MM`) in the calendar day's timezone.
    pub close_time_local: String,
    /// IANA timezone name the local times are expressed in.
    pub timezone: String,
}

/// Availability of one venue on one calendar date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueCalendarDay {
    pub calendar_date: NaiveDate,
    pub availability: Availability,
    /// Optional provenance/explanation note (e.g. `legacy_hardcoded_unverified`).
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
    /// Source identifier (e.g. `legacy_hardcoded_unverified`, later an official provider).
    pub source: String,
    /// Source status label, e.g. `legacy_hardcoded_unverified`.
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
