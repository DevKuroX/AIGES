//! Pure H1-to-daily bar derivation (`FR-DATA-03`, `FR-DATA-06`, `OD-01`, `K-11`, `K-25`, `K-26`,
//! `K-27`; Batch `P0A-21`).
//!
//! No I/O, no database access, no broker D1 bars, and no calendar invention: missing-hour
//! classification delegates directly to [`explain_missing_bars_with_schedule`].

use std::collections::{BTreeMap, BTreeSet};

use aiges_domain::{
    decimal_to_canonical_text, utc_to_text, BarPriceBasis, DataQuality, Decimal, DomainError,
    DomainResult, ListingId, MarketClass, VolumeKind,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::providers::exness::{explain_missing_bars_with_schedule, ExnessGapSchedule};

/// Version identifier stamped onto every derived daily bar produced by this algorithm (`P0A-24`).
pub const DERIVED_DAILY_ALGORITHM_VERSION: &str = "derived_daily_h1_v2";
/// Legacy v1 algorithm identifier kept for parity comparison (`P0A-24` Bab 4.4).
pub const DERIVED_DAILY_ALGORITHM_VERSION_V1: &str = "derived_daily_h1_v1";
/// Explicit `quality_reason` recorded when a derived daily bar uses an untrusted-clock H1 row.
pub const DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED: &str = "received_order_untrusted";
/// Explicit calendar sentinel for crypto bars (no venue holiday calendar applies).
pub const DERIVED_CALENDAR_NOT_APPLICABLE: &str = "not_applicable";
/// Explicit calendar sentinel for schema-14 rows migrated before calendar identity was recorded.
pub const DERIVED_CALENDAR_UNKNOWN: &str = "unknown";

/// Explicit UTC day-boundary offset (`HH:MM`). Intentionally does NOT implement `Default`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DayBoundaryUtc {
    hour: u8,
    minute: u8,
}

impl DayBoundaryUtc {
    pub fn new(hour: u8, minute: u8) -> DomainResult<Self> {
        if hour >= 24 || minute >= 60 {
            return Err(DomainError::ValidationError(format!(
                "invalid UTC day boundary {hour:02}:{minute:02} (expected 00..=23:00..=59)"
            )));
        }
        Ok(Self { hour, minute })
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        let trimmed = raw.trim();
        let (h_str, m_str) = trimmed.split_once(':').ok_or_else(|| {
            DomainError::ValidationError(format!(
                "invalid day boundary '{raw}' (expected HH:MM in UTC)"
            ))
        })?;
        if h_str.len() != 2 || m_str.len() != 2 {
            return Err(DomainError::ValidationError(format!(
                "invalid day boundary '{raw}' (expected HH:MM in UTC)"
            )));
        }
        let hour: u8 = h_str.parse().map_err(|_| {
            DomainError::ValidationError(format!("invalid hour in day boundary '{raw}'"))
        })?;
        let minute: u8 = m_str.parse().map_err(|_| {
            DomainError::ValidationError(format!("invalid minute in day boundary '{raw}'"))
        })?;
        Self::new(hour, minute)
    }

    pub fn hour(self) -> u8 {
        self.hour
    }

    pub fn minute(self) -> u8 {
        self.minute
    }

    pub fn as_str(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn offset_duration(self) -> Duration {
        Duration::hours(i64::from(self.hour)) + Duration::minutes(i64::from(self.minute))
    }
}

/// Explicit weekend aggregation rule (`K-26`). Intentionally does NOT implement `Default`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeekendRule {
    /// Forex: Tue–Fri = `[D, D+1)`, Mon = `[Sun, Tue)`, Sat = anomaly (never merged).
    MergeSundayIntoMonday,
    /// Crypto: every UTC calendar day `[D, D+1)`, seven days per week.
    CalendarDay,
}

impl WeekendRule {
    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "merge_sunday_into_monday" => Ok(Self::MergeSundayIntoMonday),
            "calendar_day" => Ok(Self::CalendarDay),
            other => Err(DomainError::ValidationError(format!(
                "invalid weekend rule '{other}' (expected merge_sunday_into_monday|calendar_day)"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MergeSundayIntoMonday => "merge_sunday_into_monday",
            Self::CalendarDay => "calendar_day",
        }
    }

    /// Rejects incompatible market-class / weekend-rule pairings fail-closed (`P0A-21` Bab 4.2).
    pub fn validate_for_market_class(self, market_class: MarketClass) -> DomainResult<()> {
        match (market_class, self) {
            (MarketClass::Forex, Self::MergeSundayIntoMonday) => Ok(()),
            (MarketClass::Crypto, Self::CalendarDay) => Ok(()),
            (other, rule) => Err(DomainError::ValidationError(format!(
                "incompatible weekend_rule '{}' for market_class '{}'",
                rule.as_str(),
                other.as_str()
            ))),
        }
    }
}

/// One stored H1 observation version fed into pure derivation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct H1BarVersionInput {
    pub observation_id: i64,
    pub corrects: Option<i64>,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Option<Decimal>,
    pub volume: Option<Decimal>,
    pub volume_kind: Option<VolumeKind>,
    pub data_quality: DataQuality,
    pub received_at: DateTime<Utc>,
    pub available_at: Option<DateTime<Utc>>,
}

/// A forex H1 bar falling on Saturday (never silently merged, `P0A-21` Bab 4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaturdayAnomaly {
    pub observation_id: i64,
    pub period_start: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
}

/// One version of a derived daily bar for a single `(trade_date, price_basis)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedDailyBarVersion {
    pub trade_date: NaiveDate,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub day_boundary_utc: DayBoundaryUtc,
    pub weekend_rule: WeekendRule,
    pub algorithm_version: String,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Option<Decimal>,
    pub volume: Option<Decimal>,
    pub volume_kind: Option<VolumeKind>,
    pub null_reasons: Vec<String>,
    pub data_quality: DataQuality,
    pub quality_reason: Option<String>,
    pub input_bar_count: usize,
    pub expected_slot_count: usize,
    pub missing_hours_utc: Vec<DateTime<Utc>>,
    pub gap_basis: Option<String>,
    pub input_hash_sha256: String,
    pub input_observation_ids: Vec<i64>,
    pub received_at: DateTime<Utc>,
    pub available_at: DateTime<Utc>,
}

impl DerivedDailyBarVersion {
    /// Fail-closed quality gate matching `DailyBar::has_data_quality_block`.
    pub fn has_data_quality_block(&self) -> bool {
        self.data_quality != DataQuality::Fresh
    }
}

/// Ordered version chain for a single `(trade_date, price_basis)` key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedDailyVersionChain {
    pub trade_date: NaiveDate,
    pub price_basis: BarPriceBasis,
    pub versions: Vec<DerivedDailyBarVersion>,
}

/// Full output of [`derive_daily_bars_from_h1_versions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedDailyAggregationReport {
    pub series: Vec<DerivedDailyVersionChain>,
    pub saturday_anomalies: Vec<SaturdayAnomaly>,
    pub days_without_bar_explained: usize,
    pub days_without_bar_unexplained: usize,
    pub open_days_skipped: usize,
    pub rejected_unclosed_h1_inputs: usize,
    pub h1_inputs_used_per_basis: BTreeMap<String, usize>,
}

