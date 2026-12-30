//! Event Gate v1 at decision time (P0B-09 part A, `FR-EVENT-02`, `FR-EVENT-03`,
//! `FR-EVENT-05`, `FR-EVENT-08`, `FR-BOT-29`, `K-51`, `K-57` exploratory, `K-58` butir 5–6).
//!
//! A pure function over explicit inputs: the decision instant, the instrument currencies,
//! the Market Clock assessment at that instant, the economic calendar assessment (and the
//! calendar version it used), completed daily bars with their availability instant, and a
//! versioned, hashed config. No I/O and no system clock.
//!
//! Decision table (lead, K-57, `exploratory`):
//!
//! | Condition | Decision | Bot may enter |
//! |---|---|---|
//! | Market not `OPEN` | `LOCKOUT` | no |
//! | Venue calendar missing (`availability` empty) | `WARNING` | no |
//! | Economic calendar `Lockout` | `LOCKOUT` | no |
//! | Economic calendar `Unavailable` / `Expired` / `NotCovered` | `WARNING` | no |
//! | Economic calendar `Warning` | `WARNING` | yes |
//! | Shock (last TR >= 3 x ATR(20) of the previous bar), no relevant `high` event in that bar | `LOCKOUT` | no |
//! | Same shock, relevant `high` event in that bar | `WARNING` | yes |
//! | Shock check unavailable (too few bars, stale last bar, invalid prices) | `WARNING` | no |
//! | Otherwise | `CLEAR` | yes |
//!
//! Every reason is recorded; the final decision is the strictest one, and the bot may enter
//! only when every reason allows it. This module is "Modul saja": the old `evaluate_event_gate`
//! is unchanged and nothing calls this module yet (part B wires it).

use std::collections::BTreeSet;
use std::path::Path;

use aiges_domain::{
    config_sha256, AuthorizationOrigin, Availability, EconomicBlackoutAssessment,
    EconomicBlackoutStatus, EconomicCalendarVersion, EconomicEventCategory, EconomicEventImpact,
    EconomicEventStatus, EventDecision, MarketClockAssessment,
};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Version label of `config/event_gate.fx_crypto_exploratory_v0_1.toml`.
pub const EVENT_GATE_FX_CRYPTO_V0_1_VERSION: &str = "event_gate_fx_crypto_exploratory_v0_1";
/// Default path of the config file.
pub const EVENT_GATE_FX_CRYPTO_V0_1_PATH: &str =
    "config/event_gate.fx_crypto_exploratory_v0_1.toml";
/// Version of the gate logic in this module.
pub const EVENT_GATE_V1_LOGIC_VERSION: &str = "event_gate_v1_part_a";

/// Status label for checks whose thresholds are not decided yet (volume and spread shock).
pub const NOT_CONFIGURED: &str = "not_configured";

/// One completed daily bar (UTC day `bar_date 00:00 .. bar_date+1 00:00`, `K-26`) and the
/// instant it became available to the engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyBarInput {
    pub bar_date: NaiveDate,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    pub available_at: DateTime<Utc>,
}

impl DailyBarInput {
    /// First instant after the bar period.
    pub fn period_end(&self) -> DateTime<Utc> {
        (self.bar_date + Duration::days(1))
            .and_time(NaiveTime::MIN)
            .and_utc()
    }

    /// First instant of the bar period.
    pub fn period_start(&self) -> DateTime<Utc> {
        self.bar_date.and_time(NaiveTime::MIN).and_utc()
    }
}

/// One fixed UTC session window (labelled, no DST adjustment). `end_minute` may be smaller
/// than `start_minute` for a window crossing 00:00 UTC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWindowUtc {
    pub label: String,
    pub start_minute: u32,
    pub end_minute: u32,
}

impl SessionWindowUtc {
    fn contains(&self, minute_of_day: u32) -> bool {
        if self.start_minute <= self.end_minute {
            self.start_minute <= minute_of_day && minute_of_day < self.end_minute
        } else {
            minute_of_day >= self.start_minute || minute_of_day < self.end_minute
        }
    }
}

