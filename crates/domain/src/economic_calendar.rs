//! Economic calendar and news blackout assessment (`FR-EVENT-01`, `FR-EVENT-07`,
//! `FR-EVENT-08`, `K-43`, `K-57` exploratory, `K-58` butir 6; P0A-06).
//!
//! The economic calendar is a versioned, hash-carrying document stored on disk, like the
//! venue calendar (`K-25`): a schedule change is a new version, older versions stay intact,
//! and the engine does no network access and no migration. Each event carries explicit UTC
//! time or an explicit UTC window, provenance (source URL, optional source publication time,
//! retrieval time), and status (`scheduled`/`rescheduled`/`cancelled`).
//!
//! `assess_economic_blackout` is a pure function over the recorded versions, the policy, the
//! instrument currencies, and an explicit decision instant. It is fail-closed:
//!
//! - no version recorded at or before the decision instant is `Unavailable`, never
//!   "no event";
//! - a decision instant outside the declared source coverage for an instrument currency is
//!   `Expired` or `NotCovered`;
//! - events apply only when their currency is the instrument's base or quote currency
//!   (`BTCUSD` is affected by USD events);
//! - `cancelled` events never lock;
//! - a lockout always carries its causing event(s) and the instant the lockout ends;
//! - coverage gaps are always reported, including on `Clear`.
//!
//! This batch delivers the module only ("Modul saja"); Event Gate integration is P0B-09.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::config::config_sha256;
use crate::error::{DomainError, DomainResult};
use crate::provenance::utc_from_text;

/// Version label of the official economic calendar file (`config/economic_calendar.official_v0_1.toml`).
pub const ECONOMIC_CALENDAR_OFFICIAL_V0_1_VERSION: &str = "economic_calendar_official_v0_1";
/// Default path of the official economic calendar file. The file itself awaits official data.
pub const ECONOMIC_CALENDAR_OFFICIAL_V0_1_PATH: &str =
    "config/economic_calendar.official_v0_1.toml";
/// Version label of the economic event policy file.
pub const ECONOMIC_EVENT_POLICY_V0_1_VERSION: &str = "economic_event_policy_v0_1";
/// Status label of the exploratory P0 policy (`K-57`, `K-58`).
pub const ECONOMIC_EVENT_POLICY_STATUS_EXPLORATORY: &str = "exploratory_k57_k58";
/// Default path of the economic event policy file.
pub const ECONOMIC_EVENT_POLICY_V0_1_PATH: &str = "config/economic_event_policy.v0_1.toml";
/// Version label of the economic event policy v0.2 (`P0A-06-A5`: currencies without a
/// calendar are named explicitly).
pub const ECONOMIC_EVENT_POLICY_V0_2_VERSION: &str = "economic_event_policy_v0_2";
/// Default path of the economic event policy v0.2 file. v0.1 stays unchanged.
pub const ECONOMIC_EVENT_POLICY_V0_2_PATH: &str = "config/economic_event_policy.v0_2.toml";

/// Official registered hosts for K-43 sources (central banks of the eight currencies plus
/// US statistical agencies). Subdomains of `www.` are normalised to the bare host.
pub const OFFICIAL_SOURCE_HOSTS: &[&str] = &[
    "federalreserve.gov",
    "bls.gov",
    "bea.gov",
    "census.gov",
    "whitehouse.gov",
    "ecb.europa.eu",
    "bankofengland.co.uk",
    "boj.or.jp",
    "snb.ch",
    "bankofcanada.ca",
    "rba.gov.au",
    "rbnz.govt.nz",
];

const POLICY_RATE_OFFICIAL_HOSTS: &[&str] = &[
    "federalreserve.gov",
    "ecb.europa.eu",
    "bankofengland.co.uk",
    "boj.or.jp",
    "snb.ch",
    "bankofcanada.ca",
    "rba.gov.au",
    "rbnz.govt.nz",
];

const US_STATS_OFFICIAL_HOSTS: &[&str] = &["bls.gov", "census.gov", "whitehouse.gov"];

/// The one currency each registered official host may cover (`P0A-06-A4`). A central bank
/// covers only its own currency; US statistical agencies cover only USD.
const OFFICIAL_HOST_CURRENCY: &[(&str, &str)] = &[
    ("federalreserve.gov", "USD"),
    ("bls.gov", "USD"),
    ("bea.gov", "USD"),
    ("census.gov", "USD"),
    ("whitehouse.gov", "USD"),
    ("ecb.europa.eu", "EUR"),
    ("bankofengland.co.uk", "GBP"),
    ("boj.or.jp", "JPY"),
    ("snb.ch", "CHF"),
    ("bankofcanada.ca", "CAD"),
    ("rba.gov.au", "AUD"),
    ("rbnz.govt.nz", "NZD"),
];

/// Currency a registered official host is bound to, if the host is registered.
pub fn official_host_currency(host: &str) -> Option<&'static str> {
    let lower = host.trim().to_ascii_lowercase();
    let bare = lower.strip_prefix("www.").unwrap_or(&lower);
    OFFICIAL_HOST_CURRENCY
        .iter()
        .find(|(h, _)| *h == bare)
        .map(|(_, c)| *c)
}

fn host_covers_currency(host: &str, currency: &str) -> bool {
    official_host_currency(host) == Some(currency)
}

/// Registered official hosts allowed to satisfy one coverage category. A required category
/// may be satisfied by any host listed here (`P0A-06-FIX` butir 5).
pub fn official_hosts_for_category(category: EconomicEventCategory) -> &'static [&'static str] {
    match category {
        EconomicEventCategory::PolicyRate => POLICY_RATE_OFFICIAL_HOSTS,
        EconomicEventCategory::Cpi | EconomicEventCategory::EmploymentSituation => {
            US_STATS_OFFICIAL_HOSTS
        }
        _ => OFFICIAL_SOURCE_HOSTS,
    }
}

/// Event impact class (`K-57` exploratory: high locks, medium warns, low is ignored).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EconomicEventImpact {
    Low,
    Medium,
    High,
}

impl EconomicEventImpact {
    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            other => Err(DomainError::ValidationError(format!(
                "unknown economic event impact '{other}'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Event status (`scheduled`, `rescheduled`, `cancelled`). Cancelled events never lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EconomicEventStatus {
    Scheduled,
    Rescheduled,
    Cancelled,
}

impl EconomicEventStatus {
    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "scheduled" => Ok(Self::Scheduled),
            "rescheduled" => Ok(Self::Rescheduled),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(DomainError::ValidationError(format!(
                "unknown economic event status '{other}'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Rescheduled => "rescheduled",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Event category. The impact class is a separate explicit field (`K-57`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EconomicEventCategory {
    PolicyRate,
    Cpi,
    EmploymentSituation,
    Ppi,
    Gdp,
    Pce,
    Minutes,
    Other,
}

impl EconomicEventCategory {
    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "policy_rate" => Ok(Self::PolicyRate),
            "cpi" => Ok(Self::Cpi),
            "employment_situation" => Ok(Self::EmploymentSituation),
            "ppi" => Ok(Self::Ppi),
            "gdp" => Ok(Self::Gdp),
            "pce" => Ok(Self::Pce),
            "minutes" => Ok(Self::Minutes),
            "other" => Ok(Self::Other),
            other => Err(DomainError::ValidationError(format!(
                "unknown economic event category '{other}'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PolicyRate => "policy_rate",
            Self::Cpi => "cpi",
            Self::EmploymentSituation => "employment_situation",
            Self::Ppi => "ppi",
            Self::Gdp => "gdp",
            Self::Pce => "pce",
            Self::Minutes => "minutes",
            Self::Other => "other",
        }
    }
}

/// Scheduled time of an economic event: an exact UTC instant or an explicit UTC window
/// (`K-57`: unknown release time is represented by an explicit window, never guessed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum EconomicEventTime {
    At(DateTime<Utc>),
    Window {
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    },
}

impl EconomicEventTime {
    /// First instant of the scheduled release (window start or exact instant).
    pub fn from_utc(&self) -> DateTime<Utc> {
        match self {
            Self::At(at) => *at,
            Self::Window { start, .. } => *start,
        }
    }

    /// Last instant of the scheduled release (window end or exact instant).
    pub fn to_utc(&self) -> DateTime<Utc> {
        match self {
            Self::At(at) => *at,
            Self::Window { end, .. } => *end,
        }
    }
}

/// One scheduled economic event with full provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomicEvent {
    pub id: String,
    pub title: String,
    pub country: String,
    pub currency: String,
    pub category: EconomicEventCategory,
    pub impact: EconomicEventImpact,
    pub time: EconomicEventTime,
    pub status: EconomicEventStatus,
    pub source_url: String,
    pub source_published_at: Option<DateTime<Utc>>,
    pub retrieved_at: DateTime<Utc>,
}

/// Declared source coverage for one currency and one or more categories (`K-43` sources).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomicCalendarCoverage {
    pub source: String,
    /// Normalised official host (lowercase, without `www.`).
    pub host: String,
    pub currency: String,
    /// Event categories this coverage entry covers (e.g. `policy_rate`, `cpi`).
    pub categories: Vec<EconomicEventCategory>,
    /// First instant covered (inclusive).
    pub covered_from: DateTime<Utc>,
    /// Last instant covered (inclusive).
    pub covered_to: DateTime<Utc>,
}

/// Explicit statement of something the calendar does NOT cover (e.g. non-US CPI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomicCalendarUncovered {
    pub source: String,
    /// Three-letter currency code or `*` for a gap applying to every currency.
    pub currency: String,
    pub reason: String,
}

/// One versioned economic calendar document with content hash and provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomicCalendarVersion {
    pub version: String,
    pub sha256: String,
    pub recorded_at: DateTime<Utc>,
    pub coverage: Vec<EconomicCalendarCoverage>,
    pub uncovered: Vec<EconomicCalendarUncovered>,
    pub events: Vec<EconomicEvent>,
}

/// Versioned blackout policy from a separate config file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomicEventPolicy {
    pub version: String,
    pub status: String,
    pub sha256: String,
    pub blackout_before_minutes: i64,
    pub blackout_after_minutes: i64,
    pub locking_impacts: Vec<EconomicEventImpact>,
    /// Required coverage categories per currency. A currency absent here is `NotCovered`.
    pub required_coverage: BTreeMap<String, Vec<EconomicEventCategory>>,
    /// Instrument currencies that have no economic calendar by policy (`P0A-06-A5`, v0.2:
    /// only `BTC`). Such a currency adds no coverage requirement and no events; the other
    /// currency of the instrument is still assessed. Any currency not listed here and without
    /// `required_coverage` stays `NotCovered`.
    #[serde(default)]
    pub currencies_without_calendar: Vec<String>,
}

impl EconomicEventPolicy {
    pub fn validate(&self) -> DomainResult<()> {
        if self.version.trim().is_empty() || self.status.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "economic event policy requires version and status".to_string(),
            ));
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(DomainError::ValidationError(
                "economic event policy sha256 must be 64 hex characters".to_string(),
            ));
        }
        for (field, minutes) in [
            ("blackout_before_minutes", self.blackout_before_minutes),
            ("blackout_after_minutes", self.blackout_after_minutes),
        ] {
            if minutes <= 0 || minutes > 24 * 60 {
                return Err(DomainError::ValidationError(format!(
                    "economic event policy field '{field}' must be in 1..=1440 minutes, got {minutes}"
                )));
            }
        }
        if self.locking_impacts.is_empty() {
            return Err(DomainError::ValidationError(
                "economic event policy locking_impacts must not be empty".to_string(),
            ));
        }
        let mut seen = BTreeSet::new();
        for impact in &self.locking_impacts {
            if !seen.insert(*impact) {
                return Err(DomainError::ValidationError(format!(
                    "economic event policy locking_impacts contains duplicate '{}'",
                    impact.as_str()
                )));
            }
        }
        if self.required_coverage.is_empty() {
            return Err(DomainError::ValidationError(
                "economic event policy required_coverage must not be empty".to_string(),
            ));
        }
        for (currency, categories) in &self.required_coverage {
            if !valid_currency_code(currency) {
                return Err(DomainError::ValidationError(format!(
                    "economic event policy required_coverage currency '{currency}' must be a three-letter uppercase currency code"
                )));
            }
            if categories.is_empty() {
                return Err(DomainError::ValidationError(format!(
                    "economic event policy required_coverage for currency '{currency}' must list at least one category"
                )));
            }
            let mut seen_categories = Vec::new();
            for category in categories {
                if seen_categories.contains(category) {
                    return Err(DomainError::ValidationError(format!(
                        "economic event policy required_coverage for currency '{currency}' contains duplicate category '{}'",
                        category.as_str()
                    )));
                }
                seen_categories.push(*category);
            }
        }
        let mut seen_without = BTreeSet::new();
        for currency in &self.currencies_without_calendar {
            if !valid_currency_code(currency) {
                return Err(DomainError::ValidationError(format!(
                    "economic event policy currencies_without_calendar entry '{currency}' must be a three-letter uppercase currency code"
                )));
            }
            if !seen_without.insert(currency.as_str()) {
                return Err(DomainError::ValidationError(format!(
                    "economic event policy currencies_without_calendar contains duplicate '{currency}'"
                )));
            }
            if self.required_coverage.contains_key(currency) {
                return Err(DomainError::ValidationError(format!(
                    "economic event policy currency '{currency}' cannot be both in required_coverage and currencies_without_calendar"
                )));
            }
        }
        Ok(())
    }
}

/// Assessment status for one instrument at one decision instant (`FR-EVENT-08`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EconomicBlackoutStatus {
    Clear,
    Warning,
    Lockout,
    Unavailable,
    Expired,
    NotCovered,
}

impl EconomicBlackoutStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clear => "CLEAR",
            Self::Warning => "WARNING",
            Self::Lockout => "LOCKOUT",
            Self::Unavailable => "UNAVAILABLE",
            Self::Expired => "EXPIRED",
            Self::NotCovered => "NOT_COVERED",
        }
    }
}

/// One event that caused a warning or lockout, with its effective blackout window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomicBlackoutEventRef {
    pub event_id: String,
    pub title: String,
    pub currency: String,
    pub impact: EconomicEventImpact,
    pub status: EconomicEventStatus,
    pub scheduled_from_utc: DateTime<Utc>,
    pub scheduled_to_utc: DateTime<Utc>,
    pub blackout_from_utc: DateTime<Utc>,
    pub blackout_to_utc: DateTime<Utc>,
}

/// Result of `assess_economic_blackout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomicBlackoutAssessment {
    pub status: EconomicBlackoutStatus,
    pub calendar_version: Option<String>,
    pub calendar_recorded_at: Option<DateTime<Utc>>,
    pub calendar_sha256: Option<String>,
    /// Events that lock the instrument (empty unless status is `Lockout`).
    pub causing_events: Vec<EconomicBlackoutEventRef>,
    /// Latest end instant of the locking events (always present on `Lockout`).
    pub blackout_ends_at_utc: Option<DateTime<Utc>>,
    /// Medium-impact events that warn the instrument.
    pub warning_events: Vec<EconomicBlackoutEventRef>,
    /// Coverage gaps relevant to this instrument, always reported (also on `Clear`).
    pub coverage_gaps: Vec<EconomicCalendarUncovered>,
    /// Human-readable explanation; always present.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CurrencyCoverage {
    Covered,
    Expired(String),
    NotCovered(String),
}