/// Computes the deterministic SHA-256 hash of a derived daily bar's identity and usable inputs.
/// Intentionally excludes `observation_id`, `received_at`, `recorded_at`, and `raw_artifact_id`.
#[allow(clippy::too_many_arguments)]
pub fn compute_derived_input_hash(
    listing_id: &ListingId,
    trade_date: NaiveDate,
    price_basis: BarPriceBasis,
    day_boundary_utc: DayBoundaryUtc,
    weekend_rule: WeekendRule,
    algorithm_version: &str,
    usable_inputs_sorted: &[&H1BarVersionInput],
) -> String {
    let mut hasher = Sha256::new();
    let feed_opt = |h: &mut Sha256, opt: Option<&str>| match opt {
        Some(v) => {
            h.update([1u8]);
            h.update((v.len() as u32).to_be_bytes());
            h.update(v.as_bytes());
        }
        None => h.update([0u8]),
    };
    hasher.update(b"aiges-derived-daily-inputs-v1\0");
    for part in [
        listing_id.as_str(),
        &trade_date.to_string(),
        price_basis.as_str(),
        &day_boundary_utc.as_str(),
        weekend_rule.as_str(),
        algorithm_version,
    ] {
        hasher.update((part.len() as u32).to_be_bytes());
        hasher.update(part.as_bytes());
    }
    hasher.update((usable_inputs_sorted.len() as u64).to_be_bytes());
    for inp in usable_inputs_sorted {
        let ps = utc_to_text(&inp.period_start);
        let pe = utc_to_text(&inp.period_end);
        let av = inp.available_at.as_ref().map(utc_to_text);
        let o = inp.open.as_ref().map(decimal_to_canonical_text);
        let hi = inp.high.as_ref().map(decimal_to_canonical_text);
        let lo = inp.low.as_ref().map(decimal_to_canonical_text);
        let c = inp.close.as_ref().map(decimal_to_canonical_text);
        let v = inp.volume.as_ref().map(decimal_to_canonical_text);
        let vk = inp.volume_kind.map(|k| k.as_str());
        let dq = inp.data_quality.as_str();
        for s in [ps.as_str(), pe.as_str(), inp.price_basis.as_str(), dq] {
            hasher.update((s.len() as u32).to_be_bytes());
            hasher.update(s.as_bytes());
        }
        feed_opt(&mut hasher, av.as_deref());
        feed_opt(&mut hasher, o.as_deref());
        feed_opt(&mut hasher, hi.as_deref());
        feed_opt(&mut hasher, lo.as_deref());
        feed_opt(&mut hasher, c.as_deref());
        feed_opt(&mut hasher, v.as_deref());
        feed_opt(&mut hasher, vk);
    }
    hex::encode(hasher.finalize())
}

fn day_window(
    trade_date: NaiveDate,
    day_boundary_utc: DayBoundaryUtc,
    weekend_rule: WeekendRule,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let start_date = if weekend_rule == WeekendRule::MergeSundayIntoMonday
        && trade_date.weekday() == Weekday::Mon
    {
        trade_date - Duration::days(1)
    } else {
        trade_date
    };
    let offset = day_boundary_utc.offset_duration();
    let window_start = start_date.and_hms_opt(0, 0, 0).unwrap().and_utc() + offset;
    let window_end = (trade_date + Duration::days(1))
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        + offset;
    (window_start, window_end)
}

#[allow(clippy::too_many_arguments)]
fn aggregate_snapshot(
    listing_id: &ListingId,
    trade_date: NaiveDate,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    price_basis: BarPriceBasis,
    day_boundary_utc: DayBoundaryUtc,
    weekend_rule: WeekendRule,
    algorithm_version: &str,
    gap_schedule: Option<&ExnessGapSchedule>,
    active_by_start: &BTreeMap<DateTime<Utc>, &H1BarVersionInput>,
    meragukan_obs_ids: &BTreeSet<i64>,
    received_at_override: Option<DateTime<Utc>>,
) -> Option<DerivedDailyBarVersion> {
    let mut usable: Vec<&H1BarVersionInput> = Vec::new();
    let mut unusable_slots: BTreeSet<DateTime<Utc>> = BTreeSet::new();
    for bar in active_by_start.values() {
        match bar.data_quality {
            DataQuality::Fresh | DataQuality::Gap => usable.push(*bar),
            _ => {
                unusable_slots.insert(bar.period_start);
            }
        }
    }
    if usable.is_empty() {
        return None;
    }
    usable.sort_by_key(|b| (b.period_start, b.observation_id));
    let usable_slots: BTreeSet<DateTime<Utc>> = usable.iter().map(|b| b.period_start).collect();

    let mut null_reasons: Vec<String> = Vec::new();
    let open = match usable[0].open {
        Some(v) => Some(v),
        None => {
            null_reasons.push("open_missing_in_first_h1".to_string());
            None
        }
    };
    let high = if usable.iter().any(|b| b.high.is_none()) {
        null_reasons.push("high_missing_in_h1".to_string());
        None
    } else {
        usable.iter().filter_map(|b| b.high).max()
    };
    let low = if usable.iter().any(|b| b.low.is_none()) {
        null_reasons.push("low_missing_in_h1".to_string());
        None
    } else {
        usable.iter().filter_map(|b| b.low).min()
    };
    let close = match usable.last().and_then(|b| b.close) {
        Some(v) => Some(v),
        None => {
            null_reasons.push("close_missing_in_last_h1".to_string());
            None
        }
    };

    let (volume, volume_kind) = if usable.iter().any(|b| b.volume.is_none()) {
        null_reasons.push("volume_missing_in_h1".to_string());
        (None, None)
    } else if usable.iter().any(|b| b.volume_kind.is_none()) {
        null_reasons.push("volume_kind_missing_in_h1".to_string());
        (None, None)
    } else {
        let kinds: BTreeSet<VolumeKind> = usable.iter().filter_map(|b| b.volume_kind).collect();
        if kinds.len() == 1 {
            let sum = usable
                .iter()
                .filter_map(|b| b.volume)
                .fold(Decimal::ZERO, |acc, v| acc + v);
            (Some(sum), kinds.into_iter().next())
        } else {
            null_reasons.push("volume_mixed_kind".to_string());
            (None, None)
        }
    };

    // Walk every hourly slot in [window_start, window_end).
    let step = Duration::hours(1);
    let mut expected_slot_count = 0usize;
    let mut missing_hours: BTreeSet<DateTime<Utc>> = unusable_slots.clone();
    let mut gap_bases: BTreeSet<String> = BTreeSet::new();
    let mut cur = window_start;
    let mut range_start: Option<DateTime<Utc>> = None;

    let mut flush_range =
        |r_start: DateTime<Utc>, r_end: DateTime<Utc>| match explain_missing_bars_with_schedule(
            r_start,
            r_end,
            step,
            gap_schedule,
        ) {
            Some(basis) => {
                for tok in basis.split(',').filter(|s| !s.is_empty()) {
                    gap_bases.insert(tok.to_string());
                }
            }
            None => {
                let mut added_any = false;
                let mut h = r_start;
                while h < r_end {
                    if explain_missing_bars_with_schedule(h, h + step, step, gap_schedule).is_none()
                    {
                        missing_hours.insert(h);
                        added_any = true;
                    }
                    h += step;
                }
                if !added_any {
                    let mut h = r_start;
                    while h < r_end {
                        missing_hours.insert(h);
                        h += step;
                    }
                }
            }
        };

    while cur < window_end {
        expected_slot_count += 1;
        let is_empty = !usable_slots.contains(&cur) && !unusable_slots.contains(&cur);
        match (is_empty, range_start) {
            (true, None) => range_start = Some(cur),
            (false, Some(rs)) => {
                flush_range(rs, cur);
                range_start = None;
            }
            _ => {}
        }
        cur += step;
    }
    if let Some(rs) = range_start {
        flush_range(rs, window_end);
    }

    let has_untrusted = usable
        .iter()
        .any(|b| meragukan_obs_ids.contains(&b.observation_id));
    let (data_quality, quality_reason) = if has_untrusted {
        (
            DataQuality::Invalid,
            Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED.to_string()),
        )
    } else if !missing_hours.is_empty() {
        (DataQuality::Gap, None)
    } else {
        (DataQuality::Fresh, None)
    };
    let gap_basis = if gap_bases.is_empty() {
        None
    } else {
        Some(gap_bases.into_iter().collect::<Vec<_>>().join(","))
    };
    let input_hash_sha256 = compute_derived_input_hash(
        listing_id,
        trade_date,
        price_basis,
        day_boundary_utc,
        weekend_rule,
        algorithm_version,
        &usable,
    );
    let mut input_observation_ids: Vec<i64> = usable.iter().map(|b| b.observation_id).collect();
    input_observation_ids.sort_unstable();
    let received_at = match received_at_override {
        Some(ts) => ts,
        None => usable
            .iter()
            .map(|b| b.received_at)
            .max()
            .expect("usable is non-empty"),
    };
    let available_at = usable
        .iter()
        .map(|b| b.available_at.unwrap_or(b.period_end).max(b.period_end))
        .chain(std::iter::once(window_end))
        .max()
        .expect("window_end is always present");

    Some(DerivedDailyBarVersion {
        trade_date,
        period_start: window_start,
        period_end: window_end,
        price_basis,
        day_boundary_utc,
        weekend_rule,
        algorithm_version: algorithm_version.to_string(),
        open,
        high,
        low,
        close,
        volume,
        volume_kind,
        null_reasons,
        data_quality,
        quality_reason,
        input_bar_count: usable.len(),
        expected_slot_count,
        missing_hours_utc: missing_hours.into_iter().collect(),
        gap_basis,
        input_hash_sha256,
        input_observation_ids,
        received_at,
        available_at,
    })
}