/// Versioned, hashed config of Event Gate v1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventGateV1Config {
    pub version: String,
    pub status: String,
    pub sha256: String,
    /// ATR period; the one ATR formula of EWMAC (`K-58` butir 5) uses 20.
    pub atr_period: usize,
    /// Shock threshold as a multiple of ATR of the previous bar (`K-58` butir 5: 3).
    pub shock_atr_multiple: Decimal,
    /// Last usable completed bar older than this (from its period end) is stale.
    pub max_last_bar_age_hours: i64,
    pub sessions: Vec<SessionWindowUtc>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSession {
    label: String,
    start_utc: String,
    end_utc: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    version: String,
    status: String,
    atr_period: usize,
    shock_atr_multiple: String,
    max_last_bar_age_hours: i64,
    sessions: Vec<RawSession>,
}

fn parse_hhmm(raw: &str) -> Result<u32, EventGateV1Error> {
    let t = NaiveTime::parse_from_str(raw, "%H:%M")
        .map_err(|e| EventGateV1Error::Config(format!("session time '{raw}' is not HH:MM: {e}")))?;
    Ok(t.signed_duration_since(NaiveTime::MIN).num_minutes() as u32)
}

/// Loads and strictly validates the config document.
pub fn load_event_gate_v1_config_from_str(
    content: &str,
) -> Result<EventGateV1Config, EventGateV1Error> {
    let raw: RawConfig = toml::from_str(content)
        .map_err(|e| EventGateV1Error::Config(format!("invalid event gate v1 TOML: {e}")))?;
    if raw.version.trim().is_empty() || raw.status.trim().is_empty() {
        return Err(EventGateV1Error::Config(
            "version and status are required".to_string(),
        ));
    }
    if raw.atr_period < 2 {
        return Err(EventGateV1Error::Config(format!(
            "atr_period must be >= 2, got {}",
            raw.atr_period
        )));
    }
    let shock_atr_multiple: Decimal = raw.shock_atr_multiple.parse().map_err(|e| {
        EventGateV1Error::Config(format!(
            "shock_atr_multiple '{}' is not a decimal: {e}",
            raw.shock_atr_multiple
        ))
    })?;
    if shock_atr_multiple <= Decimal::ZERO {
        return Err(EventGateV1Error::Config(
            "shock_atr_multiple must be positive".to_string(),
        ));
    }
    if raw.max_last_bar_age_hours <= 0 {
        return Err(EventGateV1Error::Config(
            "max_last_bar_age_hours must be positive".to_string(),
        ));
    }
    let mut sessions = Vec::with_capacity(raw.sessions.len());
    let mut labels = BTreeSet::new();
    for s in raw.sessions {
        if s.label.trim().is_empty() || !labels.insert(s.label.clone()) {
            return Err(EventGateV1Error::Config(format!(
                "session label '{}' is empty or duplicated",
                s.label
            )));
        }
        let start_minute = parse_hhmm(&s.start_utc)?;
        let end_minute = parse_hhmm(&s.end_utc)?;
        if start_minute == end_minute {
            return Err(EventGateV1Error::Config(format!(
                "session '{}' has an empty window",
                s.label
            )));
        }
        sessions.push(SessionWindowUtc {
            label: s.label,
            start_minute,
            end_minute,
        });
    }
    if sessions.is_empty() {
        return Err(EventGateV1Error::Config(
            "at least one session window is required".to_string(),
        ));
    }
    Ok(EventGateV1Config {
        version: raw.version,
        status: raw.status,
        sha256: config_sha256(content),
        atr_period: raw.atr_period,
        shock_atr_multiple,
        max_last_bar_age_hours: raw.max_last_bar_age_hours,
        sessions,
    })
}

/// Loads the config from disk.
pub fn load_event_gate_v1_config(path: &Path) -> Result<EventGateV1Config, EventGateV1Error> {
    let content = std::fs::read_to_string(path).map_err(|e| {
        EventGateV1Error::Config(format!("failed to read '{}': {e}", path.display()))
    })?;
    load_event_gate_v1_config_from_str(&content)
}

/// Input errors: the gate refuses to answer rather than guess.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventGateV1Error {
    Config(String),
    /// Two bars for one `bar_date`.
    DuplicateBar(NaiveDate),
    /// Bars not in strictly increasing `bar_date` order.
    UnorderedBars {
        previous: NaiveDate,
        next: NaiveDate,
    },
    /// A bar claims availability before its period ended.
    BarAvailableBeforeEnd(NaiveDate),
    /// The calendar version passed does not match the one the economic assessment used.
    CalendarMismatch(String),
}