fn normalize_currency(raw: &str) -> String {
    raw.trim().to_ascii_uppercase()
}

fn valid_currency_code(raw: &str) -> bool {
    let s = raw.trim();
    s.len() == 3 && s.chars().all(|c| c.is_ascii_uppercase())
}

fn normalize_official_host(host: &str) -> Option<String> {
    let lower = host.trim().to_ascii_lowercase();
    let bare = lower.strip_prefix("www.").unwrap_or(&lower).to_string();
    OFFICIAL_SOURCE_HOSTS
        .contains(&bare.as_str())
        .then_some(bare)
}

fn official_host_from_url(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return None;
    }
    normalize_official_host(authority)
}

fn check_currency_coverage(
    version: &EconomicCalendarVersion,
    policy: &EconomicEventPolicy,
    currency: &str,
    window_from: DateTime<Utc>,
    window_to: DateTime<Utc>,
) -> CurrencyCoverage {
    let Some(required_categories) = policy.required_coverage.get(currency) else {
        if policy
            .currencies_without_calendar
            .iter()
            .any(|c| c == currency)
        {
            return CurrencyCoverage::Covered;
        }
        return CurrencyCoverage::NotCovered(format!(
            "no required source coverage declared in policy for currency {currency}"
        ));
    };

    let mut not_covered: Vec<String> = Vec::new();
    let mut expired: Vec<String> = Vec::new();
    for category in required_categories {
        let mut intervals: Vec<(DateTime<Utc>, DateTime<Utc>)> = version
            .coverage
            .iter()
            .filter(|c| {
                normalize_currency(&c.currency) == currency
                    && c.categories.contains(category)
                    && official_hosts_for_category(*category).contains(&c.host.as_str())
                    && host_covers_currency(&c.host, currency)
            })
            .map(|c| (c.covered_from, c.covered_to))
            .collect();
        if intervals.is_empty() {
            not_covered.push(format!(
                "required source category '{}' for currency {currency} has no declared coverage",
                category.as_str()
            ));
            continue;
        }
        intervals.sort();
        let mut merged: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
        for (from, to) in intervals {
            if let Some(last) = merged.last_mut() {
                if from <= last.1 + Duration::seconds(1) {
                    if to > last.1 {
                        last.1 = to;
                    }
                    continue;
                }
            }
            merged.push((from, to));
        }
        if merged
            .iter()
            .any(|(from, to)| *from <= window_from && window_to <= *to)
        {
            continue;
        }
        let max_to = merged
            .iter()
            .map(|(_, to)| *to)
            .max()
            .expect("non-empty coverage intervals");
        if max_to < window_to {
            expired.push(format!(
                "required source category '{}' for currency {currency} coverage ends at {max_to}, before required window end {window_to}",
                category.as_str()
            ));
        } else {
            not_covered.push(format!(
                "required source category '{}' for currency {currency} does not cover [{window_from}, {window_to}]",
                category.as_str()
            ));
        }
    }
    if !not_covered.is_empty() {
        CurrencyCoverage::NotCovered(not_covered.join("; "))
    } else if !expired.is_empty() {
        CurrencyCoverage::Expired(expired.join("; "))
    } else {
        CurrencyCoverage::Covered
    }
}

fn relevant_gaps(
    version: &EconomicCalendarVersion,
    base: &str,
    quote: &str,
) -> Vec<EconomicCalendarUncovered> {
    version
        .uncovered
        .iter()
        .filter(|gap| {
            let c = normalize_currency(&gap.currency);
            c == "*" || c == base || c == quote
        })
        .cloned()
        .collect()
}

/// Pure economic blackout assessment (`P0A-06`, `FR-EVENT-07`, `FR-EVENT-08`).
///
/// - Only calendar versions with `recorded_at <= decision_time` are considered; the latest
///   one (by `recorded_at`, then version, then sha256) is used. No version yields
///   `Unavailable`, never `Clear`.
/// - Both `base_currency` and `quote_currency` must be covered at `decision_time`. A missing
///   coverage declaration yields `NotCovered`; coverage that ended before the decision yields
///   `Expired`.
/// - Events apply only when their currency equals the instrument's base or quote currency.
///   `cancelled` events are ignored. An event blackout window is
///   `[scheduled_from - before, scheduled_to + after]`, inclusive at both ends.
/// - Locking impacts come from the policy (`high` in v0.1); medium-impact events warn; low
///   events are ignored.
/// - `Lockout` always carries the causing event(s) and the latest blackout end instant.
/// - Relevant coverage gaps are always returned, also on `Clear`.
pub fn assess_economic_blackout(
    versions: &[EconomicCalendarVersion],
    policy: &EconomicEventPolicy,
    base_currency: &str,
    quote_currency: &str,
    decision_time: DateTime<Utc>,
) -> EconomicBlackoutAssessment {
    if let Err(err) = policy.validate() {
        return EconomicBlackoutAssessment {
            status: EconomicBlackoutStatus::Unavailable,
            calendar_version: None,
            calendar_recorded_at: None,
            calendar_sha256: None,
            causing_events: vec![],
            blackout_ends_at_utc: None,
            warning_events: vec![],
            coverage_gaps: vec![],
            reason: format!("economic event policy is invalid: {err}"),
        };
    }

    let Some(selected) = versions
        .iter()
        .filter(|v| v.recorded_at <= decision_time)
        .max_by(|a, b| {
            (a.recorded_at, a.version.as_str(), a.sha256.as_str()).cmp(&(
                b.recorded_at,
                b.version.as_str(),
                b.sha256.as_str(),
            ))
        })
    else {
        return EconomicBlackoutAssessment {
            status: EconomicBlackoutStatus::Unavailable,
            calendar_version: None,
            calendar_recorded_at: None,
            calendar_sha256: None,
            causing_events: vec![],
            blackout_ends_at_utc: None,
            warning_events: vec![],
            coverage_gaps: vec![],
            reason: format!(
                "no economic calendar version recorded at or before {decision_time} (Unavailable; FR-EVENT-08)"
            ),
        };
    };

    let base = normalize_currency(base_currency);
    let quote = normalize_currency(quote_currency);
    let gaps = relevant_gaps(selected, &base, &quote);
    // To decide at `decision_time`, the calendar must cover every event time that could
    // affect it: `[decision_time - after, decision_time + before]` (`P0A-06-A2`).
    let window_from = decision_time - Duration::minutes(policy.blackout_after_minutes);
    let window_to = decision_time + Duration::minutes(policy.blackout_before_minutes);

    let mut not_covered: Vec<String> = Vec::new();
    let mut expired: Vec<String> = Vec::new();
    let mut currencies = vec![base.as_str()];
    if quote != base {
        currencies.push(quote.as_str());
    }
    for currency in currencies {
        if !valid_currency_code(currency) {
            not_covered.push(format!("invalid instrument currency '{currency}'"));
            continue;
        }
        match check_currency_coverage(selected, policy, currency, window_from, window_to) {
            CurrencyCoverage::Covered => {}
            CurrencyCoverage::Expired(msg) => expired.push(msg),
            CurrencyCoverage::NotCovered(msg) => not_covered.push(msg),
        }
    }
    if !not_covered.is_empty() {
        return EconomicBlackoutAssessment {
            status: EconomicBlackoutStatus::NotCovered,
            calendar_version: Some(selected.version.clone()),
            calendar_recorded_at: Some(selected.recorded_at),
            calendar_sha256: Some(selected.sha256.clone()),
            causing_events: vec![],
            blackout_ends_at_utc: None,
            warning_events: vec![],
            coverage_gaps: gaps,
            reason: format!(
                "economic calendar {} does not cover {}/{} at {decision_time}: {} (NotCovered; FR-EVENT-08)",
                selected.version,
                base,
                quote,
                not_covered.join("; ")
            ),
        };
    }
    if !expired.is_empty() {
        return EconomicBlackoutAssessment {
            status: EconomicBlackoutStatus::Expired,
            calendar_version: Some(selected.version.clone()),
            calendar_recorded_at: Some(selected.recorded_at),
            calendar_sha256: Some(selected.sha256.clone()),
            causing_events: vec![],
            blackout_ends_at_utc: None,
            warning_events: vec![],
            coverage_gaps: gaps,
            reason: format!(
                "economic calendar {} is expired for {}/{} at {decision_time}: {} (Expired; FR-EVENT-08)",
                selected.version,
                base,
                quote,
                expired.join("; ")
            ),
        };
    }

    let before = Duration::minutes(policy.blackout_before_minutes);
    let after = Duration::minutes(policy.blackout_after_minutes);
    let mut causing_events: Vec<EconomicBlackoutEventRef> = Vec::new();
    let mut warning_events: Vec<EconomicBlackoutEventRef> = Vec::new();
    for event in &selected.events {
        if event.status == EconomicEventStatus::Cancelled {
            continue;
        }
        let event_currency = normalize_currency(&event.currency);
        if event_currency != base && event_currency != quote {
            continue;
        }
        let scheduled_from = event.time.from_utc();
        let scheduled_to = event.time.to_utc();
        let blackout_from = scheduled_from - before;
        let blackout_to = scheduled_to + after;
        if decision_time < blackout_from || decision_time > blackout_to {
            continue;
        }
        let reference = EconomicBlackoutEventRef {
            event_id: event.id.clone(),
            title: event.title.clone(),
            currency: event_currency,
            impact: event.impact,
            status: event.status,
            scheduled_from_utc: scheduled_from,
            scheduled_to_utc: scheduled_to,
            blackout_from_utc: blackout_from,
            blackout_to_utc: blackout_to,
        };
        if policy.locking_impacts.contains(&event.impact) {
            causing_events.push(reference);
        } else if event.impact >= EconomicEventImpact::Medium {
            warning_events.push(reference);
        }
    }
    let order = |a: &EconomicBlackoutEventRef, b: &EconomicBlackoutEventRef| {
        a.blackout_to_utc
            .cmp(&b.blackout_to_utc)
            .then_with(|| a.event_id.cmp(&b.event_id))
    };
    causing_events.sort_by(order);
    warning_events.sort_by(order);

    if !causing_events.is_empty() {
        let ends_at = causing_events
            .iter()
            .map(|e| e.blackout_to_utc)
            .max()
            .expect("non-empty causing events");
        let ids_text = causing_events
            .iter()
            .map(|e| e.event_id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return EconomicBlackoutAssessment {
            status: EconomicBlackoutStatus::Lockout,
            calendar_version: Some(selected.version.clone()),
            calendar_recorded_at: Some(selected.recorded_at),
            calendar_sha256: Some(selected.sha256.clone()),
            causing_events,
            blackout_ends_at_utc: Some(ends_at),
            warning_events,
            coverage_gaps: gaps,
            reason: format!(
                "LOCKOUT for {base}/{quote} at {decision_time}: event(s) {ids_text} lock until {ends_at} (calendar={} recorded_at={})",
                selected.version,
                selected.recorded_at
            ),
        };
    }

    if !warning_events.is_empty() {
        let ids_text = warning_events
            .iter()
            .map(|e| e.event_id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return EconomicBlackoutAssessment {
            status: EconomicBlackoutStatus::Warning,
            calendar_version: Some(selected.version.clone()),
            calendar_recorded_at: Some(selected.recorded_at),
            calendar_sha256: Some(selected.sha256.clone()),
            causing_events: vec![],
            blackout_ends_at_utc: None,
            warning_events,
            coverage_gaps: gaps,
            reason: format!(
                "WARNING for {base}/{quote} at {decision_time}: medium-impact event(s) {ids_text} (calendar={} recorded_at={})",
                selected.version,
                selected.recorded_at
            ),
        };
    }

    EconomicBlackoutAssessment {
        status: EconomicBlackoutStatus::Clear,
        calendar_version: Some(selected.version.clone()),
        calendar_recorded_at: Some(selected.recorded_at),
        calendar_sha256: Some(selected.sha256.clone()),
        causing_events: vec![],
        blackout_ends_at_utc: None,
        warning_events: vec![],
        coverage_gaps: gaps,
        reason: format!(
            "CLEAR for {base}/{quote} at {decision_time}: no relevant scheduled/medium event inside the blackout window (calendar={} recorded_at={}; coverage gaps reported={})",
            selected.version,
            selected.recorded_at,
            selected
                .uncovered
                .iter()
                .filter(|gap| {
                    let c = normalize_currency(&gap.currency);
                    c == "*" || c == base || c == quote
                })
                .count()
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCoverage {
    source: Option<String>,
    host: Option<String>,
    currency: Option<String>,
    categories: Option<Vec<String>>,
    covered_from: Option<String>,
    covered_to: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUncovered {
    source: Option<String>,
    currency: Option<String>,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEvent {
    id: Option<String>,
    title: Option<String>,
    country: Option<String>,
    currency: Option<String>,
    category: Option<String>,
    impact: Option<String>,
    at_utc: Option<String>,
    window_start_utc: Option<String>,
    window_end_utc: Option<String>,
    status: Option<String>,
    source_url: Option<String>,
    source_published_at: Option<String>,
    retrieved_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEconomicCalendar {
    version: Option<String>,
    recorded_at: Option<String>,
    coverage: Option<Vec<RawCoverage>>,
    uncovered: Option<Vec<RawUncovered>>,
    events: Option<Vec<RawEvent>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicy {
    version: Option<String>,
    status: Option<String>,
    blackout_before_minutes: Option<i64>,
    blackout_after_minutes: Option<i64>,
    locking_impacts: Option<Vec<String>>,
    required_coverage: Option<BTreeMap<String, Vec<String>>>,
    currencies_without_calendar: Option<Vec<String>>,
}

fn required<T>(value: Option<T>, field: &str) -> DomainResult<T> {
    value.ok_or_else(|| {
        DomainError::ValidationError(format!("missing required config field '{field}'"))
    })
}

fn read_config_file(path: &Path) -> DomainResult<String> {
    std::fs::read_to_string(path).map_err(|err| {
        DomainError::IoError(format!(
            "failed to read config file '{}': {err}",
            path.display()
        ))
    })
}

fn parse_timestamp(field: &str, raw: &str) -> DomainResult<DateTime<Utc>> {
    utc_from_text(raw).map_err(|err| {
        DomainError::ValidationError(format!(
            "config field '{field}' has invalid UTC timestamp: {err}"
        ))
    })
}

fn non_empty(field: &str, raw: String) -> DomainResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must not be empty"
        )));
    }
    Ok(trimmed.to_string())
}

/// Loads and strictly validates an economic calendar document (`P0A-06` Bab 4.2).
///
/// Rejects unknown fields, timestamps without an explicit offset, duplicate event IDs,
/// events outside their source coverage, and source hosts that are not registered official
/// K-43 hosts. Stores the SHA-256 of the canonical document content.
pub fn load_economic_calendar_from_str(content: &str) -> DomainResult<EconomicCalendarVersion> {
    let raw: RawEconomicCalendar = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid economic calendar TOML: {err}"))
    })?;

    let version = non_empty("version", required(raw.version, "version")?)?;
    let recorded_at = parse_timestamp("recorded_at", &required(raw.recorded_at, "recorded_at")?)?;

    let raw_coverage = required(raw.coverage, "coverage")?;
    if raw_coverage.is_empty() {
        return Err(DomainError::ValidationError(
            "economic calendar requires at least one [[coverage]] entry".to_string(),
        ));
    }
    let mut coverage = Vec::with_capacity(raw_coverage.len());
    for (idx, entry) in raw_coverage.into_iter().enumerate() {
        let field = |name: &str| format!("coverage[{idx}].{name}");
        let source = non_empty(&field("source"), required(entry.source, &field("source"))?)?;
        let raw_host = required(entry.host, &field("host"))?;
        let host = normalize_official_host(&raw_host).ok_or_else(|| {
            DomainError::ValidationError(format!(
                "{}: host '{}' is not a registered official source host",
                field("host"),
                raw_host
            ))
        })?;
        let currency = non_empty(
            &field("currency"),
            required(entry.currency, &field("currency"))?,
        )?;
        if !valid_currency_code(&currency) {
            return Err(DomainError::ValidationError(format!(
                "{}: '{currency}' must be a three-letter uppercase currency code",
                field("currency")
            )));
        }
        if !host_covers_currency(&host, &currency) {
            return Err(DomainError::ValidationError(format!(
                "{}: host '{host}' is bound to currency {} and cannot cover {currency} (P0A-06-A4)",
                field("currency"),
                official_host_currency(&host).unwrap_or("-")
            )));
        }
        let raw_categories = required(entry.categories, &field("categories"))?;
        if raw_categories.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "{}: must list at least one category",
                field("categories")
            )));
        }
        let mut categories: Vec<EconomicEventCategory> = Vec::new();
        for raw_category in raw_categories {
            let category = EconomicEventCategory::parse(&raw_category)?;
            if categories.contains(&category) {
                return Err(DomainError::ValidationError(format!(
                    "{}: duplicate category '{}'",
                    field("categories"),
                    category.as_str()
                )));
            }
            if !official_hosts_for_category(category).contains(&host.as_str()) {
                return Err(DomainError::ValidationError(format!(
                    "{}: host '{}' is not a registered official source for category '{}'",
                    field("categories"),
                    host,
                    category.as_str()
                )));
            }
            categories.push(category);
        }
        let covered_from = parse_timestamp(
            &field("covered_from"),
            &required(entry.covered_from, &field("covered_from"))?,
        )?;
        let covered_to = parse_timestamp(
            &field("covered_to"),
            &required(entry.covered_to, &field("covered_to"))?,
        )?;
        if covered_to <= covered_from {
            return Err(DomainError::ValidationError(format!(
                "{}: covered_to must be after covered_from",
                field("covered_to")
            )));
        }
        coverage.push(EconomicCalendarCoverage {
            source,
            host,
            currency,
            categories,
            covered_from,
            covered_to,
        });
    }

    let mut uncovered = Vec::new();
    for (idx, entry) in raw.uncovered.unwrap_or_default().into_iter().enumerate() {
        let field = |name: &str| format!("uncovered[{idx}].{name}");
        let source = non_empty(&field("source"), required(entry.source, &field("source"))?)?;
        let currency = non_empty(
            &field("currency"),
            required(entry.currency, &field("currency"))?,
        )?;
        if currency != "*" && !valid_currency_code(&currency) {
            return Err(DomainError::ValidationError(format!(
                "{}: '{currency}' must be a three-letter uppercase currency code or '*'",
                field("currency")
            )));
        }
        let reason = non_empty(&field("reason"), required(entry.reason, &field("reason"))?)?;
        uncovered.push(EconomicCalendarUncovered {
            source,
            currency,
            reason,
        });
    }

    let mut events = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for (idx, entry) in raw.events.unwrap_or_default().into_iter().enumerate() {
        let field = |name: &str| format!("events[{idx}].{name}");
        let id = non_empty(&field("id"), required(entry.id, &field("id"))?)?;
        if !seen_ids.insert(id.clone()) {
            return Err(DomainError::ValidationError(format!(
                "{}: duplicate event id '{id}'",
                field("id")
            )));
        }
        let title = non_empty(&field("title"), required(entry.title, &field("title"))?)?;
        let country = non_empty(
            &field("country"),
            required(entry.country, &field("country"))?,
        )?;
        let currency = non_empty(
            &field("currency"),
            required(entry.currency, &field("currency"))?,
        )?;
        if !valid_currency_code(&currency) {
            return Err(DomainError::ValidationError(format!(
                "{}: '{currency}' must be a three-letter uppercase currency code",
                field("currency")
            )));
        }
        let category =
            EconomicEventCategory::parse(&required(entry.category, &field("category"))?)?;
        let impact = EconomicEventImpact::parse(&required(entry.impact, &field("impact"))?)?;
        let status = EconomicEventStatus::parse(&required(entry.status, &field("status"))?)?;

        let at = entry
            .at_utc
            .as_deref()
            .map(|s| parse_timestamp(&field("at_utc"), s))
            .transpose()?;
        let window_start = entry
            .window_start_utc
            .as_deref()
            .map(|s| parse_timestamp(&field("window_start_utc"), s))
            .transpose()?;
        let window_end = entry
            .window_end_utc
            .as_deref()
            .map(|s| parse_timestamp(&field("window_end_utc"), s))
            .transpose()?;
        let time = match (at, window_start, window_end) {
            (Some(at), None, None) => EconomicEventTime::At(at),
            (None, Some(start), Some(end)) => {
                if end <= start {
                    return Err(DomainError::ValidationError(format!(
                        "{}: window_end_utc must be after window_start_utc",
                        field("window_end_utc")
                    )));
                }
                EconomicEventTime::Window { start, end }
            }
            _ => {
                return Err(DomainError::ValidationError(format!(
                    "events[{idx}]: exactly one of at_utc or window_start_utc+window_end_utc is required"
                )));
            }
        };

        let source_url = non_empty(
            &field("source_url"),
            required(entry.source_url, &field("source_url"))?,
        )?;
        let event_host = official_host_from_url(&source_url).ok_or_else(|| {
            DomainError::ValidationError(format!(
                "{}: source_url '{}' is not an https URL on a registered official source host",
                field("source_url"),
                source_url
            ))
        })?;
        let source_published_at = entry
            .source_published_at
            .as_deref()
            .map(|s| parse_timestamp(&field("source_published_at"), s))
            .transpose()?;
        let retrieved_at = parse_timestamp(
            &field("retrieved_at"),
            &required(entry.retrieved_at, &field("retrieved_at"))?,
        )?;
        if let Some(published) = source_published_at {
            if published > retrieved_at {
                return Err(DomainError::ValidationError(format!(
                    "{}: source_published_at must be <= retrieved_at",
                    field("source_published_at")
                )));
            }
        }
        if retrieved_at > recorded_at {
            return Err(DomainError::ValidationError(format!(
                "{}: retrieved_at {} must be <= calendar recorded_at {}",
                field("retrieved_at"),
                retrieved_at,
                recorded_at
            )));
        }

        let start = time.from_utc();
        let end = time.to_utc();
        let covered = coverage.iter().any(|c| {
            c.host == event_host
                && c.currency == currency
                && c.categories.contains(&category)
                && c.covered_from <= start
                && end <= c.covered_to
        });
        if !covered {
            return Err(DomainError::ValidationError(format!(
                "events[{idx}] '{id}': scheduled time {}..{} is outside declared source coverage for host '{}' and currency {}",
                start, end, event_host, currency
            )));
        }

        events.push(EconomicEvent {
            id,
            title,
            country,
            currency,
            category,
            impact,
            time,
            status,
            source_url,
            source_published_at,
            retrieved_at,
        });
    }

    // P0A-06-A3: a coverage claim must be backed by the schedule itself. Every category of
    // every coverage entry needs at least one non-cancelled event of the same host, currency
    // and category inside the entry's coverage period; otherwise "covered" would answer
    // `Clear` without a single known date.
    for (idx, entry) in coverage.iter().enumerate() {
        for category in &entry.categories {
            let backed = events.iter().any(|e| {
                e.status != EconomicEventStatus::Cancelled
                    && e.category == *category
                    && e.currency == entry.currency
                    && official_host_from_url(&e.source_url).as_deref() == Some(entry.host.as_str())
                    && entry.covered_from <= e.time.from_utc()
                    && e.time.to_utc() <= entry.covered_to
            });
            if !backed {
                return Err(DomainError::ValidationError(format!(
                    "coverage[{idx}] ('{}', host '{}', currency {}): category '{}' declares coverage {}..{} but no scheduled event of that category lies inside it (P0A-06-A3)",
                    entry.source,
                    entry.host,
                    entry.currency,
                    category.as_str(),
                    entry.covered_from,
                    entry.covered_to
                )));
            }
        }
    }

    // P0A-06-FIX butir 4: known high-impact events outside the file (e.g. non-US CPI) must be
    // declared in `uncovered` for every non-USD currency that has events in the calendar. USD
    // is exempt because its CPI and Employment Situation are required coverage categories.
    let mut non_usd_event_currencies: BTreeSet<String> = BTreeSet::new();
    for event in &events {
        let currency = normalize_currency(&event.currency);
        if currency != "USD" {
            non_usd_event_currencies.insert(currency);
        }
    }
    for currency in non_usd_event_currencies {
        let declared = uncovered.iter().any(|gap| {
            let gap_currency = normalize_currency(&gap.currency);
            gap_currency == "*" || gap_currency == currency
        });
        if !declared {
            return Err(DomainError::ValidationError(format!(
                "calendar declares events for non-USD currency '{currency}' without an [[uncovered]] entry stating known high-impact gaps (e.g. CPI outside US)"
            )));
        }
    }

    Ok(EconomicCalendarVersion {
        version,
        sha256: config_sha256(content),
        recorded_at,
        coverage,
        uncovered,
        events,
    })
}