/// Derives daily bar version chains from H1 observation versions for one listing without any
/// previously stored first-version inputs.
#[allow(clippy::too_many_arguments)]
pub fn derive_daily_bars_from_h1_versions(
    listing_id: &ListingId,
    market_class: MarketClass,
    day_boundary_utc: DayBoundaryUtc,
    weekend_rule: WeekendRule,
    algorithm_version: &str,
    gap_schedule: Option<&ExnessGapSchedule>,
    now_utc: DateTime<Utc>,
    inputs: &[H1BarVersionInput],
) -> DomainResult<DerivedDailyAggregationReport> {
    derive_daily_bars_with_stored_v1(
        listing_id,
        market_class,
        day_boundary_utc,
        weekend_rule,
        algorithm_version,
        gap_schedule,
        now_utc,
        inputs,
        &BTreeMap::new(),
    )
}

/// Derives daily bar version chains using `observation_id` ordering and listing-wide clock-order
/// validation (`P0A-24` Bab 4.3).
///
/// `stored_first_version_inputs` maps each already-stored `(trade_date, price_basis)` to the H1
/// `observation_id`s belonging to its first daily version. Any `corrects IS NULL` row outside that
/// set is treated as a late H1 arrival and never leaks into versions before its `received_at`.
#[allow(clippy::too_many_arguments)]
pub fn derive_daily_bars_with_stored_v1(
    listing_id: &ListingId,
    market_class: MarketClass,
    day_boundary_utc: DayBoundaryUtc,
    weekend_rule: WeekendRule,
    algorithm_version: &str,
    gap_schedule: Option<&ExnessGapSchedule>,
    now_utc: DateTime<Utc>,
    inputs: &[H1BarVersionInput],
    stored_first_version_inputs: &BTreeMap<(NaiveDate, BarPriceBasis), BTreeSet<i64>>,
) -> DomainResult<DerivedDailyAggregationReport> {
    weekend_rule.validate_for_market_class(market_class)?;
    if day_boundary_utc.minute() != 0 {
        return Err(DomainError::ValidationError(format!(
            "day boundary {} is not on a whole hour, so H1 bars would straddle it",
            day_boundary_utc.as_str()
        )));
    }
    let boundary_offset = day_boundary_utc.offset_duration();

    // Precompute suspicious clock rows across the ENTIRE listing (all days, bid and ask) ordered
    // by `observation_id ASC` (`P0A-24` Bab 4.3).
    let mut by_obs: Vec<&H1BarVersionInput> = inputs.iter().collect();
    by_obs.sort_by_key(|b| b.observation_id);
    let mut suspicious_clock_obs: BTreeSet<i64> = BTreeSet::new();
    let mut max_received_before: Option<DateTime<Utc>> = None;
    for r in by_obs {
        let went_back = max_received_before.is_some_and(|m| r.received_at < m);
        let before_end = r.received_at < r.period_end;
        if went_back || before_end {
            suspicious_clock_obs.insert(r.observation_id);
        }
        max_received_before =
            Some(max_received_before.map_or(r.received_at, |m| m.max(r.received_at)));
    }

    let mut saturday_anomalies: Vec<SaturdayAnomaly> = Vec::new();
    let mut rejected_unclosed_h1_inputs = 0usize;
    let mut buckets: BTreeMap<(NaiveDate, BarPriceBasis), Vec<&H1BarVersionInput>> =
        BTreeMap::new();

    for inp in inputs {
        if inp.period_end > now_utc {
            rejected_unclosed_h1_inputs += 1;
            continue;
        }
        let raw_date = (inp.period_start - boundary_offset).date_naive();
        let trade_date = match weekend_rule {
            WeekendRule::MergeSundayIntoMonday => match raw_date.weekday() {
                Weekday::Sat => {
                    saturday_anomalies.push(SaturdayAnomaly {
                        observation_id: inp.observation_id,
                        period_start: inp.period_start,
                        price_basis: inp.price_basis,
                    });
                    continue;
                }
                Weekday::Sun => raw_date + Duration::days(1),
                _ => raw_date,
            },
            WeekendRule::CalendarDay => raw_date,
        };
        buckets
            .entry((trade_date, inp.price_basis))
            .or_default()
            .push(inp);
    }
    saturday_anomalies.sort_by_key(|a| (a.period_start, a.price_basis, a.observation_id));

    let mut series: Vec<DerivedDailyVersionChain> = Vec::new();
    let mut open_days_skipped = 0usize;
    let mut h1_inputs_used_per_basis: BTreeMap<String, usize> = BTreeMap::new();
    let mut emitted_dates_by_basis: BTreeMap<BarPriceBasis, BTreeSet<NaiveDate>> = BTreeMap::new();

    for ((trade_date, price_basis), rows) in buckets {
        let (window_start, window_end) = day_window(trade_date, day_boundary_utc, weekend_rule);
        if window_end > now_utc {
            open_days_skipped += 1;
            continue;
        }

        let stored_v1_set = stored_first_version_inputs.get(&(trade_date, price_basis));
        let mut v1_initial: Vec<&H1BarVersionInput> = Vec::new();
        let mut non_v1_rows: Vec<&H1BarVersionInput> = Vec::new();
        let mut late_h1_obs_ids: BTreeSet<i64> = BTreeSet::new();
        let mut late_h1_rec_by_hour: BTreeMap<DateTime<Utc>, DateTime<Utc>> = BTreeMap::new();

        for r in &rows {
            if r.corrects.is_none() {
                if stored_v1_set.is_none_or(|s| s.contains(&r.observation_id)) {
                    v1_initial.push(*r);
                } else {
                    late_h1_obs_ids.insert(r.observation_id);
                    late_h1_rec_by_hour
                        .entry(r.period_start)
                        .and_modify(|prev| *prev = (*prev).min(r.received_at))
                        .or_insert(r.received_at);
                    non_v1_rows.push(*r);
                }
            } else {
                non_v1_rows.push(*r);
            }
        }
        v1_initial.sort_by_key(|b| (b.period_start, b.observation_id));

        let meragukan_obs_ids: BTreeSet<i64> = rows
            .iter()
            .filter(|r| {
                (r.corrects.is_some() || late_h1_obs_ids.contains(&r.observation_id))
                    && suspicious_clock_obs.contains(&r.observation_id)
            })
            .map(|r| r.observation_id)
            .collect();

        let mut v1_active: BTreeMap<DateTime<Utc>, &H1BarVersionInput> = BTreeMap::new();
        for r in &v1_initial {
            v1_active
                .entry(r.period_start)
                .and_modify(|cur| {
                    if r.observation_id > cur.observation_id {
                        *cur = *r;
                    }
                })
                .or_insert(*r);
        }

        let mut versions: Vec<DerivedDailyBarVersion> = Vec::new();
        if let Some(v1) = aggregate_snapshot(
            listing_id,
            trade_date,
            window_start,
            window_end,
            price_basis,
            day_boundary_utc,
            weekend_rule,
            algorithm_version,
            gap_schedule,
            &v1_active,
            &meragukan_obs_ids,
            None,
        ) {
            versions.push(v1);
        }

        // Compute visibility instant for every late H1 and correction row (`P0A-24` Bab 4.3).
        let visible_rows: Vec<(DateTime<Utc>, &H1BarVersionInput)> = non_v1_rows
            .into_iter()
            .map(|r| {
                let visible_from = late_h1_rec_by_hour
                    .get(&r.period_start)
                    .map_or(r.received_at, |&late_rec| r.received_at.max(late_rec));
                (visible_from, r)
            })
            .collect();
        let event_times: BTreeSet<DateTime<Utc>> =
            visible_rows.iter().map(|(vis, _)| *vis).collect();

        for t in event_times {
            let mut active = v1_active.clone();
            for &(vis, r) in &visible_rows {
                if vis <= t {
                    active
                        .entry(r.period_start)
                        .and_modify(|cur| {
                            if r.observation_id > cur.observation_id {
                                *cur = r;
                            }
                        })
                        .or_insert(r);
                }
            }
            if let Some(cand) = aggregate_snapshot(
                listing_id,
                trade_date,
                window_start,
                window_end,
                price_basis,
                day_boundary_utc,
                weekend_rule,
                algorithm_version,
                gap_schedule,
                &active,
                &meragukan_obs_ids,
                Some(t),
            ) {
                let changed = versions
                    .last()
                    .map(|prev| {
                        prev.input_hash_sha256 != cand.input_hash_sha256
                            || prev.data_quality != cand.data_quality
                            || prev.quality_reason != cand.quality_reason
                    })
                    .unwrap_or(true);
                if changed {
                    versions.push(cand);
                }
            }
        }

        if let Some(latest) = versions.last() {
            *h1_inputs_used_per_basis
                .entry(price_basis.as_str().to_string())
                .or_insert(0) += latest.input_bar_count;
            emitted_dates_by_basis
                .entry(price_basis)
                .or_default()
                .insert(trade_date);
            series.push(DerivedDailyVersionChain {
                trade_date,
                price_basis,
                versions,
            });
        }
    }

    // Count days without any bar from each basis's first bar to the last ended day, so data that
    // stopped arriving is reported too.
    let mut days_without_bar_explained = 0usize;
    let mut days_without_bar_unexplained = 0usize;
    let step = Duration::hours(1);
    for dates in emitted_dates_by_basis.values() {
        let Some(&first_date) = dates.first() else {
            continue;
        };
        for d in first_date.iter_days() {
            let (ws, we) = day_window(d, day_boundary_utc, weekend_rule);
            if we > now_utc {
                break;
            }
            let is_weekend = matches!(d.weekday(), Weekday::Sat | Weekday::Sun);
            if dates.contains(&d)
                || (weekend_rule == WeekendRule::MergeSundayIntoMonday && is_weekend)
            {
                continue;
            }
            if explain_missing_bars_with_schedule(ws, we, step, gap_schedule).is_some() {
                days_without_bar_explained += 1;
            } else {
                days_without_bar_unexplained += 1;
            }
        }
    }

    Ok(DerivedDailyAggregationReport {
        series,
        saturday_anomalies,
        days_without_bar_explained,
        days_without_bar_unexplained,
        open_days_skipped,
        rejected_unclosed_h1_inputs,
        h1_inputs_used_per_basis,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::load_venue_holidays_config_from_str;
    use chrono::NaiveDate;
    use rust_decimal_macros::dec;

    use crate::providers::exness::HistoricalGapCalendar;

    fn ts(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn fx_listing() -> ListingId {
        ListingId::new("EXNESS_FX:EURUSD").unwrap()
    }

    fn crypto_listing() -> ListingId {
        ListingId::new("BINANCE_SPOT:BTCUSD").unwrap()
    }

    fn fx_schedule_2024() -> ExnessGapSchedule {
        let cfg = load_venue_holidays_config_from_str(include_str!(
            "../../../config/venue_calendar.exness_v0_3.toml"
        ))
        .expect("committed venue calendar v0.3 config must load");
        ExnessGapSchedule::Historical(HistoricalGapCalendar::from_venue_calendar_config(
            "EURUSD", &cfg,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn h1(
        id: i64,
        corrects: Option<i64>,
        start: &str,
        basis: BarPriceBasis,
        o: Decimal,
        h: Decimal,
        l: Decimal,
        c: Decimal,
        vol: Option<Decimal>,
        vk: Option<VolumeKind>,
        dq: DataQuality,
        received: &str,
    ) -> H1BarVersionInput {
        let ps = ts(start);
        let pe = ps + Duration::hours(1);
        H1BarVersionInput {
            observation_id: id,
            corrects,
            period_start: ps,
            period_end: pe,
            price_basis: basis,
            open: Some(o),
            high: Some(h),
            low: Some(l),
            close: Some(c),
            volume: vol,
            volume_kind: vk,
            data_quality: dq,
            received_at: ts(received),
            available_at: Some(pe),
        }
    }

    fn full_day_hours(
        base_id: i64,
        date: &str,
        hours: std::ops::Range<u32>,
        basis: BarPriceBasis,
        received: &str,
    ) -> Vec<H1BarVersionInput> {
        let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
        hours
            .enumerate()
            .map(|(i, hr)| {
                let start = d.and_hms_opt(hr, 0, 0).unwrap().and_utc();
                let o = dec!(1.1000) + Decimal::new(i as i64, 4);
                let h = o + dec!(0.0050);
                let l = o - dec!(0.0020);
                let c = o + dec!(0.0010);
                H1BarVersionInput {
                    observation_id: base_id + i as i64,
                    corrects: None,
                    period_start: start,
                    period_end: start + Duration::hours(1),
                    price_basis: basis,
                    open: Some(o),
                    high: Some(h),
                    low: Some(l),
                    close: Some(c),
                    volume: Some(dec!(10)),
                    volume_kind: Some(VolumeKind::Tick),
                    data_quality: DataQuality::Fresh,
                    received_at: ts(received),
                    available_at: Some(start + Duration::hours(1)),
                }
            })
            .collect()
    }

    #[test]
    fn boundary_and_weekend_rule_validation_rejects_bad_combinations() {
        assert!(DayBoundaryUtc::parse("24:00").is_err());
        assert!(DayBoundaryUtc::parse("0:00").is_err());
        assert_eq!(DayBoundaryUtc::parse("00:00").unwrap().as_str(), "00:00");
        assert!(WeekendRule::parse("unknown").is_err());
        assert!(WeekendRule::CalendarDay
            .validate_for_market_class(MarketClass::Forex)
            .is_err());
        assert!(WeekendRule::MergeSundayIntoMonday
            .validate_for_market_class(MarketClass::Crypto)
            .is_err());
        assert!(WeekendRule::MergeSundayIntoMonday
            .validate_for_market_class(MarketClass::Equity)
            .is_err());
    }

    #[test]
    fn criterion_1_and_m4_m5_manual_ohlc_sorted_by_time_and_bid_ask_separate() {
        let mut inputs = full_day_hours(
            1,
            "2024-06-04",
            0..24,
            BarPriceBasis::Bid,
            "2024-06-05T00:00:00Z",
        );
        inputs.extend(full_day_hours(
            100,
            "2024-06-04",
            0..24,
            BarPriceBasis::Ask,
            "2024-06-05T00:00:00Z",
        ));
        // Shift Ask prices so mixing Bid/Ask is immediately obvious.
        for b in inputs
            .iter_mut()
            .filter(|b| b.price_basis == BarPriceBasis::Ask)
        {
            b.open = b.open.map(|v| v + dec!(0.1000));
            b.high = b.high.map(|v| v + dec!(0.1000));
            b.low = b.low.map(|v| v + dec!(0.1000));
            b.close = b.close.map(|v| v + dec!(0.1000));
        }
        // Reverse both slice order and observation_ids to catch M4 (row order vs period_start order).
        for (i, b) in inputs
            .iter_mut()
            .filter(|b| b.price_basis == BarPriceBasis::Bid)
            .enumerate()
        {
            b.observation_id = 50 - i as i64;
        }
        inputs.reverse();

        let rep = derive_daily_bars_from_h1_versions(
            &fx_listing(),
            MarketClass::Forex,
            DayBoundaryUtc::parse("00:00").unwrap(),
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&fx_schedule_2024()),
            ts("2024-06-10T00:00:00Z"),
            &inputs,
        )
        .unwrap();
        assert_eq!(rep.series.len(), 2);
        let bid = &rep
            .series
            .iter()
            .find(|s| s.price_basis == BarPriceBasis::Bid)
            .unwrap()
            .versions[0];
        let ask = &rep
            .series
            .iter()
            .find(|s| s.price_basis == BarPriceBasis::Ask)
            .unwrap()
            .versions[0];
        assert_eq!(bid.open, Some(dec!(1.1000)));
        assert_eq!(bid.close, Some(dec!(1.1033)));
        assert_eq!(bid.high, Some(dec!(1.1073)));
        assert_eq!(bid.low, Some(dec!(1.0980)));
        assert_eq!(bid.volume, Some(dec!(240)));
        assert_eq!(bid.volume_kind, Some(VolumeKind::Tick));
        assert_eq!(bid.data_quality, DataQuality::Fresh);
        assert_eq!(bid.input_bar_count, 24);
        assert_eq!(ask.open, Some(dec!(1.2000)));
        assert_eq!(ask.close, Some(dec!(1.2033)));
        assert_eq!(bid.input_observation_ids.len(), 24);
    }

    #[test]
    fn criterion_3_and_m1_m2_forex_merges_sunday_crypto_keeps_seven_days_and_saturday_anomaly() {
        let mut fx_inputs = full_day_hours(
            1,
            "2024-11-03",
            22..24,
            BarPriceBasis::Bid,
            "2024-11-05T00:00:00Z",
        );
        fx_inputs.extend(full_day_hours(
            10,
            "2024-11-04",
            0..24,
            BarPriceBasis::Bid,
            "2024-11-05T00:00:00Z",
        ));
        // Saturday anomaly (must NOT become a Saturday bar or merge into Monday).
        fx_inputs.push(h1(
            999,
            None,
            "2024-11-02T12:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.2),
            dec!(1.3),
            dec!(1.1),
            dec!(1.25),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-11-05T00:00:00Z",
        ));

        let fx_rep = derive_daily_bars_from_h1_versions(
            &fx_listing(),
            MarketClass::Forex,
            DayBoundaryUtc::parse("00:00").unwrap(),
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&fx_schedule_2024()),
            ts("2024-11-10T00:00:00Z"),
            &fx_inputs,
        )
        .unwrap();
        assert_eq!(fx_rep.series.len(), 1);
        assert_eq!(
            fx_rep.series[0].trade_date,
            NaiveDate::from_ymd_opt(2024, 11, 4).unwrap()
        );
        assert_eq!(fx_rep.series[0].versions[0].input_bar_count, 26);
        assert_eq!(
            fx_rep.series[0].versions[0].data_quality,
            DataQuality::Fresh
        );
        assert_eq!(fx_rep.saturday_anomalies.len(), 1);
        assert_eq!(fx_rep.saturday_anomalies[0].observation_id, 999);

        // Crypto: 7 full days (Mon..Sun 2024-11-04..=2024-11-10).
        let mut c_inputs = Vec::new();
        let mut id = 1;
        for d in 4..=10 {
            c_inputs.extend(full_day_hours(
                id,
                &format!("2024-11-{d:02}"),
                0..24,
                BarPriceBasis::Last,
                "2024-11-12T00:00:00Z",
            ));
            id += 100;
        }
        let c_rep = derive_daily_bars_from_h1_versions(
            &crypto_listing(),
            MarketClass::Crypto,
            DayBoundaryUtc::parse("00:00").unwrap(),
            WeekendRule::CalendarDay,
            DERIVED_DAILY_ALGORITHM_VERSION,
            None,
            ts("2024-11-12T00:00:00Z"),
            &c_inputs,
        )
        .unwrap();
        assert_eq!(c_rep.series.len(), 7);
        assert!(c_rep
            .series
            .iter()
            .all(|s| s.versions[0].data_quality == DataQuality::Fresh
                && s.versions[0].input_bar_count == 24));
        assert!(c_rep.saturday_anomalies.is_empty());
    }

    #[test]
    fn m3_shifted_day_boundary_assigns_boundary_hours_correctly() {
        let mut inputs = full_day_hours(
            1,
            "2024-06-04",
            1..24,
            BarPriceBasis::Last,
            "2024-06-06T00:00:00Z",
        );
        inputs.push(h1(
            100,
            None,
            "2024-06-05T00:00:00Z",
            BarPriceBasis::Last,
            dec!(2.0),
            dec!(2.5),
            dec!(1.9),
            dec!(2.4),
            Some(dec!(5)),
            Some(VolumeKind::Exchange),
            DataQuality::Fresh,
            "2024-06-06T00:00:00Z",
        ));
        let rep = derive_daily_bars_from_h1_versions(
            &crypto_listing(),
            MarketClass::Crypto,
            DayBoundaryUtc::parse("01:00").unwrap(),
            WeekendRule::CalendarDay,
            DERIVED_DAILY_ALGORITHM_VERSION,
            None,
            ts("2024-06-10T00:00:00Z"),
            &inputs,
        )
        .unwrap();
        assert_eq!(rep.series.len(), 1);
        assert_eq!(
            rep.series[0].trade_date,
            NaiveDate::from_ymd_opt(2024, 6, 4).unwrap()
        );
        assert_eq!(rep.series[0].versions[0].input_bar_count, 24);
        assert_eq!(rep.series[0].versions[0].close, Some(dec!(2.4)));
        assert_eq!(rep.series[0].versions[0].data_quality, DataQuality::Fresh);
    }

    #[test]
    fn criterion_2_and_5_m6_m7_m8_m9_m12_m13_version_replay_open_day_gap_null_and_mixed_volume() {
        // Open day skipped (M6) + unclosed H1 rejected.
        let mut open_inputs = full_day_hours(
            1,
            "2024-06-04",
            0..12,
            BarPriceBasis::Last,
            "2024-06-04T12:00:00Z",
        );
        open_inputs.push(h1(
            50,
            None,
            "2024-06-04T12:00:00Z",
            BarPriceBasis::Last,
            dec!(1),
            dec!(2),
            dec!(1),
            dec!(2),
            None,
            None,
            DataQuality::Fresh,
            "2024-06-04T12:30:00Z",
        ));
        let open_rep = derive_daily_bars_from_h1_versions(
            &crypto_listing(),
            MarketClass::Crypto,
            DayBoundaryUtc::parse("00:00").unwrap(),
            WeekendRule::CalendarDay,
            DERIVED_DAILY_ALGORITHM_VERSION,
            None,
            ts("2024-06-04T12:30:00Z"),
            &open_inputs,
        )
        .unwrap();
        assert!(open_rep.series.is_empty());
        assert_eq!(open_rep.open_days_skipped, 1);
        assert_eq!(open_rep.rejected_unclosed_h1_inputs, 1);

        // Missing hour (M9) + unusable quality + NULL open (M12) + mixed volume_kind (M13) + correction replay (M8) + late available_at (M7).
        let mut inputs = full_day_hours(
            1,
            "2024-06-04",
            0..23,
            BarPriceBasis::Last,
            "2024-06-05T00:00:00Z",
        );
        inputs[0].open = None;
        inputs[1].volume_kind = Some(VolumeKind::Exchange);
        inputs[2].data_quality = DataQuality::Invalid;
        inputs[3].available_at = Some(ts("2024-06-05T03:00:00Z"));
        // Correction to bar 0 arriving at 2024-06-06T00:00:00Z.
        let mut corr = inputs[0].clone();
        corr.observation_id = 500;
        corr.corrects = Some(1);
        corr.open = Some(dec!(1.5555));
        corr.received_at = ts("2024-06-06T00:00:00Z");
        inputs.push(corr);

        let rep = derive_daily_bars_from_h1_versions(
            &crypto_listing(),
            MarketClass::Crypto,
            DayBoundaryUtc::parse("00:00").unwrap(),
            WeekendRule::CalendarDay,
            DERIVED_DAILY_ALGORITHM_VERSION,
            None,
            ts("2024-06-10T00:00:00Z"),
            &inputs,
        )
        .unwrap();
        assert_eq!(rep.series.len(), 1);
        assert_eq!(rep.series[0].versions.len(), 2);
        let v1 = &rep.series[0].versions[0];
        let v2 = &rep.series[0].versions[1];
        assert_eq!(v1.open, None);
        assert!(v1.null_reasons.iter().any(|r| r.contains("open")));
        assert_eq!(v1.volume, None);
        assert_eq!(v1.volume_kind, None);
        assert!(v1.null_reasons.iter().any(|r| r.contains("volume")));
        assert_eq!(v1.data_quality, DataQuality::Gap);
        assert_eq!(
            v1.missing_hours_utc,
            vec![ts("2024-06-04T02:00:00Z"), ts("2024-06-04T23:00:00Z")]
        );
        assert_eq!(v1.available_at, ts("2024-06-05T03:00:00Z"));
        assert_eq!(v2.open, Some(dec!(1.5555)));
        assert_eq!(v2.received_at, ts("2024-06-06T00:00:00Z"));
        assert_ne!(v1.input_hash_sha256, v2.input_hash_sha256);
    }

    #[test]
    fn m10_and_m15_input_hash_excludes_observation_id_and_covers_every_field() {
        let base = h1(
            1,
            None,
            "2024-06-04T00:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.2),
            dec!(1.0),
            dec!(1.15),
            Some(dec!(10)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-05T00:00:00Z",
        );
        let h_base = compute_derived_input_hash(
            &fx_listing(),
            NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
            BarPriceBasis::Bid,
            DayBoundaryUtc::parse("00:00").unwrap(),
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            &[&base],
        );
        let mut diff_obs_id = base.clone();
        diff_obs_id.observation_id = 999_999;
        diff_obs_id.received_at = ts("2026-01-01T00:00:00Z");
        assert_eq!(
            h_base,
            compute_derived_input_hash(
                &fx_listing(),
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Bid,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                DERIVED_DAILY_ALGORITHM_VERSION,
                &[&diff_obs_id],
            )
        );
        // Every content field changes the hash.
        let mut edits: Vec<(&str, H1BarVersionInput)> = Vec::new();
        let mut e = base.clone();
        e.period_start += Duration::hours(1);
        edits.push(("period_start", e));
        let mut e = base.clone();
        e.period_end += Duration::hours(1);
        edits.push(("period_end", e));
        let mut e = base.clone();
        e.available_at = None;
        edits.push(("available_at", e));
        let mut e = base.clone();
        e.price_basis = BarPriceBasis::Ask;
        edits.push(("price_basis", e));
        let mut e = base.clone();
        e.open = Some(dec!(1.11));
        edits.push(("open", e));
        let mut e = base.clone();
        e.high = Some(dec!(1.21));
        edits.push(("high", e));
        let mut e = base.clone();
        e.low = Some(dec!(1.01));
        edits.push(("low", e));
        let mut e = base.clone();
        e.close = Some(dec!(1.16));
        edits.push(("close", e));
        let mut e = base.clone();
        e.volume = Some(dec!(11));
        edits.push(("volume", e));
        let mut e = base.clone();
        e.volume_kind = Some(VolumeKind::Exchange);
        edits.push(("volume_kind", e));
        let mut e = base.clone();
        e.data_quality = DataQuality::Gap;
        edits.push(("data_quality", e));
        for (name, mutated) in edits {
            let h = compute_derived_input_hash(
                &fx_listing(),
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Bid,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                DERIVED_DAILY_ALGORITHM_VERSION,
                &[&mutated],
            );
            assert_ne!(h_base, h, "field {name} must affect input_hash_sha256");
        }
        // Every top-level identity parameter also changes the hash (M15).
        let id_variants = [
            (
                "listing_id",
                ListingId::new("EXNESS_FX:GBPUSD").unwrap(),
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Bid,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                DERIVED_DAILY_ALGORITHM_VERSION,
            ),
            (
                "trade_date",
                fx_listing(),
                NaiveDate::from_ymd_opt(2024, 6, 5).unwrap(),
                BarPriceBasis::Bid,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                DERIVED_DAILY_ALGORITHM_VERSION,
            ),
            (
                "price_basis",
                fx_listing(),
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Ask,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                DERIVED_DAILY_ALGORITHM_VERSION,
            ),
            (
                "day_boundary_utc",
                fx_listing(),
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Bid,
                DayBoundaryUtc::parse("01:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                DERIVED_DAILY_ALGORITHM_VERSION,
            ),
            (
                "weekend_rule",
                fx_listing(),
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Bid,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::CalendarDay,
                DERIVED_DAILY_ALGORITHM_VERSION,
            ),
            (
                "algorithm_version",
                fx_listing(),
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Bid,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                "derived_daily_h1_v3",
            ),
        ];
        for (name, lid, td, basis, boundary, rule, alg) in id_variants {
            let h = compute_derived_input_hash(&lid, td, basis, boundary, rule, alg, &[&base]);
            assert_ne!(
                h_base, h,
                "identity param {name} must affect input_hash_sha256"
            );
        }
    }

    /// P0A-21-A4: days after the last bar count too, split by whether the calendar explains them.
    #[test]
    fn a4_days_without_bar_run_to_the_last_ended_day_and_split_by_calendar() {
        let count = |inputs: &[H1BarVersionInput], now: &str| {
            let rep = derive_daily_bars_from_h1_versions(
                &fx_listing(),
                MarketClass::Forex,
                DayBoundaryUtc::parse("00:00").unwrap(),
                WeekendRule::MergeSundayIntoMonday,
                DERIVED_DAILY_ALGORITHM_VERSION,
                Some(&fx_schedule_2024()),
                ts(now),
                inputs,
            )
            .unwrap();
            (
                rep.days_without_bar_explained,
                rep.days_without_bar_unexplained,
            )
        };
        let day = |id: i64, date: &str| {
            full_day_hours(id, date, 0..24, BarPriceBasis::Bid, "2026-12-30T00:00:00Z")
        };
        // Friday 18 December is the last bar. Monday 21 to Thursday 24 are open days without data,
        // Friday 25 is a holiday in the calendar, Monday 28 has not ended.
        let stalled = day(1, "2026-12-18");
        assert_eq!(count(&stalled, "2026-12-19T00:00:00Z"), (0, 0));
        assert_eq!(count(&stalled, "2026-12-21T23:59:59Z"), (0, 0));
        assert_eq!(count(&stalled, "2026-12-22T00:00:00Z"), (0, 1));
        assert_eq!(count(&stalled, "2026-12-28T12:00:00Z"), (1, 4));
        // A hole between two bars is counted once.
        let mut holed = stalled;
        holed.extend(day(100, "2026-12-22"));
        assert_eq!(count(&holed, "2026-12-23T00:00:00Z"), (0, 1));
    }

    /// A day that ends exactly now is complete: its last H1 bar has just closed and is used.
    #[test]
    fn day_ending_exactly_now_uses_its_last_h1() {
        let rep = derive_daily_bars_from_h1_versions(
            &crypto_listing(),
            MarketClass::Crypto,
            DayBoundaryUtc::parse("00:00").unwrap(),
            WeekendRule::CalendarDay,
            DERIVED_DAILY_ALGORITHM_VERSION,
            None,
            ts("2024-06-05T00:00:00Z"),
            &full_day_hours(
                1,
                "2024-06-04",
                0..24,
                BarPriceBasis::Last,
                "2024-06-05T00:00:00Z",
            ),
        )
        .unwrap();
        assert_eq!(rep.rejected_unclosed_h1_inputs, 0);
        assert_eq!(rep.series.len(), 1);
        assert_eq!(rep.series[0].versions[0].input_bar_count, 24);
        assert_eq!(rep.series[0].versions[0].data_quality, DataQuality::Fresh);
    }

    #[test]
    fn p0a24_a7_a9_combined_and_clock_rules() {
        let lid = fx_listing();
        let boundary = DayBoundaryUtc::parse("00:00").unwrap();
        let sched = fx_schedule_2024();
        let base23: Vec<H1BarVersionInput> = (0..24)
            .filter(|&h| h != 15)
            .map(|h| {
                h1(
                    i64::from(h) + 1,
                    None,
                    &format!("2024-06-04T{h:02}:00:00Z"),
                    BarPriceBasis::Bid,
                    dec!(1.1),
                    dec!(1.2),
                    dec!(1.0),
                    dec!(1.1),
                    Some(dec!(1)),
                    Some(VolumeKind::Tick),
                    DataQuality::Fresh,
                    "2024-06-05T12:00:00Z",
                )
            })
            .collect();
        let v1_ids: BTreeSet<i64> = base23.iter().map(|b| b.observation_id).collect();
        let mut stored_v1 = BTreeMap::new();
        stored_v1.insert(
            (
                NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
                BarPriceBasis::Bid,
            ),
            v1_ids,
        );

        // A7: correction hour 10 (Jun 6, 1.5), late H1 hour 15 (Jun 8, 1.9).
        let mut a7_in = base23.clone();
        a7_in.push(h1(
            100,
            Some(11),
            "2024-06-04T10:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.5),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-06T12:00:00Z",
        ));
        a7_in.push(h1(
            101,
            None,
            "2024-06-04T15:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.9),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-08T12:00:00Z",
        ));
        let rep = derive_daily_bars_with_stored_v1(
            &lid,
            MarketClass::Forex,
            boundary,
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&sched),
            ts("2024-07-01T00:00:00Z"),
            &a7_in,
            &stored_v1,
        )
        .unwrap();
        let vs = &rep.series[0].versions;
        assert_eq!(vs.len(), 3);
        assert_eq!(
            (vs[0].high, vs[0].input_bar_count, vs[0].data_quality),
            (Some(dec!(1.2)), 23, DataQuality::Gap)
        );
        assert_eq!(
            (
                vs[1].high,
                vs[1].input_bar_count,
                vs[1].data_quality,
                vs[1].received_at
            ),
            (
                Some(dec!(1.5)),
                23,
                DataQuality::Gap,
                ts("2024-06-06T12:00:00Z")
            )
        );
        assert_eq!(
            (
                vs[2].high,
                vs[2].input_bar_count,
                vs[2].data_quality,
                vs[2].received_at
            ),
            (
                Some(dec!(1.9)),
                24,
                DataQuality::Fresh,
                ts("2024-06-08T12:00:00Z")
            )
        );
        assert!(vs[0].has_data_quality_block());
        assert!(!vs[2].has_data_quality_block());

        // G1: correction hour 10 (Jun 10, 1.5), late H1 hour 15 (Jun 8, 1.3 -> backward clock).
        let mut g1_in = base23.clone();
        g1_in.push(h1(
            100,
            Some(11),
            "2024-06-04T10:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.5),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-10T12:00:00Z",
        ));
        g1_in.push(h1(
            101,
            None,
            "2024-06-04T15:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.3),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-08T12:00:00Z",
        ));
        let g1_rep = derive_daily_bars_with_stored_v1(
            &lid,
            MarketClass::Forex,
            boundary,
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&sched),
            ts("2024-07-01T00:00:00Z"),
            &g1_in,
            &stored_v1,
        )
        .unwrap();
        let g1v = &g1_rep.series[0].versions;
        assert_eq!(g1v.len(), 3);
        assert_eq!(
            (
                g1v[1].high,
                g1v[1].data_quality,
                g1v[1].quality_reason.as_deref()
            ),
            (
                Some(dec!(1.3)),
                DataQuality::Invalid,
                Some("received_order_untrusted")
            )
        );
        assert_eq!(
            (
                g1v[2].high,
                g1v[2].data_quality,
                g1v[2].quality_reason.as_deref()
            ),
            (
                Some(dec!(1.5)),
                DataQuality::Invalid,
                Some("received_order_untrusted")
            )
        );
        assert!(g1v[1].has_data_quality_block());
        assert!(g1v[2].has_data_quality_block());

        // G2 + G3: late H1 hour 15 (Jun 10, 1.3), backward correction (Jun 8, 1.7), normal correction (Jun 12, 1.4).
        let mut g23_in = base23.clone();
        g23_in.push(h1(
            100,
            None,
            "2024-06-04T15:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.3),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-10T12:00:00Z",
        ));
        g23_in.push(h1(
            101,
            Some(100),
            "2024-06-04T15:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.7),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-08T12:00:00Z",
        ));
        g23_in.push(h1(
            102,
            Some(101),
            "2024-06-04T15:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.4),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-12T12:00:00Z",
        ));
        let g23_rep = derive_daily_bars_with_stored_v1(
            &lid,
            MarketClass::Forex,
            boundary,
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&sched),
            ts("2024-07-01T00:00:00Z"),
            &g23_in,
            &stored_v1,
        )
        .unwrap();
        let gv = &g23_rep.series[0].versions;
        assert_eq!(gv.len(), 3);
        assert_eq!(
            (gv[0].high, gv[0].data_quality),
            (Some(dec!(1.2)), DataQuality::Gap)
        );
        assert_eq!(
            (
                gv[1].high,
                gv[1].data_quality,
                gv[1].quality_reason.as_deref(),
                gv[1].received_at
            ),
            (
                Some(dec!(1.7)),
                DataQuality::Invalid,
                Some("received_order_untrusted"),
                ts("2024-06-10T12:00:00Z")
            )
        );
        assert_eq!(
            (
                gv[2].high,
                gv[2].data_quality,
                gv[2].quality_reason.as_deref(),
                gv[2].received_at
            ),
            (
                Some(dec!(1.4)),
                DataQuality::Fresh,
                None,
                ts("2024-06-12T12:00:00Z")
            )
        );

        // M14: backward clock caused by prior row on another day / Ask side.
        let mut m14_in = base23.clone();
        // Ask row on another day (2024-06-03) with later received_at than Jun 4 correction.
        m14_in.push(h1(
            50,
            None,
            "2024-06-03T10:00:00Z",
            BarPriceBasis::Ask,
            dec!(1.1),
            dec!(1.2),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-09T00:00:00Z",
        ));
        m14_in.push(h1(
            60,
            Some(11),
            "2024-06-04T10:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.6),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-08T00:00:00Z",
        ));
        let m14_rep = derive_daily_bars_with_stored_v1(
            &lid,
            MarketClass::Forex,
            boundary,
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&sched),
            ts("2024-07-01T00:00:00Z"),
            &m14_in,
            &stored_v1,
        )
        .unwrap();
        let m14_bid = m14_rep
            .series
            .iter()
            .find(|c| {
                c.trade_date == NaiveDate::from_ymd_opt(2024, 6, 4).unwrap()
                    && c.price_basis == BarPriceBasis::Bid
            })
            .unwrap();
        assert_eq!(
            m14_bid.versions.last().unwrap().data_quality,
            DataQuality::Invalid
        );
        assert_eq!(
            m14_bid.versions.last().unwrap().quality_reason.as_deref(),
            Some("received_order_untrusted")
        );

        // M19: received_at strictly before period_end (even with monotonic prior received_at) -> INVALID;
        // exact equal received_at -> NOT untrusted.
        let mut m19_in = full_day_hours(
            1,
            "2024-06-04",
            0..24,
            BarPriceBasis::Bid,
            "2024-06-04T00:00:00Z",
        );
        // Set each initial row received_at = period_end (exact equal -> normal).
        for b in &mut m19_in {
            b.received_at = b.period_end;
        }
        // Correction received 1s before period_end of its own hour.
        let mut bad_corr = h1(
            100,
            Some(24),
            "2024-06-04T23:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.8),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-04T23:59:59Z",
        );
        bad_corr.received_at = ts("2024-06-04T23:59:59Z");
        m19_in.push(bad_corr);
        let m19_rep = derive_daily_bars_with_stored_v1(
            &lid,
            MarketClass::Forex,
            boundary,
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&sched),
            ts("2024-07-01T00:00:00Z"),
            &m19_in,
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            m19_rep.series[0].versions[0].data_quality,
            DataQuality::Fresh
        );
        assert_eq!(
            m19_rep.series[0].versions[1].data_quality,
            DataQuality::Invalid
        );
        assert_eq!(
            m19_rep.series[0].versions[1].quality_reason.as_deref(),
            Some("received_order_untrusted")
        );

        // Equal received_at with prior row -> NOT untrusted.
        let mut eq_in = full_day_hours(
            1,
            "2024-06-04",
            0..24,
            BarPriceBasis::Bid,
            "2024-06-05T12:00:00Z",
        );
        eq_in.push(h1(
            100,
            Some(11),
            "2024-06-04T10:00:00Z",
            BarPriceBasis::Bid,
            dec!(1.1),
            dec!(1.6),
            dec!(1.0),
            dec!(1.1),
            Some(dec!(1)),
            Some(VolumeKind::Tick),
            DataQuality::Fresh,
            "2024-06-05T12:00:00Z",
        ));
        let eq_rep = derive_daily_bars_with_stored_v1(
            &lid,
            MarketClass::Forex,
            boundary,
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&sched),
            ts("2024-07-01T00:00:00Z"),
            &eq_in,
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            eq_rep.series[0].versions.last().unwrap().data_quality,
            DataQuality::Fresh
        );
    }
}