impl std::fmt::Display for EventGateV1Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for EventGateV1Error {}

/// Inputs of one gate evaluation.
#[derive(Debug, Clone)]
pub struct EventGateV1Input<'a> {
    pub decision_time: DateTime<Utc>,
    pub instrument: &'a str,
    pub base_currency: &'a str,
    pub quote_currency: &'a str,
    /// Market Clock at `decision_time` (`evaluate_market_clock_at`).
    pub market_clock: &'a MarketClockAssessment,
    /// Economic calendar assessment at `decision_time` (`assess_economic_blackout`).
    pub economic: &'a EconomicBlackoutAssessment,
    /// The calendar version the assessment selected, when it selected one. Used for the
    /// shock explanation and the event distances.
    pub economic_calendar: Option<&'a EconomicCalendarVersion>,
    /// Completed daily bars, strictly increasing by `bar_date`.
    pub daily_bars: &'a [DailyBarInput],
    pub config: &'a EventGateV1Config,
}

/// Stable reason codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventGateV1ReasonCode {
    MarketNotOpen,
    VenueCalendarMissing,
    EconomicLockout,
    EconomicCalendarUnavailable,
    EconomicCalendarExpired,
    EconomicCalendarNotCovered,
    EconomicWarning,
    PriceShockUnexplained,
    PriceShockExplainedByScheduledEvent,
    ShockCheckUnavailable,
}

/// One recorded reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventGateV1Reason {
    pub code: EventGateV1ReasonCode,
    pub decision: EventDecision,
    pub bot_entry_allowed: bool,
    pub detail: String,
}

/// `FR-EVENT-05` event class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventClass {
    Systemic,
    ScheduledMeasurable,
    UnscheduledShock,
    /// Category without a written class rule yet (PPI, GDP, PCE, minutes, other).
    Unclassified,
}

pub fn event_class_for(category: EconomicEventCategory) -> EventClass {
    match category {
        EconomicEventCategory::PolicyRate => EventClass::Systemic,
        EconomicEventCategory::Cpi | EconomicEventCategory::EmploymentSituation => {
            EventClass::ScheduledMeasurable
        }
        _ => EventClass::Unclassified,
    }
}

/// Distance to one calendar event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventDistance {
    pub event_id: String,
    pub currency: String,
    pub class: EventClass,
    pub minutes: i64,
}

/// `FR-EVENT-05` market condition label (only these two).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarketConditionLabel {
    Shock,
    Normal,
}

/// `FR-EVENT-05` dimensions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventGateV1Dimensions {
    /// Labels of the fixed UTC session windows containing the decision instant (no DST).
    pub sessions: Vec<String>,
    pub next_event: Option<EventDistance>,
    pub last_event: Option<EventDistance>,
    /// Events whose scheduled window contains the decision instant.
    pub ongoing_event_ids: Vec<String>,
    /// Why distances are empty, when they are.
    pub event_distance_note: Option<String>,
    pub event_classes: Vec<EventClass>,
    pub tr_atr_ratio: Option<Decimal>,
    pub market_condition: Option<MarketConditionLabel>,
    pub market_condition_note: Option<String>,
}

/// Shock check detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShockCheck {
    /// `available`, `unavailable`.
    pub status: String,
    pub bars_used: usize,
    pub last_bar_date: Option<NaiveDate>,
    pub last_true_range: Option<Decimal>,
    pub previous_atr: Option<Decimal>,
    pub threshold: Option<Decimal>,
    pub shock: bool,
    pub explaining_event_ids: Vec<String>,
    pub note: Option<String>,
    /// Volume and spread shock thresholds are not decided (`FR-EVENT-02`).
    pub volume_shock: String,
    pub spread_shock: String,
}