/// Loads an economic calendar file from disk.
pub fn load_economic_calendar(path: &Path) -> DomainResult<EconomicCalendarVersion> {
    load_economic_calendar_from_str(&read_config_file(path)?)
}

/// Loads and strictly validates an economic event policy document.
pub fn load_economic_event_policy_from_str(content: &str) -> DomainResult<EconomicEventPolicy> {
    let raw: RawPolicy = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid economic event policy TOML: {err}"))
    })?;
    let version = non_empty("version", required(raw.version, "version")?)?;
    let status = non_empty("status", required(raw.status, "status")?)?;
    let blackout_before_minutes = required(raw.blackout_before_minutes, "blackout_before_minutes")?;
    let blackout_after_minutes = required(raw.blackout_after_minutes, "blackout_after_minutes")?;
    let raw_impacts = required(raw.locking_impacts, "locking_impacts")?;
    let mut locking_impacts = Vec::with_capacity(raw_impacts.len());
    for impact in raw_impacts {
        locking_impacts.push(EconomicEventImpact::parse(&impact)?);
    }
    let raw_required = required(raw.required_coverage, "required_coverage")?;
    let mut required_coverage: BTreeMap<String, Vec<EconomicEventCategory>> = BTreeMap::new();
    for (currency, raw_categories) in raw_required {
        let currency = normalize_currency(&currency);
        if !valid_currency_code(&currency) {
            return Err(DomainError::ValidationError(format!(
                "required_coverage currency '{currency}' must be a three-letter uppercase currency code"
            )));
        }
        if raw_categories.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "required_coverage for currency '{currency}' must list at least one category"
            )));
        }
        let mut categories = Vec::with_capacity(raw_categories.len());
        for raw_category in raw_categories {
            let category = EconomicEventCategory::parse(&raw_category)?;
            if categories.contains(&category) {
                return Err(DomainError::ValidationError(format!(
                    "required_coverage for currency '{currency}' contains duplicate category '{}'",
                    category.as_str()
                )));
            }
            categories.push(category);
        }
        if required_coverage
            .insert(currency.clone(), categories)
            .is_some()
        {
            return Err(DomainError::ValidationError(format!(
                "required_coverage contains duplicate currency '{currency}'"
            )));
        }
    }
    let currencies_without_calendar = raw.currencies_without_calendar.unwrap_or_default();
    let policy = EconomicEventPolicy {
        version,
        status,
        sha256: config_sha256(content),
        blackout_before_minutes,
        blackout_after_minutes,
        locking_impacts,
        required_coverage,
        currencies_without_calendar,
    };
    policy.validate()?;
    Ok(policy)
}