/// Result of Event Gate v1 for one instrument at one decision instant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventGateV1Assessment {
    pub logic_version: String,
    pub decision_time: DateTime<Utc>,
    pub instrument: String,
    pub base_currency: String,
    pub quote_currency: String,
    pub decision: EventDecision,
    pub bot_entry_allowed: bool,
    pub reasons: Vec<EventGateV1Reason>,
    pub config_version: String,
    pub config_sha256: String,
    pub economic_status: EconomicBlackoutStatus,
    pub economic_calendar_version: Option<String>,
    pub economic_calendar_sha256: Option<String>,
    pub market_availability: Option<Availability>,
    pub market_calendar_id: Option<String>,
    pub market_calendar_version: Option<String>,
    pub shock: ShockCheck,
    pub dimensions: EventGateV1Dimensions,
}

/// Per-bar ATR series with the one EWMAC formula (`crates/research/src/ewmac.rs`):
/// `TR = max(high, prev_close) - min(low, prev_close)` from the second bar on; the first ATR
/// is the mean of the first `period` TRs; then `ATR + (TR - ATR) / period`. Entry `i` is the
/// ATR after bar `i` (`None` until defined).
pub fn daily_atr_series(bars: &[DailyBarInput], period: usize) -> Vec<Option<Decimal>> {
    let mut out = Vec::with_capacity(bars.len());
    if bars.is_empty() {
        return out;
    }
    let p = Decimal::from(period as u64);
    let mut prev_close = bars[0].close;
    let mut init: Vec<Decimal> = Vec::with_capacity(period);
    let mut atr: Option<Decimal> = None;
    out.push(None);
    for bar in bars.iter().skip(1) {
        let tr = true_range(bar, prev_close);
        match atr {
            None => {
                init.push(tr);
                if init.len() == period {
                    atr = Some(init.iter().copied().sum::<Decimal>() / p);
                }
            }
            Some(prev) => atr = Some(prev + (tr - prev) / p),
        }
        out.push(atr);
        prev_close = bar.close;
    }
    out
}

fn true_range(bar: &DailyBarInput, prev_close: Decimal) -> Decimal {
    bar.high.max(prev_close) - bar.low.min(prev_close)
}

fn valid_bar(bar: &DailyBarInput) -> bool {
    bar.low > Decimal::ZERO && bar.high >= bar.low && bar.close >= bar.low && bar.close <= bar.high
}

fn validate_bars(bars: &[DailyBarInput]) -> Result<(), EventGateV1Error> {
    for w in bars.windows(2) {
        if w[0].bar_date == w[1].bar_date {
            return Err(EventGateV1Error::DuplicateBar(w[1].bar_date));
        }
        if w[1].bar_date < w[0].bar_date {
            return Err(EventGateV1Error::UnorderedBars {
                previous: w[0].bar_date,
                next: w[1].bar_date,
            });
        }
    }
    for b in bars {
        if b.available_at < b.period_end() {
            return Err(EventGateV1Error::BarAvailableBeforeEnd(b.bar_date));
        }
    }
    Ok(())
}

fn relevant(currency: &str, base: &str, quote: &str) -> bool {
    let c = currency.trim().to_ascii_uppercase();
    c == base || c == quote
}

fn shock_check(input: &EventGateV1Input<'_>, base: &str, quote: &str) -> ShockCheck {
    let cfg = input.config;
    // Point in time: only bars available at or before the decision instant.
    let usable: Vec<DailyBarInput> = input
        .daily_bars
        .iter()
        .filter(|b| b.available_at <= input.decision_time)
        .cloned()
        .collect();
    let mut check = ShockCheck {
        status: "unavailable".to_string(),
        bars_used: usable.len(),
        last_bar_date: usable.last().map(|b| b.bar_date),
        last_true_range: None,
        previous_atr: None,
        threshold: None,
        shock: false,
        explaining_event_ids: vec![],
        note: None,
        volume_shock: NOT_CONFIGURED.to_string(),
        spread_shock: NOT_CONFIGURED.to_string(),
    };
    if let Some(bad) = usable.iter().find(|b| !valid_bar(b)) {
        check.note = Some(format!("invalid prices in bar {}", bad.bar_date));
        return check;
    }
    // ATR of the previous bar needs `atr_period` TRs before the last bar.
    let needed = cfg.atr_period + 2;
    if usable.len() < needed {
        check.note = Some(format!(
            "{} completed bars available at decision time, {needed} needed (ATR({}) of the previous bar plus the bar checked)",
            usable.len(),
            cfg.atr_period
        ));
        return check;
    }
    let last = usable.last().expect("non-empty");
    let age = input.decision_time - last.period_end();
    if age > Duration::hours(cfg.max_last_bar_age_hours) {
        check.note = Some(format!(
            "last completed bar {} ended {} h before the decision (max {} h)",
            last.bar_date,
            age.num_hours(),
            cfg.max_last_bar_age_hours
        ));
        return check;
    }
    let n = usable.len() - 1;
    let atr = daily_atr_series(&usable[..n], cfg.atr_period);
    let Some(prev_atr) = atr.last().copied().flatten() else {
        check.note = Some("ATR of the previous bar is undefined".to_string());
        return check;
    };
    if prev_atr <= Decimal::ZERO {
        check.note = Some(format!("ATR of the previous bar is {prev_atr}"));
        return check;
    }
    let tr = true_range(last, usable[n - 1].close);
    let threshold = cfg.shock_atr_multiple * prev_atr;
    check.status = "available".to_string();
    check.last_true_range = Some(tr);
    check.previous_atr = Some(prev_atr);
    check.threshold = Some(threshold);
    check.shock = tr >= threshold;
    if check.shock {
        if let Some(cal) = input.economic_calendar {
            let (start, end) = (last.period_start(), last.period_end());
            check.explaining_event_ids = cal
                .events
                .iter()
                .filter(|e| {
                    e.status != EconomicEventStatus::Cancelled
                        && e.impact == EconomicEventImpact::High
                        && relevant(&e.currency, base, quote)
                        && e.time.from_utc() < end
                        && e.time.to_utc() >= start
                })
                .map(|e| e.id.clone())
                .collect();
        }
    }
    check
}

fn dimensions(
    input: &EventGateV1Input<'_>,
    base: &str,
    quote: &str,
    shock: &ShockCheck,
) -> EventGateV1Dimensions {
    let t = input.decision_time;
    let minute = t.time().signed_duration_since(NaiveTime::MIN).num_minutes() as u32;
    let sessions = input
        .config
        .sessions
        .iter()
        .filter(|s| s.contains(minute))
        .map(|s| s.label.clone())
        .collect();

    let mut d = EventGateV1Dimensions {
        sessions,
        next_event: None,
        last_event: None,
        ongoing_event_ids: vec![],
        event_distance_note: None,
        event_classes: vec![],
        tr_atr_ratio: None,
        market_condition: None,
        market_condition_note: None,
    };
    let covered = matches!(
        input.economic.status,
        EconomicBlackoutStatus::Clear
            | EconomicBlackoutStatus::Warning
            | EconomicBlackoutStatus::Lockout
    );
    match (covered, input.economic_calendar) {
        (true, Some(cal)) => {
            for e in cal.events.iter().filter(|e| {
                e.status != EconomicEventStatus::Cancelled && relevant(&e.currency, base, quote)
            }) {
                let (from, to) = (e.time.from_utc(), e.time.to_utc());
                let mk = |minutes: i64| EventDistance {
                    event_id: e.id.clone(),
                    currency: e.currency.clone(),
                    class: event_class_for(e.category),
                    minutes,
                };
                if from >= t {
                    let m = (from - t).num_minutes();
                    if d.next_event.as_ref().is_none_or(|x| m < x.minutes) {
                        d.next_event = Some(mk(m));
                    }
                } else if to <= t {
                    let m = (t - to).num_minutes();
                    if d.last_event.as_ref().is_none_or(|x| m < x.minutes) {
                        d.last_event = Some(mk(m));
                    }
                } else {
                    d.ongoing_event_ids.push(e.id.clone());
                }
            }
            if d.next_event.is_none() || d.last_event.is_none() {
                d.event_distance_note = Some(format!(
                    "calendar {} has no relevant event {} the decision instant",
                    cal.version,
                    if d.next_event.is_none() {
                        "after"
                    } else {
                        "before"
                    }
                ));
            }
        }
        _ => {
            d.event_distance_note = Some(format!(
                "economic calendar is {} for {base}/{quote}; event distances unknown",
                input.economic.status.as_str()
            ));
        }
    }
    let mut classes = BTreeSet::new();
    if let Some(cal) = input.economic_calendar {
        for r in input
            .economic
            .causing_events
            .iter()
            .chain(input.economic.warning_events.iter())
        {
            if let Some(e) = cal.events.iter().find(|e| e.id == r.event_id) {
                classes.insert(event_class_for(e.category));
            }
        }
    }
    if shock.shock && shock.explaining_event_ids.is_empty() {
        classes.insert(EventClass::UnscheduledShock);
    }
    d.event_classes = classes.into_iter().collect();
    match (shock.last_true_range, shock.previous_atr) {
        (Some(tr), Some(atr)) if atr > Decimal::ZERO => {
            d.tr_atr_ratio = Some(tr / atr);
            d.market_condition = Some(if shock.shock {
                MarketConditionLabel::Shock
            } else {
                MarketConditionLabel::Normal
            });
        }
        _ => {
            d.market_condition_note = shock.note.clone();
        }
    }
    d
}