/// Loads an economic event policy file from disk.
pub fn load_economic_event_policy(path: &Path) -> DomainResult<EconomicEventPolicy> {
    load_economic_event_policy_from_str(&read_config_file(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provenance::utc_from_text;

    const POLICY_TOML: &str = include_str!("../../../config/economic_event_policy.v0_1.toml");

    const SYNTHETIC_CALENDAR_TOML: &str = r#"
# SYNTHETIC FIXTURE (labelled; not real official data).
version = "economic_calendar_synthetic_fixture_v0_1"
recorded_at = "2027-01-01T00:00:00Z"

[[coverage]]
source = "ecb_press"
host = "ecb.europa.eu"
currency = "EUR"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"

[[coverage]]
source = "federal_reserve"
host = "federalreserve.gov"
currency = "USD"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"

[[coverage]]
source = "bls_fixture"
host = "bls.gov"
currency = "USD"
categories = ["cpi", "employment_situation"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"

[[coverage]]
source = "boj_press"
host = "boj.or.jp"
currency = "JPY"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"

[[uncovered]]
source = "bls"
currency = "*"
reason = "synthetic fixture: non-US CPI is not covered"

[[events]]
id = "ecb-rate-2027-01-13"
title = "ECB monetary policy decision (synthetic fixture)"
country = "EU"
currency = "EUR"
category = "policy_rate"
impact = "high"
at_utc = "2027-01-13T13:15:00Z"
status = "scheduled"
source_url = "https://www.ecb.europa.eu/press/calendars/html/index.en.html"
source_published_at = "2026-12-20T12:00:00Z"
retrieved_at = "2026-12-31T23:00:00Z"

# P0A-06-A3: every declared coverage category is backed by at least one date. These dates are
# far from every instant probed by the tests below.
[[events]]
id = "fed-rate-2027-10-20"
title = "FOMC decision (synthetic fixture)"
country = "US"
currency = "USD"
category = "policy_rate"
impact = "high"
at_utc = "2027-10-20T18:00:00Z"
status = "scheduled"
source_url = "https://www.federalreserve.gov/monetarypolicy/fomccalendars.htm"
retrieved_at = "2026-12-31T23:00:00Z"

[[events]]
id = "bls-cpi-2027-10-13"
title = "CPI (synthetic fixture)"
country = "US"
currency = "USD"
category = "cpi"
impact = "high"
at_utc = "2027-10-13T12:30:00Z"
status = "scheduled"
source_url = "https://www.bls.gov/schedule/2027/10_sched.htm"
retrieved_at = "2026-12-31T23:00:00Z"

[[events]]
id = "bls-empsit-2027-10-08"
title = "Employment Situation (synthetic fixture)"
country = "US"
currency = "USD"
category = "employment_situation"
impact = "high"
at_utc = "2027-10-08T12:30:00Z"
status = "scheduled"
source_url = "https://www.bls.gov/schedule/2027/10_sched.htm"
retrieved_at = "2026-12-31T23:00:00Z"

[[events]]
id = "boj-rate-2027-10-29"
title = "BoJ decision (synthetic fixture)"
country = "JP"
currency = "JPY"
category = "policy_rate"
impact = "high"
at_utc = "2027-10-29T03:00:00Z"
status = "scheduled"
source_url = "https://www.boj.or.jp/en/mopo/mpmsche_minu/index.htm"
retrieved_at = "2026-12-31T23:00:00Z"
"#;

    fn t(raw: &str) -> DateTime<Utc> {
        utc_from_text(raw).unwrap()
    }

    fn policy() -> EconomicEventPolicy {
        load_economic_event_policy_from_str(POLICY_TOML).unwrap()
    }

    fn synthetic_calendar() -> EconomicCalendarVersion {
        load_economic_calendar_from_str(SYNTHETIC_CALENDAR_TOML).unwrap()
    }

    fn event(
        id: &str,
        currency: &str,
        impact: EconomicEventImpact,
        time: EconomicEventTime,
    ) -> EconomicEvent {
        EconomicEvent {
            id: id.to_string(),
            title: format!("{id} (synthetic fixture)"),
            country: "XX".to_string(),
            currency: currency.to_string(),
            category: EconomicEventCategory::PolicyRate,
            impact,
            time,
            status: EconomicEventStatus::Scheduled,
            source_url: "https://www.federalreserve.gov/feeds".to_string(),
            source_published_at: None,
            retrieved_at: t("2026-12-31T00:00:00Z"),
        }
    }

    fn coverage_entry(
        currency: &str,
        host: &str,
        categories: Vec<EconomicEventCategory>,
        from: &str,
        to: &str,
    ) -> EconomicCalendarCoverage {
        EconomicCalendarCoverage {
            source: "synthetic_fixture".to_string(),
            host: host.to_string(),
            currency: currency.to_string(),
            categories,
            covered_from: t(from),
            covered_to: t(to),
        }
    }

    fn coverage(currency: &str) -> EconomicCalendarCoverage {
        // P0A-06-A4: policy-rate coverage comes from the currency's own central bank.
        let host = POLICY_RATE_OFFICIAL_HOSTS
            .iter()
            .copied()
            .find(|h| official_host_currency(h) == Some(currency))
            .unwrap_or("federalreserve.gov");
        coverage_entry(
            currency,
            host,
            vec![EconomicEventCategory::PolicyRate],
            "2027-01-01T00:00:00Z",
            "2027-12-31T23:59:59Z",
        )
    }

    fn full_coverage(currency: &str) -> Vec<EconomicCalendarCoverage> {
        let mut entries = vec![coverage(currency)];
        if currency == "USD" {
            entries.push(coverage_entry(
                "USD",
                "bls.gov",
                vec![
                    EconomicEventCategory::Cpi,
                    EconomicEventCategory::EmploymentSituation,
                ],
                "2027-01-01T00:00:00Z",
                "2027-12-31T23:59:59Z",
            ));
        }
        entries
    }

    fn version_with(
        version: &str,
        recorded_at: &str,
        currencies: &[&str],
        events: Vec<EconomicEvent>,
    ) -> EconomicCalendarVersion {
        EconomicCalendarVersion {
            version: version.to_string(),
            sha256: "ab".repeat(32),
            recorded_at: t(recorded_at),
            coverage: currencies
                .iter()
                .flat_map(|currency| full_coverage(currency))
                .collect(),
            uncovered: vec![],
            events,
        }
    }

    #[test]
    fn poc_synthetic_eur_event_boundaries_and_deleted_calendar() {
        let cal = synthetic_calendar();
        let policy = policy();

        // One EUR event at 13:15 UTC; EURUSD blackout is 12:45:00..=13:45:00.
        let eurusd = |at: &str| {
            assess_economic_blackout(std::slice::from_ref(&cal), &policy, "EUR", "USD", t(at))
        };
        assert_eq!(
            eurusd("2027-01-13T12:44:59Z").status,
            EconomicBlackoutStatus::Clear
        );
        assert_eq!(
            eurusd("2027-01-13T12:45:00Z").status,
            EconomicBlackoutStatus::Lockout
        );
        assert_eq!(
            eurusd("2027-01-13T13:45:00Z").status,
            EconomicBlackoutStatus::Lockout
        );
        assert_eq!(
            eurusd("2027-01-13T13:45:01Z").status,
            EconomicBlackoutStatus::Clear
        );

        // USDJPY is never affected by a EUR event.
        for at in [
            "2027-01-13T12:44:59Z",
            "2027-01-13T13:15:00Z",
            "2027-01-13T13:45:00Z",
            "2027-01-13T13:45:01Z",
        ] {
            assert_eq!(
                assess_economic_blackout(std::slice::from_ref(&cal), &policy, "USD", "JPY", t(at))
                    .status,
                EconomicBlackoutStatus::Clear,
                "USDJPY at {at}"
            );
        }

        // Deleted/missing calendar file: loading fails and no version means Unavailable.
        let missing =
            load_economic_calendar(Path::new("definitely-missing-economic-calendar.toml"));
        assert!(missing.is_err());
        let unavailable =
            assess_economic_blackout(&[], &policy, "EUR", "USD", t("2027-01-13T13:15:00Z"));
        assert_eq!(unavailable.status, EconomicBlackoutStatus::Unavailable);
        assert!(!unavailable.reason.is_empty());
    }

    #[test]
    fn criterion_1_hourly_window_and_dst_boundaries_are_inclusive_at_one_second() {
        let policy = policy();

        // Hourly event: 13:15 UTC, 30-minute blackout before and after.
        let hourly = version_with(
            "v-hourly",
            "2027-01-01T00:00:00Z",
            &["EUR", "USD"],
            vec![event(
                "hourly",
                "EUR",
                EconomicEventImpact::High,
                EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
            )],
        );
        for (at, expected) in [
            ("2027-01-13T12:44:59Z", EconomicBlackoutStatus::Clear),
            ("2027-01-13T12:45:00Z", EconomicBlackoutStatus::Lockout),
            ("2027-01-13T13:15:00Z", EconomicBlackoutStatus::Lockout),
            ("2027-01-13T13:45:00Z", EconomicBlackoutStatus::Lockout),
            ("2027-01-13T13:45:01Z", EconomicBlackoutStatus::Clear),
        ] {
            assert_eq!(
                assess_economic_blackout(
                    std::slice::from_ref(&hourly),
                    &policy,
                    "EUR",
                    "USD",
                    t(at)
                )
                .status,
                expected,
                "hourly boundary at {at}"
            );
        }

        // Window event (unknown release time): 15:00..15:30 UTC, blackout 14:30..16:00.
        let windowed = version_with(
            "v-window",
            "2027-01-01T00:00:00Z",
            &["JPY", "USD"],
            vec![event(
                "windowed",
                "JPY",
                EconomicEventImpact::High,
                EconomicEventTime::Window {
                    start: t("2027-01-28T15:00:00Z"),
                    end: t("2027-01-28T15:30:00Z"),
                },
            )],
        );
        for (at, expected) in [
            ("2027-01-28T14:29:59Z", EconomicBlackoutStatus::Clear),
            ("2027-01-28T14:30:00Z", EconomicBlackoutStatus::Lockout),
            ("2027-01-28T15:00:00Z", EconomicBlackoutStatus::Lockout),
            ("2027-01-28T15:30:00Z", EconomicBlackoutStatus::Lockout),
            ("2027-01-28T16:00:00Z", EconomicBlackoutStatus::Lockout),
            ("2027-01-28T16:00:01Z", EconomicBlackoutStatus::Clear),
        ] {
            assert_eq!(
                assess_economic_blackout(
                    std::slice::from_ref(&windowed),
                    &policy,
                    "USD",
                    "JPY",
                    t(at)
                )
                .status,
                expected,
                "window boundary at {at}"
            );
        }

        // DST transitions (UTC instants of the local clock change):
        // New York: 2027-03-14 02:00 EST -> 07:00Z (spring forward);
        //           2027-11-07 02:00 EDT -> 06:00Z (fall back).
        // London:   2027-03-28 01:00 GMT -> 01:00Z; 2027-10-31 02:00 BST -> 01:00Z.
        // Sydney:   2027-04-04 03:00 AEDT -> 2027-04-03T16:00Z;
        //           2027-10-03 02:00 AEST -> 2027-10-02T16:00Z.
        let transitions = [
            ("new_york_spring_forward", "USD", "2027-03-14T07:00:00Z"),
            ("new_york_fall_back", "USD", "2027-11-07T06:00:00Z"),
            ("london_spring_forward", "GBP", "2027-03-28T01:00:00Z"),
            ("london_fall_back", "GBP", "2027-10-31T01:00:00Z"),
            ("sydney_fall_back", "AUD", "2027-04-03T16:00:00Z"),
            ("sydney_spring_forward", "AUD", "2027-10-02T16:00:00Z"),
        ];
        for (id, currency, instant) in transitions {
            let transition = t(instant);
            let version = version_with(
                &format!("v-{id}"),
                "2027-01-01T00:00:00Z",
                &[currency, "USD"],
                vec![event(
                    id,
                    currency,
                    EconomicEventImpact::High,
                    EconomicEventTime::At(transition),
                )],
            );
            let before = (transition - Duration::seconds(30 * 60 + 1)).to_rfc3339();
            let start = (transition - Duration::minutes(30)).to_rfc3339();
            let end = (transition + Duration::minutes(30)).to_rfc3339();
            let after = (transition + Duration::seconds(30 * 60 + 1)).to_rfc3339();
            for (at, expected) in [
                (before.as_str(), EconomicBlackoutStatus::Clear),
                (start.as_str(), EconomicBlackoutStatus::Lockout),
                (end.as_str(), EconomicBlackoutStatus::Lockout),
                (after.as_str(), EconomicBlackoutStatus::Clear),
            ] {
                assert_eq!(
                    assess_economic_blackout(
                        std::slice::from_ref(&version),
                        &policy,
                        currency,
                        "USD",
                        t(at)
                    )
                    .status,
                    expected,
                    "{id} boundary at {at}"
                );
            }
        }
    }

    #[test]
    fn criterion_2_missing_corrupt_expired_and_uncovered_have_distinct_statuses() {
        let policy = policy();
        let at = t("2027-06-15T12:00:00Z");

        // Missing: no version at or before decision_time.
        let missing = assess_economic_blackout(&[], &policy, "EUR", "USD", at);
        assert_eq!(missing.status, EconomicBlackoutStatus::Unavailable);
        assert!(missing.reason.contains("Unavailable"));

        // Corrupt calendar is rejected by the strict loader.
        let corrupts = vec![
            "this is not toml = = =".to_string(),
            "version = \"x\"\nrecorded_at = \"2027-01-01T00:00:00Z\"\nunknown = \"x\"\n"
                .to_string(),
            SYNTHETIC_CALENDAR_TOML.replace(
                "at_utc = \"2027-01-13T13:15:00Z\"",
                "at_utc = \"2027-01-13T13:15:00\"",
            ),
        ];
        for corrupt in corrupts {
            assert!(
                load_economic_calendar_from_str(&corrupt).is_err(),
                "corrupt calendar must be rejected: {corrupt}"
            );
        }

        // Expired: version recorded before decision, coverage ended before decision.
        let expired_version = EconomicCalendarVersion {
            version: "v-expired".to_string(),
            sha256: "cd".repeat(32),
            recorded_at: t("2026-01-01T00:00:00Z"),
            coverage: vec![
                coverage_entry(
                    "EUR",
                    "ecb.europa.eu",
                    vec![EconomicEventCategory::PolicyRate],
                    "2026-01-01T00:00:00Z",
                    "2026-12-31T23:59:59Z",
                ),
                coverage_entry(
                    "USD",
                    "federalreserve.gov",
                    vec![EconomicEventCategory::PolicyRate],
                    "2026-01-01T00:00:00Z",
                    "2026-12-31T23:59:59Z",
                ),
                coverage_entry(
                    "USD",
                    "bls.gov",
                    vec![
                        EconomicEventCategory::Cpi,
                        EconomicEventCategory::EmploymentSituation,
                    ],
                    "2026-01-01T00:00:00Z",
                    "2026-12-31T23:59:59Z",
                ),
            ],
            uncovered: vec![],
            events: vec![],
        };
        let expired = assess_economic_blackout(&[expired_version], &policy, "EUR", "USD", at);
        assert_eq!(expired.status, EconomicBlackoutStatus::Expired);
        assert!(expired.reason.contains("Expired"));

        // NotCovered: calendar lacks coverage for an instrument currency (GBP).
        let usd_only = version_with("v-usd-only", "2027-01-01T00:00:00Z", &["USD"], vec![]);
        let not_covered = assess_economic_blackout(&[usd_only], &policy, "GBP", "USD", at);
        assert_eq!(not_covered.status, EconomicBlackoutStatus::NotCovered);
        assert!(not_covered.reason.contains("GBP"));

        // Clear still carries a reason and relevant coverage gaps.
        let with_gap = EconomicCalendarVersion {
            version: "v-gap".to_string(),
            sha256: "ef".repeat(32),
            recorded_at: t("2027-01-01T00:00:00Z"),
            coverage: [full_coverage("EUR"), full_coverage("USD")].concat(),
            uncovered: vec![EconomicCalendarUncovered {
                source: "bls".to_string(),
                currency: "EUR".to_string(),
                reason: "CPI non-US is not covered".to_string(),
            }],
            events: vec![],
        };
        let clear = assess_economic_blackout(&[with_gap], &policy, "EUR", "USD", at);
        assert_eq!(clear.status, EconomicBlackoutStatus::Clear);
        assert!(!clear.reason.is_empty());
        assert_eq!(clear.coverage_gaps.len(), 1);
        assert!(clear.coverage_gaps[0].reason.contains("CPI non-US"));
    }

    #[test]
    fn criterion_3_relevance_uses_base_and_quote_including_btcusd() {
        let mut policy = policy();
        // BTC is not a fiat currency with a central bank and no host can cover it
        // (P0A-06-A4). As in policy v0.2 (P0A-06-A5), the test policy names BTC as a currency
        // without a calendar so the USD-event relevance can be observed.
        policy.currencies_without_calendar.push("BTC".to_string());
        let usd_event = version_with(
            "v-usd-event",
            "2027-01-01T00:00:00Z",
            &["USD", "EUR", "JPY"],
            vec![event(
                "usd-cpi",
                "USD",
                EconomicEventImpact::High,
                EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
            )],
        );
        let at = t("2027-01-13T13:15:00Z");

        // BTCUSD is affected by a USD event (USD is quote).
        assert_eq!(
            assess_economic_blackout(std::slice::from_ref(&usd_event), &policy, "BTC", "USD", at)
                .status,
            EconomicBlackoutStatus::Lockout
        );
        // EURUSD is affected by a USD event (USD is quote).
        assert_eq!(
            assess_economic_blackout(std::slice::from_ref(&usd_event), &policy, "EUR", "USD", at)
                .status,
            EconomicBlackoutStatus::Lockout
        );
        // EURJPY has neither base nor quote USD -> Clear.
        assert_eq!(
            assess_economic_blackout(&[usd_event], &policy, "EUR", "JPY", at).status,
            EconomicBlackoutStatus::Clear
        );

        // A EUR event must not lock USDJPY (mutation M4).
        let eur_event = version_with(
            "v-eur-event",
            "2027-01-01T00:00:00Z",
            &["EUR", "USD", "JPY"],
            vec![event(
                "eur-rate",
                "EUR",
                EconomicEventImpact::High,
                EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
            )],
        );
        assert_eq!(
            assess_economic_blackout(std::slice::from_ref(&eur_event), &policy, "USD", "JPY", at)
                .status,
            EconomicBlackoutStatus::Clear
        );
        assert_eq!(
            assess_economic_blackout(&[eur_event], &policy, "EUR", "USD", at).status,
            EconomicBlackoutStatus::Lockout
        );
    }

    #[test]
    fn criterion_4_adding_version_recorded_after_decision_does_not_change_answer() {
        let policy = policy();
        let mut state: u64 = 0x5EED_2027;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };
        let impacts = [
            EconomicEventImpact::Low,
            EconomicEventImpact::Medium,
            EconomicEventImpact::High,
        ];
        let currencies = ["EUR", "USD", "JPY", "GBP"];
        for case in 0..240u32 {
            let decision = t("2027-06-15T12:00:00Z") + Duration::minutes((next() % 240) as i64);
            let event_offset = (next() % 300) as i64 - 150;
            let event_time = decision + Duration::minutes(event_offset);
            let impact = impacts[(next() % 3) as usize];
            let currency = currencies[(next() % 4) as usize];
            let recorded_at = decision - Duration::minutes(1 + (next() % 1000) as i64);
            let base = version_with(
                "v1",
                &recorded_at.to_rfc3339(),
                &["EUR", "USD", "JPY", "GBP"],
                vec![event(
                    "e1",
                    currency,
                    impact,
                    EconomicEventTime::At(event_time),
                )],
            );
            let before = assess_economic_blackout(
                std::slice::from_ref(&base),
                &policy,
                "EUR",
                "USD",
                decision,
            );

            // Add a later-recorded version with a different schedule/impact. It must be
            // invisible to the earlier decision.
            let later_recorded = decision + Duration::minutes(1 + (next() % 1000) as i64);
            let later = version_with(
                "v2",
                &later_recorded.to_rfc3339(),
                &["EUR", "USD", "JPY", "GBP"],
                vec![event(
                    "e2",
                    "USD",
                    EconomicEventImpact::High,
                    EconomicEventTime::At(decision),
                )],
            );
            let mut extended = vec![base.clone(), later];
            let after = assess_economic_blackout(&extended, &policy, "EUR", "USD", decision);
            assert_eq!(
                before, after,
                "case {case}: adding a version recorded after decision must not change it"
            );

            // Also add a version recorded exactly at decision_time: it becomes the newest
            // applicable version, so the assessment is recomputed deterministically.
            let at_decision = version_with(
                "v3",
                &decision.to_rfc3339(),
                &["EUR", "USD", "JPY", "GBP"],
                vec![event(
                    "e3",
                    "USD",
                    EconomicEventImpact::High,
                    EconomicEventTime::At(decision),
                )],
            );
            extended.push(at_decision);
            let with_exact = assess_economic_blackout(&extended, &policy, "EUR", "USD", decision);
            assert_eq!(with_exact.status, EconomicBlackoutStatus::Lockout);
            assert_eq!(with_exact.calendar_version.as_deref(), Some("v3"));
        }
    }

    #[test]
    fn criterion_5_lockout_carries_cause_and_latest_end_for_overlapping_events() {
        let policy = policy();
        let version = version_with(
            "v-overlap",
            "2027-01-01T00:00:00Z",
            &["EUR", "USD"],
            vec![
                event(
                    "event-a",
                    "EUR",
                    EconomicEventImpact::High,
                    EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
                ),
                event(
                    "event-b",
                    "EUR",
                    EconomicEventImpact::High,
                    EconomicEventTime::At(t("2027-01-13T13:30:00Z")),
                ),
            ],
        );
        let result = assess_economic_blackout(
            std::slice::from_ref(&version),
            &policy,
            "EUR",
            "USD",
            t("2027-01-13T13:20:00Z"),
        );
        assert_eq!(result.status, EconomicBlackoutStatus::Lockout);
        assert_eq!(result.causing_events.len(), 2);
        assert_eq!(result.causing_events[0].event_id, "event-a");
        assert_eq!(result.causing_events[1].event_id, "event-b");
        // event-b ends at 13:30 + 30m = 14:00, later than event-a's 13:45.
        assert_eq!(result.blackout_ends_at_utc, Some(t("2027-01-13T14:00:00Z")));
        assert!(result.reason.contains("LOCKOUT"));

        // Single event carries its own cause and end.
        let single = version_with(
            "v-single",
            "2027-01-01T00:00:00Z",
            &["EUR", "USD"],
            vec![event(
                "only",
                "EUR",
                EconomicEventImpact::High,
                EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
            )],
        );
        let one =
            assess_economic_blackout(&[single], &policy, "EUR", "USD", t("2027-01-13T13:15:00Z"));
        assert_eq!(one.status, EconomicBlackoutStatus::Lockout);
        assert_eq!(one.causing_events.len(), 1);
        assert_eq!(one.causing_events[0].event_id, "only");
        assert_eq!(one.blackout_ends_at_utc, Some(t("2027-01-13T13:45:00Z")));
    }

    #[test]
    fn m5_cancelled_event_does_not_lock_and_new_version_moves_schedule() {
        let policy = policy();

        // Cancelled event never locks.
        let mut cancelled = event(
            "cancel-me",
            "EUR",
            EconomicEventImpact::High,
            EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
        );
        cancelled.status = EconomicEventStatus::Cancelled;
        let v_cancel = version_with(
            "v-cancel",
            "2027-01-01T00:00:00Z",
            &["EUR", "USD"],
            vec![cancelled],
        );
        assert_eq!(
            assess_economic_blackout(
                &[v_cancel],
                &policy,
                "EUR",
                "USD",
                t("2027-01-13T13:15:00Z")
            )
            .status,
            EconomicBlackoutStatus::Clear
        );

        // Schedule moved: v1 says 15:00, v2 recorded at 16:00 moves it to 17:00.
        let v1 = version_with(
            "v1",
            "2027-01-01T00:00:00Z",
            &["EUR", "USD"],
            vec![event(
                "move-me",
                "EUR",
                EconomicEventImpact::High,
                EconomicEventTime::At(t("2027-01-13T15:00:00Z")),
            )],
        );
        let mut moved = event(
            "move-me",
            "EUR",
            EconomicEventImpact::High,
            EconomicEventTime::At(t("2027-01-13T17:00:00Z")),
        );
        moved.status = EconomicEventStatus::Rescheduled;
        let v2 = version_with("v2", "2027-01-13T16:00:00Z", &["EUR", "USD"], vec![moved]);
        let versions = vec![v1, v2];
        // Before v2 recorded_at, old schedule still applies (15:00 lockout).
        assert_eq!(
            assess_economic_blackout(&versions, &policy, "EUR", "USD", t("2027-01-13T15:00:00Z"))
                .status,
            EconomicBlackoutStatus::Lockout
        );
        // After v2 recorded_at, old time is clear and new time locks.
        assert_eq!(
            assess_economic_blackout(&versions, &policy, "EUR", "USD", t("2027-01-13T16:05:00Z"))
                .status,
            EconomicBlackoutStatus::Clear
        );
        assert_eq!(
            assess_economic_blackout(&versions, &policy, "EUR", "USD", t("2027-01-13T17:00:00Z"))
                .status,
            EconomicBlackoutStatus::Lockout
        );
    }

    #[test]
    fn m7_medium_event_warns_and_low_event_is_clear() {
        let policy = policy();
        let medium = version_with(
            "v-medium",
            "2027-01-01T00:00:00Z",
            &["USD", "EUR"],
            vec![event(
                "ppi",
                "USD",
                EconomicEventImpact::Medium,
                EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
            )],
        );
        let warning =
            assess_economic_blackout(&[medium], &policy, "EUR", "USD", t("2027-01-13T13:15:00Z"));
        assert_eq!(warning.status, EconomicBlackoutStatus::Warning);
        assert_eq!(warning.warning_events.len(), 1);
        assert!(warning.causing_events.is_empty());
        assert!(warning.blackout_ends_at_utc.is_none());

        let low = version_with(
            "v-low",
            "2027-01-01T00:00:00Z",
            &["USD", "EUR"],
            vec![event(
                "minor",
                "USD",
                EconomicEventImpact::Low,
                EconomicEventTime::At(t("2027-01-13T13:15:00Z")),
            )],
        );
        assert_eq!(
            assess_economic_blackout(&[low], &policy, "EUR", "USD", t("2027-01-13T13:15:00Z"))
                .status,
            EconomicBlackoutStatus::Clear
        );
    }

    #[test]
    fn loader_rejects_unknown_fields_naive_time_duplicates_out_of_coverage_and_bad_hosts() {
        // Unknown field.
        let unknown = format!("{SYNTHETIC_CALENDAR_TOML}\nunknown_field = \"x\"\n");
        assert!(load_economic_calendar_from_str(&unknown).is_err());

        // Time without an explicit offset.
        let naive = SYNTHETIC_CALENDAR_TOML.replace(
            "at_utc = \"2027-01-13T13:15:00Z\"",
            "at_utc = \"2027-01-13T13:15:00\"",
        );
        assert_ne!(naive, SYNTHETIC_CALENDAR_TOML);
        assert!(load_economic_calendar_from_str(&naive).is_err());

        // Duplicate event ID.
        let duplicate = format!(
            "{SYNTHETIC_CALENDAR_TOML}\n{}",
            SYNTHETIC_CALENDAR_TOML
                .split("[[events]]")
                .nth(1)
                .map(|rest| format!("[[events]]{rest}"))
                .unwrap()
        );
        assert!(load_economic_calendar_from_str(&duplicate).is_err());

        // Event outside declared source coverage.
        let outside = SYNTHETIC_CALENDAR_TOML.replace(
            "at_utc = \"2027-01-13T13:15:00Z\"",
            "at_utc = \"2028-01-13T13:15:00Z\"",
        );
        assert_ne!(outside, SYNTHETIC_CALENDAR_TOML);
        assert!(load_economic_calendar_from_str(&outside).is_err());

        // Unofficial host in source URL (mutation M8).
        let bad_url = SYNTHETIC_CALENDAR_TOML.replace(
            "https://www.ecb.europa.eu/press/calendars/html/index.en.html",
            "https://example.com/calendar",
        );
        assert_ne!(bad_url, SYNTHETIC_CALENDAR_TOML);
        assert!(load_economic_calendar_from_str(&bad_url).is_err());

        // Unofficial host in coverage.
        let bad_host =
            SYNTHETIC_CALENDAR_TOML.replace("host = \"ecb.europa.eu\"", "host = \"example.com\"");
        assert_ne!(bad_host, SYNTHETIC_CALENDAR_TOML);
        assert!(load_economic_calendar_from_str(&bad_host).is_err());

        // Unofficial host consistently used by both coverage and source URL must still be
        // rejected by the host allow-list itself, not only by the coverage match.
        let all_unofficial = SYNTHETIC_CALENDAR_TOML
            .replace("host = \"ecb.europa.eu\"", "host = \"example.com\"")
            .replace(
                "https://www.ecb.europa.eu/press/calendars/html/index.en.html",
                "https://example.com/calendar",
            );
        assert_ne!(all_unofficial, SYNTHETIC_CALENDAR_TOML);
        assert!(load_economic_calendar_from_str(&all_unofficial).is_err());
        assert!(normalize_official_host("example.com").is_none());
        assert!(official_host_from_url("https://example.com/calendar").is_none());

        // Both at_utc and window fields, or neither, are rejected.
        let both = SYNTHETIC_CALENDAR_TOML.replace(
            "at_utc = \"2027-01-13T13:15:00Z\"",
            "at_utc = \"2027-01-13T13:15:00Z\"\nwindow_start_utc = \"2027-01-13T13:00:00Z\"\nwindow_end_utc = \"2027-01-13T13:30:00Z\"",
        );
        assert!(load_economic_calendar_from_str(&both).is_err());
        let neither = SYNTHETIC_CALENDAR_TOML.replace("at_utc = \"2027-01-13T13:15:00Z\"", "");
        assert!(load_economic_calendar_from_str(&neither).is_err());

        // Policy rejects unknown fields and invalid values.
        let policy_unknown = format!("{POLICY_TOML}\nunknown = \"x\"\n");
        assert!(load_economic_event_policy_from_str(&policy_unknown).is_err());
        let policy_zero = POLICY_TOML.replace(
            "blackout_before_minutes = 30",
            "blackout_before_minutes = 0",
        );
        assert!(load_economic_event_policy_from_str(&policy_zero).is_err());
        let policy_empty =
            POLICY_TOML.replace("locking_impacts = [\"high\"]", "locking_impacts = []");
        assert!(load_economic_event_policy_from_str(&policy_empty).is_err());
    }

    #[test]
    fn repo_policy_config_loads_with_canonical_hash() {
        let p = load_economic_event_policy_from_str(POLICY_TOML).unwrap();
        assert_eq!(p.version, ECONOMIC_EVENT_POLICY_V0_1_VERSION);
        assert_eq!(p.status, ECONOMIC_EVENT_POLICY_STATUS_EXPLORATORY);
        assert_eq!(p.blackout_before_minutes, 30);
        assert_eq!(p.blackout_after_minutes, 30);
        assert_eq!(p.locking_impacts, vec![EconomicEventImpact::High]);
        assert_eq!(p.sha256, config_sha256(POLICY_TOML));
        assert_eq!(p.sha256.len(), 64);
    }

    #[test]
    fn synthetic_calendar_loads_with_hash_and_event_metadata() {
        let cal = synthetic_calendar();
        assert_eq!(cal.version, "economic_calendar_synthetic_fixture_v0_1");
        assert_eq!(cal.sha256, config_sha256(SYNTHETIC_CALENDAR_TOML));
        assert_eq!(cal.coverage.len(), 4);
        assert_eq!(cal.uncovered.len(), 1);
        // One EUR event under test plus four P0A-06-A3 backing dates.
        assert_eq!(cal.events.len(), 5);
        let e = &cal.events[0];
        assert_eq!(e.id, "ecb-rate-2027-01-13");
        assert_eq!(e.currency, "EUR");
        assert_eq!(e.category, EconomicEventCategory::PolicyRate);
        assert_eq!(e.impact, EconomicEventImpact::High);
        assert_eq!(e.status, EconomicEventStatus::Scheduled);
        assert_eq!(e.time, EconomicEventTime::At(t("2027-01-13T13:15:00Z")));
    }

    fn audit_calendar_toml(bls: bool, gbp: bool) -> String {
        let bls_block = if bls {
            r#"[[coverage]]
source = "BLS"
host = "www.bls.gov"
currency = "USD"
categories = ["cpi", "employment_situation"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-03-31T23:59:59Z"
[[events]]
id = "bls-cpi-2027-02-11"
title = "CPI (audit fixture)"
country = "US"
currency = "USD"
category = "cpi"
impact = "high"
at_utc = "2027-02-11T13:30:00Z"
status = "scheduled"
source_url = "https://www.bls.gov/schedule/2027/02_sched.htm"
retrieved_at = "2026-12-29T00:00:00Z"
[[events]]
id = "bls-empsit-2027-02-05"
title = "Employment Situation (audit fixture)"
country = "US"
currency = "USD"
category = "employment_situation"
impact = "high"
at_utc = "2027-02-05T13:30:00Z"
status = "scheduled"
source_url = "https://www.bls.gov/schedule/2027/02_sched.htm"
retrieved_at = "2026-12-29T00:00:00Z"
"#
        } else {
            ""
        };
        let gbp_block = if gbp {
            r#"[[coverage]]
source = "BoE"
host = "www.bankofengland.co.uk"
currency = "GBP"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"
[[events]]
id = "boe-2027-10-21"
title = "BoE decision (audit fixture)"
country = "GB"
currency = "GBP"
category = "policy_rate"
impact = "high"
at_utc = "2027-10-21T11:00:00Z"
status = "scheduled"
source_url = "https://www.bankofengland.co.uk/monetary-policy/upcoming-mpc-dates"
retrieved_at = "2026-12-29T00:00:00Z"
"#
        } else {
            ""
        };
        format!(
            r#"version = "economic_calendar_official_v0_1"
recorded_at = "2026-12-30T00:00:00Z"
[[coverage]]
source = "Fed"
host = "www.federalreserve.gov"
currency = "USD"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"
[[coverage]]
source = "ECB"
host = "www.ecb.europa.eu"
currency = "EUR"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"
[[uncovered]]
source = "audit"
currency = "*"
reason = "audit fixture: CPI outside US not covered"
[[events]]
id = "fed-2027-10-20"
title = "FOMC decision (audit fixture)"
country = "US"
currency = "USD"
category = "policy_rate"
impact = "high"
at_utc = "2027-10-20T18:00:00Z"
status = "scheduled"
source_url = "https://www.federalreserve.gov/monetarypolicy/fomccalendars.htm"
retrieved_at = "2026-12-29T00:00:00Z"
[[events]]
id = "ecb-2027-10-21"
title = "ECB decision (audit fixture)"
country = "EU"
currency = "EUR"
category = "policy_rate"
impact = "high"
at_utc = "2027-10-21T12:15:00Z"
status = "scheduled"
source_url = "https://www.ecb.europa.eu/press/calendars/mgcgc/html/index.en.html"
retrieved_at = "2026-12-29T00:00:00Z"
{bls_block}{gbp_block}"#
        )
    }

    #[test]
    fn fix_criterion_1_audit_cases_and_eur_gbp_clear() {
        let policy = policy();
        // Case 1: Fed valid for the year, BLS ends 31 March, decision in July during CPI.
        let cal = load_economic_calendar_from_str(&audit_calendar_toml(true, false))
            .expect("calendar with partial BLS coverage must still load");
        let a1 = assess_economic_blackout(
            std::slice::from_ref(&cal),
            &policy,
            "EUR",
            "USD",
            t("2027-07-13T12:30:00Z"),
        );
        assert_eq!(a1.status, EconomicBlackoutStatus::Expired, "{}", a1.reason);
        assert!(a1.reason.contains("cpi") && a1.reason.contains("USD"));

        // Case 2: BLS never included -> NotCovered.
        let no_bls = load_economic_calendar_from_str(&audit_calendar_toml(false, false)).unwrap();
        let a2 = assess_economic_blackout(
            std::slice::from_ref(&no_bls),
            &policy,
            "EUR",
            "USD",
            t("2027-02-10T13:30:00Z"),
        );
        assert_eq!(
            a2.status,
            EconomicBlackoutStatus::NotCovered,
            "{}",
            a2.reason
        );
        assert!(a2.reason.contains("cpi") && a2.reason.contains("USD"));

        // Case 3: 10 minutes before coverage ends (window extends 30 minutes ahead).
        let a3 = assess_economic_blackout(
            std::slice::from_ref(&cal),
            &policy,
            "EUR",
            "USD",
            t("2027-12-31T23:49:59Z"),
        );
        assert_eq!(a3.status, EconomicBlackoutStatus::Expired, "{}", a3.reason);

        // Case 4: after coverage ends.
        let a4 = assess_economic_blackout(
            std::slice::from_ref(&cal),
            &policy,
            "EUR",
            "USD",
            t("2028-01-01T00:00:00Z"),
        );
        assert_eq!(a4.status, EconomicBlackoutStatus::Expired, "{}", a4.reason);

        // Same calendar with complete GBP coverage: EURGBP can still be Clear.
        let with_gbp = load_economic_calendar_from_str(&audit_calendar_toml(true, true)).unwrap();
        let eurgbp = assess_economic_blackout(
            std::slice::from_ref(&with_gbp),
            &policy,
            "EUR",
            "GBP",
            t("2027-07-13T12:30:00Z"),
        );
        assert_eq!(
            eurgbp.status,
            EconomicBlackoutStatus::Clear,
            "{}",
            eurgbp.reason
        );

        // Without GBP coverage the same calendar is NotCovered for EURGBP.
        let missing_gbp = assess_economic_blackout(
            std::slice::from_ref(&cal),
            &policy,
            "EUR",
            "GBP",
            t("2027-07-13T12:30:00Z"),
        );
        assert_eq!(
            missing_gbp.status,
            EconomicBlackoutStatus::NotCovered,
            "{}",
            missing_gbp.reason
        );

        // Currency absent from policy required_coverage is always NotCovered.
        let no_rule = assess_economic_blackout(
            std::slice::from_ref(&cal),
            &policy,
            "SGD",
            "USD",
            t("2027-07-13T12:30:00Z"),
        );
        assert_eq!(
            no_rule.status,
            EconomicBlackoutStatus::NotCovered,
            "{}",
            no_rule.reason
        );
        assert!(no_rule.reason.contains("SGD"));
    }

    #[test]
    fn fix_criterion_2_coverage_window_boundaries_one_second() {
        let policy = policy();
        let decision = t("2027-06-15T12:00:00Z");
        // Window is [decision - after(30m), decision + before(30m)] = 11:30:00..12:30:00.
        let make = |from: &str, to: &str| -> EconomicCalendarVersion {
            EconomicCalendarVersion {
                version: "v-boundary".to_string(),
                sha256: "aa".repeat(32),
                recorded_at: t("2027-01-01T00:00:00Z"),
                coverage: vec![
                    coverage_entry(
                        "EUR",
                        "ecb.europa.eu",
                        vec![EconomicEventCategory::PolicyRate],
                        "2027-01-01T00:00:00Z",
                        "2027-12-31T23:59:59Z",
                    ),
                    coverage_entry(
                        "USD",
                        "federalreserve.gov",
                        vec![EconomicEventCategory::PolicyRate],
                        from,
                        to,
                    ),
                    coverage_entry(
                        "USD",
                        "bls.gov",
                        vec![
                            EconomicEventCategory::Cpi,
                            EconomicEventCategory::EmploymentSituation,
                        ],
                        from,
                        to,
                    ),
                ],
                uncovered: vec![],
                events: vec![],
            }
        };
        let assess = |from: &str, to: &str| {
            let v = make(from, to);
            assess_economic_blackout(&[v], &policy, "EUR", "USD", decision)
        };

        // End of coverage relative to window_to (12:30:00).
        assert_eq!(
            assess("2027-06-15T00:00:00Z", "2027-06-15T12:30:00Z").status,
            EconomicBlackoutStatus::Clear
        );
        assert_eq!(
            assess("2027-06-15T00:00:00Z", "2027-06-15T12:29:59Z").status,
            EconomicBlackoutStatus::Expired
        );
        assert_eq!(
            assess("2027-06-15T00:00:00Z", "2027-06-15T12:30:01Z").status,
            EconomicBlackoutStatus::Clear
        );
        // Start of coverage relative to window_from (11:30:00).
        assert_eq!(
            assess("2027-06-15T11:30:00Z", "2027-06-16T00:00:00Z").status,
            EconomicBlackoutStatus::Clear
        );
        assert_eq!(
            assess("2027-06-15T11:30:01Z", "2027-06-16T00:00:00Z").status,
            EconomicBlackoutStatus::NotCovered
        );
        assert_eq!(
            assess("2027-06-15T11:29:59Z", "2027-06-16T00:00:00Z").status,
            EconomicBlackoutStatus::Clear
        );

        // One required category can be composed of contiguous ranges.
        let mut contiguous = make("2027-06-15T00:00:00Z", "2027-06-15T12:00:00Z");
        contiguous.coverage.push(coverage_entry(
            "USD",
            "federalreserve.gov",
            vec![EconomicEventCategory::PolicyRate],
            "2027-06-15T12:00:01Z",
            "2027-06-15T23:59:59Z",
        ));
        contiguous.coverage.push(coverage_entry(
            "USD",
            "bls.gov",
            vec![
                EconomicEventCategory::Cpi,
                EconomicEventCategory::EmploymentSituation,
            ],
            "2027-06-15T12:00:01Z",
            "2027-06-15T23:59:59Z",
        ));
        assert_eq!(
            assess_economic_blackout(&[contiguous], &policy, "EUR", "USD", decision).status,
            EconomicBlackoutStatus::Clear
        );

        // A gap of one second breaks the union -> NotCovered.
        let mut gapped = make("2027-06-15T00:00:00Z", "2027-06-15T12:00:00Z");
        gapped.coverage.push(coverage_entry(
            "USD",
            "federalreserve.gov",
            vec![EconomicEventCategory::PolicyRate],
            "2027-06-15T12:00:02Z",
            "2027-06-15T23:59:59Z",
        ));
        gapped.coverage.push(coverage_entry(
            "USD",
            "bls.gov",
            vec![
                EconomicEventCategory::Cpi,
                EconomicEventCategory::EmploymentSituation,
            ],
            "2027-06-15T12:00:02Z",
            "2027-06-15T23:59:59Z",
        ));
        assert_eq!(
            assess_economic_blackout(&[gapped], &policy, "EUR", "USD", decision).status,
            EconomicBlackoutStatus::NotCovered
        );
    }

    #[test]
    fn fix_criterion_3_removing_coverage_never_turns_non_clear_into_clear() {
        let policy = policy();
        let mut state: u64 = 0x00C0_FFEE_2027;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };
        let currencies = ["EUR", "USD", "GBP", "JPY"];
        let categories = [
            EconomicEventCategory::PolicyRate,
            EconomicEventCategory::Cpi,
            EconomicEventCategory::EmploymentSituation,
        ];
        let hosts_by_category = [
            "federalreserve.gov",
            "bls.gov",
            "census.gov",
            "whitehouse.gov",
        ];
        let impacts = [
            EconomicEventImpact::Low,
            EconomicEventImpact::Medium,
            EconomicEventImpact::High,
        ];
        let base = t("2027-06-15T12:00:00Z");
        for case in 0..240u32 {
            let decision = base + Duration::minutes((next() % 120) as i64);
            let mut coverage = Vec::new();
            let entry_count = 1 + (next() % 6) as usize;
            for _ in 0..entry_count {
                let currency = currencies[(next() % currencies.len() as u64) as usize];
                let category = categories[(next() % categories.len() as u64) as usize];
                let host = if category == EconomicEventCategory::PolicyRate {
                    match currency {
                        "EUR" => "ecb.europa.eu",
                        "GBP" => "bankofengland.co.uk",
                        "JPY" => "boj.or.jp",
                        _ => "federalreserve.gov",
                    }
                } else {
                    hosts_by_category[(next() % hosts_by_category.len() as u64) as usize]
                };
                let from = base - Duration::minutes((next() % 180) as i64);
                let to = from + Duration::minutes(30 + (next() % 600) as i64);
                coverage.push(EconomicCalendarCoverage {
                    source: format!("src-{}", next() % 4),
                    host: host.to_string(),
                    currency: currency.to_string(),
                    categories: vec![category],
                    covered_from: from,
                    covered_to: to,
                });
            }
            let event_count = (next() % 3) as usize;
            let mut events = Vec::new();
            for i in 0..event_count {
                let currency = currencies[(next() % currencies.len() as u64) as usize];
                let impact = impacts[(next() % impacts.len() as u64) as usize];
                let at = decision + Duration::minutes((next() % 181) as i64 - 90);
                events.push(event(
                    &format!("e{i}"),
                    currency,
                    impact,
                    EconomicEventTime::At(at),
                ));
            }
            let version = EconomicCalendarVersion {
                version: "v-prop".to_string(),
                sha256: "bb".repeat(32),
                recorded_at: t("2027-01-01T00:00:00Z"),
                coverage,
                uncovered: vec![],
                events,
            };
            let before = assess_economic_blackout(
                std::slice::from_ref(&version),
                &policy,
                "EUR",
                "USD",
                decision,
            );
            let remove_idx = (next() % version.coverage.len() as u64) as usize;
            let mut reduced = version.clone();
            reduced.coverage.remove(remove_idx);
            let after = assess_economic_blackout(&[reduced], &policy, "EUR", "USD", decision);
            if before.status != EconomicBlackoutStatus::Clear {
                assert_ne!(
                    after.status,
                    EconomicBlackoutStatus::Clear,
                    "case {case}: removing coverage entry {remove_idx} turned {:?} into Clear",
                    before.status
                );
            }
        }
    }

    #[test]
    fn fix_loader_requires_uncovered_for_non_usd_and_validates_categories_and_hosts() {
        // A calendar with events for a non-USD currency must declare an uncovered entry.
        let eur_event_no_uncovered = r#"
version = "economic_calendar_test_v1"
recorded_at = "2027-01-01T00:00:00Z"

[[coverage]]
source = "ECB"
host = "ecb.europa.eu"
currency = "EUR"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"

[[events]]
id = "ecb-1"
title = "ECB rate"
country = "EU"
currency = "EUR"
category = "policy_rate"
impact = "high"
at_utc = "2027-01-13T13:15:00Z"
status = "scheduled"
source_url = "https://www.ecb.europa.eu/press/calendars/html/index.en.html"
retrieved_at = "2026-12-31T00:00:00Z"
"#;
        let err = load_economic_calendar_from_str(eur_event_no_uncovered)
            .expect_err("missing uncovered for non-USD event currency must be rejected");
        assert!(err.to_string().contains("uncovered"), "{err}");

        let eur_event_with_uncovered = format!(
            "{eur_event_no_uncovered}\n[[uncovered]]\nsource = \"other\"\ncurrency = \"EUR\"\nreason = \"non-US CPI not covered\"\n"
        );
        assert!(load_economic_calendar_from_str(&eur_event_with_uncovered).is_ok());

        // USD-only calendars are exempt from the non-USD uncovered requirement.
        let usd_only = SYNTHETIC_CALENDAR_TOML
            .replace("currency = \"EUR\"", "currency = \"USD\"")
            .replace("ecb.europa.eu", "federalreserve.gov")
            .replace("currency = \"JPY\"", "currency = \"USD\"")
            .replace("boj.or.jp", "federalreserve.gov")
            .replace("[[uncovered]]\nsource = \"bls\"\ncurrency = \"*\"\nreason = \"synthetic fixture: non-US CPI is not covered\"\n", "");
        assert!(load_economic_calendar_from_str(&usd_only).is_ok());

        // Coverage categories are mandatory and must match the registered host category.
        let missing_categories =
            SYNTHETIC_CALENDAR_TOML.replace("categories = [\"policy_rate\"]\n", "");
        assert_ne!(missing_categories, SYNTHETIC_CALENDAR_TOML);
        assert!(load_economic_calendar_from_str(&missing_categories).is_err());

        let wrong_host_category = SYNTHETIC_CALENDAR_TOML.replace(
            "host = \"bls.gov\"\ncurrency = \"USD\"\ncategories = [\"cpi\", \"employment_situation\"]",
            "host = \"federalreserve.gov\"\ncurrency = \"USD\"\ncategories = [\"cpi\", \"employment_situation\"]",
        );
        assert_ne!(wrong_host_category, SYNTHETIC_CALENDAR_TOML);
        assert!(load_economic_calendar_from_str(&wrong_host_category).is_err());

        // Additional US statistical hosts satisfy the cpi/employment categories.
        for host in ["census.gov", "whitehouse.gov"] {
            let alt = SYNTHETIC_CALENDAR_TOML
                .replace("host = \"bls.gov\"", &format!("host = \"{host}\""))
                .replace("https://www.bls.gov/", &format!("https://www.{host}/"));
            assert_ne!(alt, SYNTHETIC_CALENDAR_TOML);
            assert!(
                load_economic_calendar_from_str(&alt).is_ok(),
                "host {host} must satisfy cpi/employment_situation coverage"
            );
        }

        // Policy must carry required_coverage.
        let policy_missing = POLICY_TOML
            .split("[required_coverage]")
            .next()
            .unwrap()
            .to_string();
        assert!(load_economic_event_policy_from_str(&policy_missing).is_err());
    }
}

#[cfg(test)]
mod official_2027_tests {
    use super::*;
    use crate::provenance::utc_from_text;

    const OFFICIAL_TOML: &str =
        include_str!("../../../config/economic_calendar.official_v0_1.toml");
    const POLICY_V0_1_TOML: &str = include_str!("../../../config/economic_event_policy.v0_1.toml");

    /// UTC instants of the Fed and BLS rows, copied by hand from the lead-verified schedule
    /// (`waktu_utc` column), independent of the generator that wrote the TOML.
    const FED_BLS_UTC_FROM_SCHEDULE: [&str; 32] = [
        "2027-01-08T13:30:00Z",
        "2027-01-13T13:30:00Z",
        "2027-01-27T19:00:00Z",
        "2027-02-05T13:30:00Z",
        "2027-02-11T13:30:00Z",
        "2027-03-05T13:30:00Z",
        "2027-03-10T13:30:00Z",
        "2027-03-17T18:00:00Z",
        "2027-04-02T12:30:00Z",
        "2027-04-13T12:30:00Z",
        "2027-04-28T18:00:00Z",
        "2027-05-07T12:30:00Z",
        "2027-05-12T12:30:00Z",
        "2027-06-04T12:30:00Z",
        "2027-06-09T18:00:00Z",
        "2027-06-10T12:30:00Z",
        "2027-07-02T12:30:00Z",
        "2027-07-14T12:30:00Z",
        "2027-07-28T18:00:00Z",
        "2027-08-06T12:30:00Z",
        "2027-08-11T12:30:00Z",
        "2027-09-03T12:30:00Z",
        "2027-09-14T12:30:00Z",
        "2027-09-15T18:00:00Z",
        "2027-10-08T12:30:00Z",
        "2027-10-14T12:30:00Z",
        "2027-10-27T18:00:00Z",
        "2027-11-05T12:30:00Z",
        "2027-11-10T13:30:00Z",
        "2027-11-17T19:00:00Z",
        "2027-12-03T13:30:00Z",
        "2027-12-10T13:30:00Z",
    ];

    fn t(raw: &str) -> DateTime<Utc> {
        utc_from_text(raw).unwrap()
    }

    fn official() -> EconomicCalendarVersion {
        load_economic_calendar_from_str(OFFICIAL_TOML).expect("official calendar loads")
    }

    fn host_of(event: &EconomicEvent) -> String {
        official_host_from_url(&event.source_url).expect("official host")
    }

    #[test]
    fn poc_fed_and_bls_load_and_match_schedule_utc() {
        let cal = official();
        let mut got: Vec<String> = cal
            .events
            .iter()
            .filter(|e| matches!(host_of(e).as_str(), "federalreserve.gov" | "bls.gov"))
            .map(|e| match &e.time {
                EconomicEventTime::At(at) => at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                other => panic!("{} must carry an exact time, got {other:?}", e.id),
            })
            .collect();
        got.sort();
        assert_eq!(got, FED_BLS_UTC_FROM_SCHEDULE.to_vec());
        let policy = load_economic_event_policy_from_str(POLICY_V0_1_TOML).unwrap();
        for at in FED_BLS_UTC_FROM_SCHEDULE {
            let a =
                assess_economic_blackout(std::slice::from_ref(&cal), &policy, "USD", "USD", t(at));
            assert_eq!(
                a.status,
                EconomicBlackoutStatus::Lockout,
                "{at}: {}",
                a.reason
            );
        }
    }

    const POLICY_V0_2_TOML: &str = include_str!("../../../config/economic_event_policy.v0_2.toml");

    /// Content hash of `config/economic_calendar.official_v0_1.toml`. A schedule change is a
    /// new version file; editing this one must fail here (criterion 8).
    const OFFICIAL_V0_1_SHA256: &str =
        "877de972262b371a22f0d26a3cd7f6208d966ddbdb5e416d90001274435ec3b2";

    fn policy_v0_2() -> EconomicEventPolicy {
        load_economic_event_policy_from_str(POLICY_V0_2_TOML).expect("policy v0_2 loads")
    }

    fn assess(
        cal: &EconomicCalendarVersion,
        base: &str,
        quote: &str,
        at: DateTime<Utc>,
    ) -> EconomicBlackoutAssessment {
        assess_economic_blackout(std::slice::from_ref(cal), &policy_v0_2(), base, quote, at)
    }

    fn event_by_id<'a>(cal: &'a EconomicCalendarVersion, id: &str) -> &'a EconomicEvent {
        cal.events
            .iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("event {id} missing"))
    }

    #[test]
    fn criterion_1_official_file_loads_with_exact_counts_per_source() {
        let cal = official();
        assert_eq!(cal.version, ECONOMIC_CALENDAR_OFFICIAL_V0_1_VERSION);
        assert_eq!(cal.events.len(), 76);
        let mut counts: BTreeMap<(String, &'static str), usize> = BTreeMap::new();
        for e in &cal.events {
            assert_eq!(e.impact, EconomicEventImpact::High, "{}", e.id);
            assert_eq!(e.status, EconomicEventStatus::Scheduled, "{}", e.id);
            assert!(e.retrieved_at <= cal.recorded_at, "{}", e.id);
            *counts.entry((host_of(e), e.category.as_str())).or_default() += 1;
        }
        let expected: BTreeMap<(String, &'static str), usize> = [
            ("federalreserve.gov", "policy_rate", 8),
            ("ecb.europa.eu", "policy_rate", 8),
            ("bankofengland.co.uk", "policy_rate", 8),
            ("boj.or.jp", "policy_rate", 8),
            ("bankofcanada.ca", "policy_rate", 8),
            ("rba.gov.au", "policy_rate", 8),
            ("snb.ch", "policy_rate", 4),
            ("bls.gov", "cpi", 12),
            ("bls.gov", "employment_situation", 12),
        ]
        .into_iter()
        .map(|(h, c, n)| ((h.to_string(), c), n))
        .collect();
        assert_eq!(counts, expected);
        // Only BoJ and BoC carry a window; every other event has an exact time.
        for e in &cal.events {
            let windowed = matches!(e.time, EconomicEventTime::Window { .. });
            let host = host_of(e);
            assert_eq!(
                windowed,
                host == "boj.or.jp" || host == "bankofcanada.ca",
                "{}",
                e.id
            );
        }
    }

    #[test]
    fn criterion_2_every_event_locks_its_currency_inclusive_and_not_one_second_outside() {
        let cal = official();
        let one = Duration::seconds(1);
        let mut clear_outside = 0;
        for e in &cal.events {
            let from = e.time.from_utc();
            let to = e.time.to_utc();
            let lock_from = from - Duration::minutes(30);
            let lock_to = to + Duration::minutes(30);
            let mut inside = vec![lock_from, from, to, lock_to];
            if to > from {
                inside.push(from + (to - from) / 2);
            }
            for at in inside {
                let a = assess(&cal, &e.currency, &e.currency, at);
                assert_eq!(
                    a.status,
                    EconomicBlackoutStatus::Lockout,
                    "{} at {at}: {}",
                    e.id,
                    a.reason
                );
                assert!(
                    a.causing_events.iter().any(|c| c.event_id == e.id),
                    "{} at {at}: causes {:?}",
                    e.id,
                    a.causing_events
                );
                assert!(
                    a.blackout_ends_at_utc.unwrap() >= lock_to,
                    "{} at {at}",
                    e.id
                );
            }
            for at in [lock_from - one, lock_to + one] {
                let a = assess(&cal, &e.currency, &e.currency, at);
                assert!(
                    a.causing_events.iter().all(|c| c.event_id != e.id),
                    "{} still locks at {at}: {}",
                    e.id,
                    a.reason
                );
                if a.status == EconomicBlackoutStatus::Clear {
                    clear_outside += 1;
                }
            }
        }
        // No two events of one currency are this close in 2027: every probe outside is Clear.
        assert_eq!(clear_outside, 2 * 76);
    }

    #[test]
    fn criterion_3_utc_in_winter_and_summer_matches_hand_computed_values() {
        let cal = official();
        // (event id, local release, expected UTC computed by hand from the zone offset)
        let cases = [
            (
                "fed-fomc-2027-01-27",
                "14:00 EST UTC-5",
                "2027-01-27T19:00:00Z",
            ),
            (
                "fed-fomc-2027-06-09",
                "14:00 EDT UTC-4",
                "2027-06-09T18:00:00Z",
            ),
            (
                "bls-cpi-2027-01-13",
                "08:30 EST UTC-5",
                "2027-01-13T13:30:00Z",
            ),
            (
                "bls-cpi-2027-07-14",
                "08:30 EDT UTC-4",
                "2027-07-14T12:30:00Z",
            ),
            (
                "ecb-mpd-2027-02-04",
                "14:15 CET UTC+1",
                "2027-02-04T13:15:00Z",
            ),
            (
                "ecb-mpd-2027-07-22",
                "14:15 CEST UTC+2",
                "2027-07-22T12:15:00Z",
            ),
            (
                "boe-mpc-2027-02-04",
                "12:00 GMT UTC+0",
                "2027-02-04T12:00:00Z",
            ),
            (
                "boe-mpc-2027-06-17",
                "12:00 BST UTC+1",
                "2027-06-17T11:00:00Z",
            ),
            (
                "snb-mpa-2027-12-16",
                "09:30 CET UTC+1",
                "2027-12-16T08:30:00Z",
            ),
            (
                "snb-mpa-2027-06-24",
                "09:30 CEST UTC+2",
                "2027-06-24T07:30:00Z",
            ),
            (
                "rba-mpb-2027-02-09",
                "14:30 AEDT UTC+11",
                "2027-02-09T03:30:00Z",
            ),
            (
                "rba-mpb-2027-06-22",
                "14:30 AEST UTC+10",
                "2027-06-22T04:30:00Z",
            ),
        ];
        for (id, local, expected) in cases {
            assert_eq!(
                event_by_id(&cal, id).time,
                EconomicEventTime::At(t(expected)),
                "{id} ({local})"
            );
        }
    }

    #[test]
    fn criterion_4_boj_and_boc_lock_the_whole_local_day_across_utc_date_boundary() {
        let cal = official();
        // (event id, currency, local-day window in UTC by hand, an instant on the next UTC date
        // that is still the same local day or on the previous UTC date)
        let cases = [
            (
                "boj-mpm-2027-01-22",
                "JPY",
                "2027-01-21T15:00:00Z",
                "2027-01-22T14:59:59Z",
                "2027-01-21T16:00:00Z",
            ),
            (
                "boj-mpm-2027-07-22",
                "JPY",
                "2027-07-21T15:00:00Z",
                "2027-07-22T14:59:59Z",
                "2027-07-21T23:30:00Z",
            ),
            (
                "boc-fad-2027-01-27",
                "CAD",
                "2027-01-27T05:00:00Z",
                "2027-01-28T04:59:59Z",
                "2027-01-28T02:00:00Z",
            ),
            (
                "boc-fad-2027-06-02",
                "CAD",
                "2027-06-02T04:00:00Z",
                "2027-06-03T03:59:59Z",
                "2027-06-03T01:00:00Z",
            ),
        ];
        let one = Duration::seconds(1);
        let half = Duration::minutes(30);
        for (id, currency, start, end, other_utc_date) in cases {
            let e = event_by_id(&cal, id);
            assert_eq!(
                e.time,
                EconomicEventTime::Window {
                    start: t(start),
                    end: t(end)
                },
                "{id}"
            );
            for at in [
                t(start) - half,
                t(start),
                t(other_utc_date),
                t(end),
                t(end) + half,
            ] {
                let a = assess(&cal, currency, "USD", at);
                assert_eq!(
                    a.status,
                    EconomicBlackoutStatus::Lockout,
                    "{id} at {at}: {}",
                    a.reason
                );
                assert!(
                    a.causing_events.iter().any(|c| c.event_id == id),
                    "{id} at {at}"
                );
            }
            for at in [t(start) - half - one, t(end) + half + one] {
                let a = assess(&cal, currency, currency, at);
                assert_eq!(
                    a.status,
                    EconomicBlackoutStatus::Clear,
                    "{id} at {at}: {}",
                    a.reason
                );
            }
        }
    }

    #[test]
    fn criterion_5_fed_and_boj_relevance_by_instrument_currency() {
        let cal = official();
        let fed = t("2027-01-27T19:00:00Z");
        for (base, quote) in [("EUR", "USD"), ("USD", "JPY"), ("BTC", "USD")] {
            let a = assess(&cal, base, quote, fed);
            assert_eq!(
                a.status,
                EconomicBlackoutStatus::Lockout,
                "{base}{quote}: {}",
                a.reason
            );
            assert_eq!(a.causing_events.len(), 1, "{base}{quote}");
            assert_eq!(a.causing_events[0].event_id, "fed-fomc-2027-01-27");
        }
        let a = assess(&cal, "EUR", "GBP", fed);
        assert_eq!(
            a.status,
            EconomicBlackoutStatus::Clear,
            "EURGBP: {}",
            a.reason
        );

        let boj_noon_tokyo = t("2027-01-22T03:00:00Z");
        let a = assess(&cal, "EUR", "USD", boj_noon_tokyo);
        assert_eq!(
            a.status,
            EconomicBlackoutStatus::Clear,
            "EURUSD: {}",
            a.reason
        );
        let a = assess(&cal, "USD", "JPY", boj_noon_tokyo);
        assert_eq!(
            a.status,
            EconomicBlackoutStatus::Lockout,
            "USDJPY: {}",
            a.reason
        );
        assert_eq!(a.causing_events[0].event_id, "boj-mpm-2027-01-22");
    }

    #[test]
    fn criterion_6_nzd_not_covered_before_recorded_unavailable_after_2027_expired() {
        let cal = official();
        let a = assess(&cal, "NZD", "USD", t("2027-05-05T12:00:00Z"));
        assert_eq!(a.status, EconomicBlackoutStatus::NotCovered, "{}", a.reason);
        assert!(a.reason.contains("NZD"), "{}", a.reason);
        assert!(
            a.coverage_gaps.iter().any(|g| g.currency == "NZD"),
            "{:?}",
            a.coverage_gaps
        );

        let before = cal.recorded_at - Duration::seconds(1);
        let a = assess(&cal, "EUR", "USD", before);
        assert_eq!(
            a.status,
            EconomicBlackoutStatus::Unavailable,
            "{}",
            a.reason
        );

        for at in [
            "2027-12-31T23:30:00Z",
            "2028-01-01T00:00:00Z",
            "2028-06-01T00:00:00Z",
        ] {
            let a = assess(&cal, "EUR", "USD", t(at));
            assert_eq!(
                a.status,
                EconomicBlackoutStatus::Expired,
                "{at}: {}",
                a.reason
            );
        }
        // Last instant whose whole decision window is covered is still answered.
        let a = assess(&cal, "EUR", "USD", t("2027-12-31T23:29:59Z"));
        assert_eq!(a.status, EconomicBlackoutStatus::Clear, "{}", a.reason);
    }

    #[test]
    fn policy_v0_2_names_only_btc_without_calendar_and_v0_1_is_unchanged() {
        let p = policy_v0_2();
        assert_eq!(p.version, ECONOMIC_EVENT_POLICY_V0_2_VERSION);
        assert_eq!(p.currencies_without_calendar, vec!["BTC".to_string()]);
        let v1 = load_economic_event_policy_from_str(POLICY_V0_1_TOML).unwrap();
        assert!(v1.currencies_without_calendar.is_empty());
        assert_eq!(v1.required_coverage, p.required_coverage);
        assert_eq!(
            (
                v1.blackout_before_minutes,
                v1.blackout_after_minutes,
                &v1.locking_impacts
            ),
            (
                p.blackout_before_minutes,
                p.blackout_after_minutes,
                &p.locking_impacts
            )
        );
        // A currency may not be both required and calendar-free; '*' is not a currency.
        for bad in [
            POLICY_V0_2_TOML.replace(r#"["BTC"]"#, r#"["BTC", "USD"]"#),
            POLICY_V0_2_TOML.replace(r#"["BTC"]"#, r#"["*"]"#),
            POLICY_V0_2_TOML.replace(r#"["BTC"]"#, r#"["BTC", "BTC"]"#),
        ] {
            assert!(load_economic_event_policy_from_str(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn criterion_8_content_hash_is_pinned_and_one_changed_date_breaks_it() {
        let cal = official();
        assert_eq!(cal.sha256, OFFICIAL_V0_1_SHA256);
        assert_eq!(config_sha256(OFFICIAL_TOML), OFFICIAL_V0_1_SHA256);
        let moved = OFFICIAL_TOML.replacen(
            r#"at_utc = "2027-01-27T19:00:00Z""#,
            r#"at_utc = "2027-01-28T19:00:00Z""#,
            1,
        );
        assert_ne!(moved, OFFICIAL_TOML);
        let moved_cal = load_economic_calendar_from_str(&moved).unwrap();
        assert_ne!(moved_cal.sha256, OFFICIAL_V0_1_SHA256);
    }
}

/// `P0A-06-A3`, `-A4`, `-A5` closure tests. They use only the API that existed before the
/// fix, so they also run (and fail) against the old code (criterion 7).
#[cfg(test)]
mod closure_a3_a5_tests {
    use super::*;
    use crate::provenance::utc_from_text;

    const POLICY_V0_1_TOML: &str = include_str!("../../../config/economic_event_policy.v0_1.toml");
    const POLICY_V0_2_TOML: &str = include_str!("../../../config/economic_event_policy.v0_2.toml");

    fn t(raw: &str) -> DateTime<Utc> {
        utc_from_text(raw).unwrap()
    }

    fn event_block(
        id: &str,
        currency: &str,
        category: &str,
        at: &str,
        url: &str,
        status: &str,
    ) -> String {
        format!(
            r#"
[[events]]
id = "{id}"
title = "{id} (closure fixture)"
country = "XX"
currency = "{currency}"
category = "{category}"
impact = "high"
at_utc = "{at}"
status = "{status}"
source_url = "{url}"
retrieved_at = "2026-12-30T00:00:00Z"
"#
        )
    }

    const FED_URL: &str = "https://www.federalreserve.gov/monetarypolicy/fomccalendars.htm";
    const BLS_URL: &str = "https://www.bls.gov/schedule/2027/01_sched.htm";
    const ECB_URL: &str = "https://www.ecb.europa.eu/press/calendars/mgcgc/html/index.en.html";

    fn header(extra_coverage: &str) -> String {
        format!(
            r#"version = "closure_fixture"
recorded_at = "2026-12-30T00:00:00Z"
[[coverage]]
source = "fed"
host = "federalreserve.gov"
currency = "USD"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"
{extra_coverage}
[[uncovered]]
source = "fixture"
currency = "*"
reason = "fixture: CPI outside US not covered"
"#
        )
    }

    const BLS_COVERAGE: &str = r#"[[coverage]]
source = "bls"
host = "bls.gov"
currency = "USD"
categories = ["cpi", "employment_situation"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"
"#;

    #[test]
    fn a3_coverage_category_without_any_event_is_rejected() {
        let fed = event_block(
            "fed-1",
            "USD",
            "policy_rate",
            "2027-01-27T19:00:00Z",
            FED_URL,
            "scheduled",
        );
        let cpi = event_block(
            "cpi-1",
            "USD",
            "cpi",
            "2027-01-13T13:30:00Z",
            BLS_URL,
            "scheduled",
        );
        let emp = event_block(
            "emp-1",
            "USD",
            "employment_situation",
            "2027-01-08T13:30:00Z",
            BLS_URL,
            "scheduled",
        );
        let emp_cancelled = event_block(
            "emp-1",
            "USD",
            "employment_situation",
            "2027-01-08T13:30:00Z",
            BLS_URL,
            "cancelled",
        );

        // Valid: every declared category has a scheduled date.
        let ok = format!("{}{fed}{cpi}{emp}", header(BLS_COVERAGE));
        load_economic_calendar_from_str(&ok).expect("fully backed coverage loads");

        // Audit attack: BLS claims CPI and Employment Situation for 2027 with no date at all.
        let no_bls_dates = format!("{}{fed}", header(BLS_COVERAGE));
        // Employment Situation claimed, only CPI dates present.
        let no_emp = format!("{}{fed}{cpi}", header(BLS_COVERAGE));
        // Only a cancelled date backs the claim.
        let only_cancelled = format!("{}{fed}{cpi}{emp_cancelled}", header(BLS_COVERAGE));
        // Fed policy-rate coverage with no FOMC date.
        let no_fed = format!("{}{cpi}{emp}", header(BLS_COVERAGE));
        for (name, doc) in [
            ("no_bls_dates", no_bls_dates),
            ("no_emp", no_emp),
            ("only_cancelled", only_cancelled),
            ("no_fed", no_fed),
        ] {
            let err = load_economic_calendar_from_str(&doc).expect_err(name);
            assert!(
                err.to_string().contains("no scheduled event"),
                "{name}: {err}"
            );
        }

        // What the audit saw: with that file loaded, USD was Clear in July.
        let policy = load_economic_event_policy_from_str(POLICY_V0_1_TOML).unwrap();
        if let Ok(cal) = load_economic_calendar_from_str(&format!("{}{fed}", header(BLS_COVERAGE)))
        {
            let a =
                assess_economic_blackout(&[cal], &policy, "USD", "USD", t("2027-07-14T12:30:00Z"));
            panic!(
                "calendar without BLS dates loaded; USD at CPI time answered {:?}",
                a.status
            );
        }
    }

    #[test]
    fn a4_central_bank_host_covers_only_its_own_currency() {
        let fed = event_block(
            "fed-1",
            "USD",
            "policy_rate",
            "2027-01-27T19:00:00Z",
            FED_URL,
            "scheduled",
        );
        let ecb = event_block(
            "ecb-1",
            "EUR",
            "policy_rate",
            "2027-02-04T13:15:00Z",
            ECB_URL,
            "scheduled",
        );
        let eur_by_fed = event_block(
            "eur-by-fed",
            "EUR",
            "policy_rate",
            "2027-02-04T13:15:00Z",
            FED_URL,
            "scheduled",
        );
        let ecb_cov = r#"[[coverage]]
source = "ecb"
host = "ecb.europa.eu"
currency = "EUR"
categories = ["policy_rate"]
covered_from = "2027-01-01T00:00:00Z"
covered_to = "2027-12-31T23:59:59Z"
"#;
        let eur_cov_by_fed = ecb_cov.replace("ecb.europa.eu", "federalreserve.gov");
        let usd_cov_by_ecb = BLS_COVERAGE
            .replace("bls.gov", "ecb.europa.eu")
            .replace(r#"["cpi", "employment_situation"]"#, r#"["policy_rate"]"#);

        load_economic_calendar_from_str(&format!("{}{fed}{ecb}", header(ecb_cov)))
            .expect("own currency loads");
        for (name, doc) in [
            (
                "eur_covered_by_fed",
                format!("{}{fed}{eur_by_fed}", header(&eur_cov_by_fed)),
            ),
            (
                "usd_covered_by_ecb",
                format!("{}{fed}{ecb}", header(&usd_cov_by_ecb)),
            ),
        ] {
            let err = load_economic_calendar_from_str(&doc).expect_err(name);
            assert!(err.to_string().contains("cannot cover"), "{name}: {err}");
        }

        // A version built in code (not via the loader) gains nothing from a foreign host.
        let policy = load_economic_event_policy_from_str(POLICY_V0_1_TOML).unwrap();
        let mut cal =
            load_economic_calendar_from_str(&format!("{}{fed}{ecb}", header(ecb_cov))).unwrap();
        for c in &mut cal.coverage {
            if c.currency == "EUR" {
                c.host = "federalreserve.gov".to_string();
            }
        }
        cal.coverage.push(EconomicCalendarCoverage {
            source: "bls".to_string(),
            host: "bls.gov".to_string(),
            currency: "USD".to_string(),
            categories: vec![
                EconomicEventCategory::Cpi,
                EconomicEventCategory::EmploymentSituation,
            ],
            covered_from: t("2027-01-01T00:00:00Z"),
            covered_to: t("2027-12-31T23:59:59Z"),
        });
        let a = assess_economic_blackout(&[cal], &policy, "EUR", "USD", t("2027-05-05T12:00:00Z"));
        assert_eq!(a.status, EconomicBlackoutStatus::NotCovered, "{}", a.reason);
        assert!(a.reason.contains("EUR"), "{}", a.reason);
    }

    #[test]
    fn a5_btcusd_is_assessed_on_usd_only_and_other_unlisted_currencies_stay_not_covered() {
        let fed = event_block(
            "fed-1",
            "USD",
            "policy_rate",
            "2027-01-27T19:00:00Z",
            FED_URL,
            "scheduled",
        );
        let cpi = event_block(
            "cpi-1",
            "USD",
            "cpi",
            "2027-01-13T13:30:00Z",
            BLS_URL,
            "scheduled",
        );
        let emp = event_block(
            "emp-1",
            "USD",
            "employment_situation",
            "2027-01-08T13:30:00Z",
            BLS_URL,
            "scheduled",
        );
        let cal =
            load_economic_calendar_from_str(&format!("{}{fed}{cpi}{emp}", header(BLS_COVERAGE)))
                .unwrap();
        let v1 = load_economic_event_policy_from_str(POLICY_V0_1_TOML).unwrap();
        let v2 = load_economic_event_policy_from_str(POLICY_V0_2_TOML).expect("policy v0_2 loads");
        let cals = std::slice::from_ref(&cal);
        let quiet = t("2027-05-05T12:00:00Z");
        let fomc = t("2027-01-27T19:00:00Z");

        // v0.1 unchanged: BTCUSD NotCovered.
        let a = assess_economic_blackout(cals, &v1, "BTC", "USD", quiet);
        assert_eq!(a.status, EconomicBlackoutStatus::NotCovered, "{}", a.reason);
        // v0.2: BTC has no calendar by policy; the USD leg decides.
        let a = assess_economic_blackout(cals, &v2, "BTC", "USD", quiet);
        assert_eq!(a.status, EconomicBlackoutStatus::Clear, "{}", a.reason);
        let a = assess_economic_blackout(cals, &v2, "BTC", "USD", fomc);
        assert_eq!(a.status, EconomicBlackoutStatus::Lockout, "{}", a.reason);
        assert_eq!(a.causing_events[0].event_id, "fed-1");
        // USD coverage still required: past the USD coverage BTCUSD is Expired, not Clear.
        let a = assess_economic_blackout(cals, &v2, "BTC", "USD", t("2028-01-02T00:00:00Z"));
        assert_eq!(a.status, EconomicBlackoutStatus::Expired, "{}", a.reason);
        // Other currencies without a calendar are not silently exempt.
        for base in ["XAU", "SGD", "ETH"] {
            let a = assess_economic_blackout(cals, &v2, base, "USD", quiet);
            assert_eq!(
                a.status,
                EconomicBlackoutStatus::NotCovered,
                "{base}USD: {}",
                a.reason
            );
        }
    }
}