/// Event Gate v1 (pure). Errors on inconsistent input instead of guessing.
pub fn evaluate_event_gate_v1(
    input: &EventGateV1Input<'_>,
) -> Result<EventGateV1Assessment, EventGateV1Error> {
    validate_bars(input.daily_bars)?;
    if let Some(cal) = input.economic_calendar {
        if input.economic.calendar_sha256.as_deref() != Some(cal.sha256.as_str()) {
            return Err(EventGateV1Error::CalendarMismatch(format!(
                "calendar {} (sha256 {}) is not the version the economic assessment used ({:?})",
                cal.version, cal.sha256, input.economic.calendar_sha256
            )));
        }
    }
    let base = input.base_currency.trim().to_ascii_uppercase();
    let quote = input.quote_currency.trim().to_ascii_uppercase();
    let mut reasons: Vec<EventGateV1Reason> = Vec::new();
    let mut push = |code, decision, bot_entry_allowed, detail: String| {
        reasons.push(EventGateV1Reason {
            code,
            decision,
            bot_entry_allowed,
            detail,
        })
    };

    let mc = input.market_clock;
    match mc.availability {
        Some(Availability::Open) => {}
        Some(other) => push(
            EventGateV1ReasonCode::MarketNotOpen,
            EventDecision::Lockout,
            false,
            format!(
                "market is {} at {}: {}",
                other.as_str(),
                input.decision_time,
                mc.reason.clone().unwrap_or_default()
            ),
        ),
        None => push(
            EventGateV1ReasonCode::VenueCalendarMissing,
            EventDecision::Warning,
            false,
            format!(
                "venue calendar unavailable ({}): {}",
                mc.calendar_status,
                mc.reason.clone().unwrap_or_default()
            ),
        ),
    }

    let eco = input.economic;
    match eco.status {
        EconomicBlackoutStatus::Clear => {}
        EconomicBlackoutStatus::Lockout => push(
            EventGateV1ReasonCode::EconomicLockout,
            EventDecision::Lockout,
            false,
            eco.reason.clone(),
        ),
        EconomicBlackoutStatus::Warning => push(
            EventGateV1ReasonCode::EconomicWarning,
            EventDecision::Warning,
            true,
            eco.reason.clone(),
        ),
        EconomicBlackoutStatus::Unavailable => push(
            EventGateV1ReasonCode::EconomicCalendarUnavailable,
            EventDecision::Warning,
            false,
            eco.reason.clone(),
        ),
        EconomicBlackoutStatus::Expired => push(
            EventGateV1ReasonCode::EconomicCalendarExpired,
            EventDecision::Warning,
            false,
            eco.reason.clone(),
        ),
        EconomicBlackoutStatus::NotCovered => push(
            EventGateV1ReasonCode::EconomicCalendarNotCovered,
            EventDecision::Warning,
            false,
            eco.reason.clone(),
        ),
    }

    let shock = shock_check(input, &base, &quote);
    if shock.status != "available" {
        push(
            EventGateV1ReasonCode::ShockCheckUnavailable,
            EventDecision::Warning,
            false,
            format!(
                "shock_check_unavailable: {}",
                shock.note.clone().unwrap_or_default()
            ),
        );
    } else if shock.shock {
        let detail = format!(
            "TR {} of bar {} >= {} x ATR {} = {}",
            shock.last_true_range.unwrap_or_default(),
            shock
                .last_bar_date
                .map(|d| d.to_string())
                .unwrap_or_default(),
            input.config.shock_atr_multiple,
            shock.previous_atr.unwrap_or_default(),
            shock.threshold.unwrap_or_default()
        );
        if shock.explaining_event_ids.is_empty() {
            push(
                EventGateV1ReasonCode::PriceShockUnexplained,
                EventDecision::Lockout,
                false,
                format!("{detail}; no relevant high-impact scheduled event in that bar"),
            );
        } else {
            push(
                EventGateV1ReasonCode::PriceShockExplainedByScheduledEvent,
                EventDecision::Warning,
                true,
                format!(
                    "{detail}; explained by scheduled event(s) {}",
                    shock.explaining_event_ids.join(", ")
                ),
            );
        }
    }

    let decision = reasons
        .iter()
        .map(|r| r.decision)
        .max()
        .unwrap_or(EventDecision::Clear);
    let bot_entry_allowed = reasons.iter().all(|r| r.bot_entry_allowed);
    let dimensions = dimensions(input, &base, &quote, &shock);

    Ok(EventGateV1Assessment {
        logic_version: EVENT_GATE_V1_LOGIC_VERSION.to_string(),
        decision_time: input.decision_time,
        instrument: input.instrument.to_string(),
        base_currency: base,
        quote_currency: quote,
        decision,
        bot_entry_allowed,
        reasons,
        config_version: input.config.version.clone(),
        config_sha256: input.config.sha256.clone(),
        economic_status: eco.status,
        economic_calendar_version: eco.calendar_version.clone(),
        economic_calendar_sha256: eco.calendar_sha256.clone(),
        market_availability: mc.availability,
        market_calendar_id: mc.calendar_id.clone(),
        market_calendar_version: mc.calendar_version.clone(),
        shock,
        dimensions,
    })
}

/// Origin of an entry request evaluated against the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventGateOrigin {
    Manual,
    Bot,
    Strategy,
    Worker,
    Ai,
    Mcp,
    L2Approval,
}

impl From<AuthorizationOrigin> for EventGateOrigin {
    fn from(o: AuthorizationOrigin) -> Self {
        match o {
            AuthorizationOrigin::Manual => Self::Manual,
            AuthorizationOrigin::Bot => Self::Bot,
            AuthorizationOrigin::Worker => Self::Worker,
            AuthorizationOrigin::Ai => Self::Ai,
            AuthorizationOrigin::Mcp => Self::Mcp,
            AuthorizationOrigin::L2Approval => Self::L2Approval,
        }
    }
}

/// Gate decision as it applies to one origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginEventDecision {
    pub origin: EventGateOrigin,
    pub gate_decision: EventDecision,
    pub decision: EventDecision,
    pub entry_allowed: bool,
    /// `true` when a `LOCKOUT` was turned into a warning (manual only, `FR-BOT-29`).
    pub lockout_downgraded_to_warning: bool,
    /// The original reasons, always carried.
    pub reasons: Vec<EventGateV1Reason>,
}

/// Applies the gate to one origin. Manual orders (`FR-BOT-29`) are only warned: `LOCKOUT`
/// becomes `WARNING` and entry is allowed, with every original reason kept. No other origin
/// is ever relaxed: it gets the gate decision and the bot entry permission unchanged.
pub fn apply_event_gate_to_origin(
    assessment: &EventGateV1Assessment,
    origin: EventGateOrigin,
) -> OriginEventDecision {
    match origin {
        EventGateOrigin::Manual => OriginEventDecision {
            origin,
            gate_decision: assessment.decision,
            decision: assessment.decision.min(EventDecision::Warning),
            entry_allowed: true,
            lockout_downgraded_to_warning: assessment.decision == EventDecision::Lockout,
            reasons: assessment.reasons.clone(),
        },
        _ => OriginEventDecision {
            origin,
            gate_decision: assessment.decision,
            decision: assessment.decision,
            entry_allowed: assessment.bot_entry_allowed,
            lockout_downgraded_to_warning: false,
            reasons: assessment.reasons.clone(),
        },
    }
}
