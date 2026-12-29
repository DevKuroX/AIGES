//! Pure EWMAC 16/64 daily v1 strategy, mid-H1 bar aggregation, quote selector, timeout
//! calculation, and `ExitEvent` emitter (`B-02` / `P0B-06`, `ewmac-16-64-v1.md`, `K-48`–`K-56`).
//!
//! Zero I/O, zero system clock reads, and zero `f64` arithmetic.

use std::collections::{BTreeMap, BTreeSet};

use aiges_domain::{
    decimal_to_canonical_text, round_down_to_increment, round_up_to_increment, utc_to_text,
    validate_exit_event, AuditedValue, BarPriceBasis, CombinedDecision, DataOriginClass,
    DataQuality, Decimal, Direction, DomainError, DomainResult, EventDecision, EvidenceItem,
    EwmacDataPurpose, EwmacDecisionKind, EwmacDecisionRecord, EwmacLegSpec, EwmacSignalCandidate,
    ExitEvent, ExitEventDisposition, ExitEventFailureRecord, ExitEventSequenceState, ExitKind,
    ForecastCombinationConfig, ForecastValue, PositionState, PreregisteredForwardOriginProof,
    PriorExitEventStatus, RecordedQuote, SourceDeclaration, SourceOutputContract,
    VenueHolidayConfig, EWMAC_STRATEGY_ID, EWMAC_STRATEGY_VERSION,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal::MathematicalOps;
use rust_decimal_macros::dec;
use sha2::{Digest, Sha256};

use crate::forecast::combine_forecasts_and_gates;

pub const EWMAC_WARMUP_BARS: usize = 300;
pub const EWMAC_TIMEOUT_TRADING_DAYS: usize = 250;
pub const EWMAC_MAX_QUOTE_AGE_SECONDS: i64 = 3600;
pub const EWMAC_FORECAST_SCALAR: Decimal = dec!(4.1);
pub const EWMAC_ENTRY_ATR_MULT: Decimal = dec!(0.25);
pub const EWMAC_SL_ATR_MULT: Decimal = dec!(4);
pub const EWMAC_EXPIRY_HOURS: i64 = 24;
pub const EWMAC_MIN_EXIT_EVENT_VALIDITY_SECONDS: i64 = 24 * 3600;
pub const EWMAC_SIGNAL_FAMILY: &str = "trend_following";
pub const EWMAC_SOURCE_ID: &str = "ewmac-16-64-forecast";

/// Derived daily bar row needed by the pure mid-H1 bar builder (decoupled from storage).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedDailyBarInput {
    pub trade_date: NaiveDate,
    pub price_basis: BarPriceBasis,
    pub data_quality: DataQuality,
    pub input_observation_ids: Vec<i64>,
}

impl DerivedDailyBarInput {
    /// Fail-closed quality gate matching `StoredDerivedDailyBar::has_data_quality_block`.
    pub fn has_data_quality_block(&self) -> bool {
        self.data_quality != DataQuality::Fresh
    }
}

/// Stored H1 bar row referenced by `input_observation_ids` or `load_intraday_bars_as_of`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct H1BarInput {
    pub observation_id: i64,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub data_quality: DataQuality,
    pub received_at: DateTime<Utc>,
}

/// One eligible daily mid OHLC bar constructed strictly from hourly H1 mids (`L-05`, `P-03`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EligibleMidDailyBar {
    pub trade_date: NaiveDate,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    pub hour_count: usize,
}

/// Indicator snapshot computed over a slice of eligible mid daily bars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EwmacIndicatorSnapshot {
    pub bar_count: usize,
    pub ema16: Option<Decimal>,
    pub ema64: Option<Decimal>,
    pub variance: Option<Decimal>,
    pub volatility: Option<Decimal>,
    pub forecast: Option<Decimal>,
    pub atr20: Option<Decimal>,
}

/// Parameters controlling one pure EWMAC decision step.
#[derive(Debug, Clone)]
pub struct EwmacDecisionInput<'a> {
    pub instrument: &'a str,
    pub decision_time: DateTime<Utc>,
    pub calendar: &'a VenueHolidayConfig,
    pub forecast_config: &'a ForecastCombinationConfig,
    pub config_versions_sha256: BTreeMap<String, String>,
    pub engine_version: &'a str,
    pub tick_size: Decimal,
    pub warm_up_active: bool,
    pub warm_up_status: &'a str,
    pub event_status: EventDecision,
    pub eligible_bars_up_to_prev: &'a [EligibleMidDailyBar],
    pub previous_trading_day_eligible: bool,
    pub signal_quote: Option<RecordedQuote>,
    pub prior_direction: Option<Direction>,
    pub prior_signal: Option<&'a EwmacSignalCandidate>,
    pub prior_exit_seq_state: ExitEventSequenceState,
    pub data_origin: DataOriginClass,
}

/// Result of one pure EWMAC decision step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EwmacDecisionStepOutcome {
    pub record: EwmacDecisionRecord,
    pub next_direction: Option<Direction>,
    pub next_last_signal: Option<EwmacSignalCandidate>,
    pub next_exit_seq_state: ExitEventSequenceState,
}

/// Builds eligible mid daily OHLC bars from derived daily bars (`derived_daily_h1_v2`) and their
/// linked H1 observations (`input_observation_ids`, Bab 4.1, `L-05`, `P-03`, `M1`, `M3`, `M4`).
///
/// Bars where either bid or ask is not `FRESH`, where any linked H1 row is missing/incomplete, or
/// where bid and ask H1 `period_start` sets differ are skipped (never filled).
pub fn build_eligible_mid_daily_bars(
    daily_bars: &[DerivedDailyBarInput],
    h1_by_id: &BTreeMap<i64, H1BarInput>,
) -> Vec<EligibleMidDailyBar> {
    let mut grouped: BTreeMap<
        NaiveDate,
        (Option<&DerivedDailyBarInput>, Option<&DerivedDailyBarInput>),
    > = BTreeMap::new();
    for bar in daily_bars {
        let entry = grouped.entry(bar.trade_date).or_default();
        match bar.price_basis {
            BarPriceBasis::Bid => entry.0 = Some(bar),
            BarPriceBasis::Ask => entry.1 = Some(bar),
            _ => {}
        }
    }

    let mut out = Vec::new();
    for (trade_date, (bid_daily_opt, ask_daily_opt)) in grouped {
        let (Some(bid_daily), Some(ask_daily)) = (bid_daily_opt, ask_daily_opt) else {
            continue;
        };
        if bid_daily.has_data_quality_block() || ask_daily.has_data_quality_block() {
            continue;
        }
        if bid_daily.input_observation_ids.is_empty() || ask_daily.input_observation_ids.is_empty()
        {
            continue;
        }

        let mut bid_hours: BTreeMap<DateTime<Utc>, &H1BarInput> = BTreeMap::new();
        let mut ask_hours: BTreeMap<DateTime<Utc>, &H1BarInput> = BTreeMap::new();
        let mut valid = true;

        for id in &bid_daily.input_observation_ids {
            let Some(h1) = h1_by_id.get(id) else {
                valid = false;
                break;
            };
            if h1.price_basis != BarPriceBasis::Bid
                || h1.data_quality != DataQuality::Fresh
                || h1.open.is_none()
                || h1.high.is_none()
                || h1.low.is_none()
            {
                valid = false;
                break;
            }
            if bid_hours.insert(h1.period_start, h1).is_some() {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }

        for id in &ask_daily.input_observation_ids {
            let Some(h1) = h1_by_id.get(id) else {
                valid = false;
                break;
            };
            if h1.price_basis != BarPriceBasis::Ask
                || h1.data_quality != DataQuality::Fresh
                || h1.open.is_none()
                || h1.high.is_none()
                || h1.low.is_none()
            {
                valid = false;
                break;
            }
            if ask_hours.insert(h1.period_start, h1).is_some() {
                valid = false;
                break;
            }
        }
        if !valid || bid_hours.is_empty() || bid_hours.len() != ask_hours.len() {
            continue;
        }
        let bid_keys: BTreeSet<DateTime<Utc>> = bid_hours.keys().copied().collect();
        let ask_keys: BTreeSet<DateTime<Utc>> = ask_hours.keys().copied().collect();
        if bid_keys != ask_keys {
            continue;
        }

        let two = dec!(2);
        let mut first_open: Option<Decimal> = None;
        let mut last_close: Option<Decimal> = None;
        let mut max_high: Option<Decimal> = None;
        let mut min_low: Option<Decimal> = None;
        for ts in &bid_keys {
            let b = bid_hours[ts];
            let a = ask_hours[ts];
            let mid_open = (b.open.unwrap() + a.open.unwrap()) / two;
            let mid_high = (b.high.unwrap() + a.high.unwrap()) / two;
            let mid_low = (b.low.unwrap() + a.low.unwrap()) / two;
            let mid_close = (b.close + a.close) / two;
            if first_open.is_none() {
                first_open = Some(mid_open);
            }
            last_close = Some(mid_close);
            max_high = Some(max_high.map_or(mid_high, |m| m.max(mid_high)));
            min_low = Some(min_low.map_or(mid_low, |m| m.min(mid_low)));
        }

        out.push(EligibleMidDailyBar {
            trade_date,
            open: first_open.unwrap(),
            high: max_high.unwrap(),
            low: min_low.unwrap(),
            close: last_close.unwrap(),
            hour_count: bid_keys.len(),
        });
    }
    out
}

/// Shared quote selector for signal quote, account quote, and FX conversion quote (`P-04`,
/// `K-51 A11/A12/T1`, `P0B-04-A16`, `M12`, `M13`).
///
/// Accepts completed H1 bars (`period_end <= ref_time`) with `data_quality` in `{FRESH, GAP}`,
/// matching bid/ask `period_end`, `0 <= ref_time - period_end <= 3600s` inclusive, and
/// `bid > 0 && ask > 0 && bid < ask`. Sets `quote_fallback = true` whenever any newer candidate
/// timestamp `<= ref_time` was skipped. Never emits `"STALE"` as a fallback label.
pub fn select_quote_from_h1(
    bars_as_of_ref: &[H1BarInput],
    ref_time: DateTime<Utc>,
) -> Option<RecordedQuote> {
    let mut grouped: BTreeMap<DateTime<Utc>, (Option<&H1BarInput>, Option<&H1BarInput>)> =
        BTreeMap::new();
    for bar in bars_as_of_ref {
        if bar.period_end > ref_time {
            continue;
        }
        let slot = grouped.entry(bar.period_end).or_default();
        match bar.price_basis {
            BarPriceBasis::Bid => slot.0 = Some(bar),
            BarPriceBasis::Ask => slot.1 = Some(bar),
            _ => {}
        }
    }

    let mut skipped_newer = false;
    for (quote_time, (bid_opt, ask_opt)) in grouped.into_iter().rev() {
        let age_seconds = (ref_time - quote_time).num_seconds();
        if age_seconds < 0 {
            continue;
        }
        if age_seconds > EWMAC_MAX_QUOTE_AGE_SECONDS {
            break;
        }
        let (Some(bid_bar), Some(ask_bar)) = (bid_opt, ask_opt) else {
            skipped_newer = true;
            continue;
        };
        let bid_ok = matches!(bid_bar.data_quality, DataQuality::Fresh | DataQuality::Gap);
        let ask_ok = matches!(ask_bar.data_quality, DataQuality::Fresh | DataQuality::Gap);
        if !bid_ok || !ask_ok {
            skipped_newer = true;
            continue;
        }
        if bid_bar.close <= Decimal::ZERO
            || ask_bar.close <= Decimal::ZERO
            || bid_bar.close >= ask_bar.close
        {
            skipped_newer = true;
            continue;
        }
        let received_at = bid_bar.received_at.max(ask_bar.received_at);
        return Some(RecordedQuote {
            bid: bid_bar.close,
            ask: ask_bar.close,
            mid: (bid_bar.close + ask_bar.close) / dec!(2),
            quote_time,
            received_at,
            age_seconds,
            quote_fallback: skipped_newer,
            bid_quality: bid_bar.data_quality,
            ask_quality: ask_bar.data_quality,
            received_after_reference_time: received_at > ref_time,
        });
    }
    None
}

/// Computes exact `Decimal` EWMAC 16/64 indicators (`L-06`, `L-07`, `L-18`, `P-01`, `P-02`).
pub fn compute_ewmac_indicators(bars: &[EligibleMidDailyBar]) -> EwmacIndicatorSnapshot {
    if bars.is_empty() {
        return EwmacIndicatorSnapshot {
            bar_count: 0,
            ema16: None,
            ema64: None,
            variance: None,
            volatility: None,
            forecast: None,
            atr20: None,
        };
    }
    let alpha16 = dec!(2) / dec!(17);
    let om16 = dec!(1) - alpha16;
    let alpha64 = dec!(2) / dec!(65);
    let om64 = dec!(1) - alpha64;
    let alpha_vol = dec!(2) / dec!(33);
    let om_vol = dec!(1) - alpha_vol;
    let cap = dec!(20);

    let mut ema16 = bars[0].close;
    let mut ema64 = bars[0].close;
    let mut prev_close = bars[0].close;
    let mut variance: Option<Decimal> = None;
    let mut tr_init = Vec::with_capacity(20);
    let mut atr20: Option<Decimal> = None;

    for bar in bars.iter().skip(1) {
        ema16 = alpha16 * bar.close + om16 * ema16;
        ema64 = alpha64 * bar.close + om64 * ema64;
        let diff = bar.close - prev_close;
        let sq = diff * diff;
        variance = Some(match variance {
            None => sq,
            Some(v) => alpha_vol * sq + om_vol * v,
        });
        let tr = bar.high.max(prev_close) - bar.low.min(prev_close);
        if atr20.is_none() {
            tr_init.push(tr);
            if tr_init.len() == 20 {
                atr20 = Some(tr_init.iter().copied().sum::<Decimal>() / dec!(20));
            }
        } else {
            let prev_atr = atr20.unwrap();
            atr20 = Some(prev_atr + (tr - prev_atr) / dec!(20));
        }
        prev_close = bar.close;
    }

    let volatility = variance.and_then(|v| v.sqrt());
    let forecast = match volatility {
        Some(vol) if vol > Decimal::ZERO => {
            Some(((ema16 - ema64) / vol * EWMAC_FORECAST_SCALAR).clamp(-cap, cap))
        }
        _ => None,
    };

    EwmacIndicatorSnapshot {
        bar_count: bars.len(),
        ema16: Some(ema16),
        ema64: Some(ema64),
        variance,
        volatility,
        forecast,
        atr20,
    }
}

/// Checks whether `date` is a scheduled trading day for `instrument` under `calendar` (`Bab 4.2`).
/// Strictly Monday–Friday (Sunday is merged into Monday, never a separate trading day), open in
/// `regular_week`, and not a `full_day` closure. `early_close` remains a trading day.
pub fn is_trading_day(calendar: &VenueHolidayConfig, instrument: &str, date: NaiveDate) -> bool {
    if !matches!(
        date.weekday(),
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri
    ) {
        return false;
    }
    if calendar
        .holiday_on(instrument, date)
        .is_some_and(|h| matches!(h.kind, aiges_domain::calendar::VenueClosureKind::FullDay))
    {
        return false;
    }
    if let Some(rw) = calendar.regular_week_on(instrument, date) {
        let wd = match date.weekday() {
            Weekday::Mon => "Mon",
            Weekday::Tue => "Tue",
            Weekday::Wed => "Wed",
            Weekday::Thu => "Thu",
            Weekday::Fri => "Fri",
            _ => unreachable!(),
        };
        return rw
            .sessions
            .iter()
            .any(|s| s.weekday.eq_ignore_ascii_case(wd));
    }
    true
}

/// Validates that `calendar` explicitly registers `instrument` (`K-47`).
pub fn validate_ewmac_calendar_instrument(
    calendar: &VenueHolidayConfig,
    instrument: &str,
) -> DomainResult<()> {
    if !calendar.has_instrument(instrument) {
        return Err(DomainError::ValidationError(format!(
            "instrument '{}' is not registered in venue calendar '{}' (K-47)",
            instrument, calendar.version
        )));
    }
    Ok(())
}

/// Returns the most recent trading day strictly before `decision_date` (handling weekends and holidays).
pub fn previous_trading_day(
    calendar: &VenueHolidayConfig,
    instrument: &str,
    decision_date: NaiveDate,
) -> NaiveDate {
    let mut cur = decision_date - Duration::days(1);
    while !is_trading_day(calendar, instrument, cur) {
        cur -= Duration::days(1);
    }
    cur
}

/// Computes timeout `00:00 UTC` on the 250th trading day strictly after `decision_date` (`P-07`, `D-1`).
///
/// Fails closed if ANY calendar date from `decision_date` through the 250th trading day falls
/// outside `calendar.covers_date` or has no weekly schedule (`M25`, `M26`).
pub fn compute_timeout_utc(
    calendar: &VenueHolidayConfig,
    instrument: &str,
    decision_date: NaiveDate,
) -> Result<DateTime<Utc>, NaiveDate> {
    if !calendar.covers_date(decision_date) {
        return Err(decision_date);
    }
    let mut cur = decision_date;
    let mut count = 0usize;
    while count < EWMAC_TIMEOUT_TRADING_DAYS {
        cur += Duration::days(1);
        if !calendar.covers_date(cur) {
            return Err(cur);
        }
        if is_trading_day(calendar, instrument, cur) {
            // A weekday with no weekly schedule is unknown, not open.
            if calendar.regular_week_on(instrument, cur).is_none() {
                return Err(cur);
            }
            count += 1;
        }
    }
    Ok(cur.and_hms_opt(0, 0, 0).unwrap().and_utc())
}

/// Computes deterministic `reversal_id` strictly from logical content (`P-06`).
pub fn compute_reversal_id(
    strategy_id: &str,
    strategy_version: &str,
    instrument: &str,
    decision_time: DateTime<Utc>,
    direction: Direction,
) -> String {
    let material = format!(
        "ewmac-reversal-v1|{strategy_id}|{strategy_version}|{instrument}|{}|{}",
        utc_to_text(&decision_time),
        direction.as_str()
    );
    let digest = hex::encode(Sha256::digest(material.as_bytes()));
    format!("rev-{}", &digest[..16])
}

/// Computes deterministic `signal_id` strictly from logical content (never wall-clock).
pub fn compute_signal_id(
    strategy_id: &str,
    strategy_version: &str,
    instrument: &str,
    decision_time: DateTime<Utc>,
) -> String {
    let material = format!(
        "ewmac-signal-v1|{strategy_id}|{strategy_version}|{instrument}|{}",
        utc_to_text(&decision_time)
    );
    let digest = hex::encode(Sha256::digest(material.as_bytes()));
    format!("sig-{}", &digest[..16])
}

/// Outcome of attempting to emit a reversal `ExitEvent` for `prior_signal` (`D-2`, `K-55`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitEventEmissionOutcome {
    pub status: PriorExitEventStatus,
    pub event: Option<ExitEvent>,
    pub failure: Option<ExitEventFailureRecord>,
    pub next_seq_state: ExitEventSequenceState,
}

/// Emits and validates a reversal `ExitEvent` for `prior_signal` (`D-2`, `K-55`,
/// `AUD-P0-RESEARCH-12`, `M19`, `M28`, `M29`, `M35`).
///
/// - Never references `new_signal_id` as the target position (`M19`).
/// - Sets `valid_until = prior_signal.timeout_utc` (never extended past timeout, `M28`).
/// - Uses `seq = prior_seq_state.last_applied_seq.unwrap_or(0) + 1`, so expired events do NOT
///   consume sequence numbers (`AUD-P0-RESEARCH-12`).
pub fn emit_reversal_exit_event(
    prior_signal: &EwmacSignalCandidate,
    new_signal_id: &str,
    issued_at: DateTime<Utc>,
    prior_seq_state: ExitEventSequenceState,
) -> DomainResult<ExitEventEmissionOutcome> {
    let remaining_seconds = (prior_signal.timeout_utc - issued_at).num_seconds();
    if remaining_seconds < 0 {
        let failure = ExitEventFailureRecord {
            reason: PriorExitEventStatus::FailedTimeoutPassed,
            prior_signal_id: prior_signal.signal_id.clone(),
            new_signal_id: new_signal_id.to_string(),
            prior_timeout_utc: prior_signal.timeout_utc,
            remaining_seconds_at_issue: remaining_seconds,
            issued_at,
        };
        failure.validate()?;
        return Ok(ExitEventEmissionOutcome {
            status: PriorExitEventStatus::FailedTimeoutPassed,
            event: None,
            failure: Some(failure),
            next_seq_state: prior_seq_state,
        });
    }
    if remaining_seconds < EWMAC_MIN_EXIT_EVENT_VALIDITY_SECONDS {
        let failure = ExitEventFailureRecord {
            reason: PriorExitEventStatus::FailedTimeoutWithin24h,
            prior_signal_id: prior_signal.signal_id.clone(),
            new_signal_id: new_signal_id.to_string(),
            prior_timeout_utc: prior_signal.timeout_utc,
            remaining_seconds_at_issue: remaining_seconds,
            issued_at,
        };
        failure.validate()?;
        return Ok(ExitEventEmissionOutcome {
            status: PriorExitEventStatus::FailedTimeoutWithin24h,
            event: None,
            failure: Some(failure),
            next_seq_state: prior_seq_state,
        });
    }

    let next_seq = prior_seq_state.last_applied_seq.unwrap_or(0) + 1;
    let id_material = format!(
        "ewmac-exit-v1|{}|{next_seq}|{}",
        prior_signal.signal_id,
        utc_to_text(&issued_at)
    );
    let event_id = format!(
        "evt-{}",
        &hex::encode(Sha256::digest(id_material.as_bytes()))[..16]
    );
    let event = ExitEvent::new(
        event_id,
        prior_signal.signal_id.clone(),
        next_seq,
        issued_at,
        prior_signal.timeout_utc,
        format!("signal_reversal_by:{new_signal_id}"),
    );

    let effective_state = ExitEventSequenceState {
        last_applied_seq: prior_seq_state.last_applied_seq,
        position: PositionState::Open,
    };
    let disp = validate_exit_event(&event, &effective_state, None, issued_at);
    if disp != ExitEventDisposition::Applied {
        return Err(DomainError::ValidationError(format!(
            "generated exit event '{}' failed validate_exit_event: {}",
            event.event_id,
            disp.detail()
        )));
    }
    Ok(ExitEventEmissionOutcome {
        status: PriorExitEventStatus::Created,
        event: Some(event),
        failure: None,
        next_seq_state: ExitEventSequenceState {
            last_applied_seq: Some(next_seq),
            position: PositionState::Open,
        },
    })
}

fn opt_dec_to_audited(val: Option<Decimal>, missing_reason: &str) -> AuditedValue<Decimal> {
    match val {
        Some(v) => AuditedValue::known(v),
        None => AuditedValue::unknown(missing_reason),
    }
}

fn build_evidence_items(
    direction: Option<Direction>,
    bar_count: usize,
    forecast: Option<Decimal>,
    decision: EwmacDecisionKind,
    reason: Option<&str>,
) -> (Vec<EvidenceItem>, Vec<EvidenceItem>) {
    let mut supporting = Vec::new();
    let mut opposing = Vec::new();
    supporting.push(EvidenceItem {
        layer: "data_eligibility".to_string(),
        summary: format!("{bar_count} FRESH mid-H1 daily bars available"),
        observed_value: bar_count.to_string(),
    });
    if let Some(fc) = forecast {
        supporting.push(EvidenceItem {
            layer: "trend_following".to_string(),
            summary: format!(
                "EWMAC 16/64 normalized forecast={}",
                decimal_to_canonical_text(&fc)
            ),
            observed_value: decimal_to_canonical_text(&fc),
        });
    }
    if decision != EwmacDecisionKind::SignalCandidate {
        opposing.push(EvidenceItem {
            layer: "decision_gate".to_string(),
            summary: format!(
                "decision={} reason={} stored_direction={}",
                decision.as_str(),
                reason.unwrap_or("none"),
                direction.map(|d| d.as_str()).unwrap_or("none")
            ),
            observed_value: reason.unwrap_or("abstain").to_string(),
        });
    }
    (supporting, opposing)
}

/// Evaluates one decision date according to `ewmac-16-64-v1.md` Bab 6 and `P0B-06` Bab 4.4 (`T1`–`T7`).
///
/// Synthetic-only entrypoint (`K-56`): always rejects non-synthetic `data_origin` when no
/// [`PreregisteredForwardOriginProof`] is supplied.
pub fn evaluate_ewmac_decision(
    input: &EwmacDecisionInput<'_>,
) -> DomainResult<EwmacDecisionStepOutcome> {
    validate_ewmac_calendar_instrument(input.calendar, input.instrument)?;
    if input.data_origin != DataOriginClass::SyntheticFixture {
        return Err(DomainError::ValidationError(format!(
            "non_synthetic_input: EWMAC evaluation rejected data_origin '{}'",
            input.data_origin.as_str()
        )));
    }
    evaluate_ewmac_decision_core(input)
}

/// Evaluates one real-data forward decision date gated by a verified
/// [`PreregisteredForwardOriginProof`] (`P0B-05`, `K-55`, `K-56`).
///
/// Shares the exact same [`evaluate_ewmac_decision_core`] implementation as
/// [`evaluate_ewmac_decision`]: zero changes to formulas, thresholds, ordering, reasons, or evidence.
pub fn evaluate_ewmac_decision_with_proof(
    input: &EwmacDecisionInput<'_>,
    proof: &PreregisteredForwardOriginProof,
) -> DomainResult<EwmacDecisionStepOutcome> {
    validate_ewmac_calendar_instrument(input.calendar, input.instrument)?;
    if proof.purpose() != EwmacDataPurpose::Forward {
        return Err(DomainError::ValidationError(format!(
            "non_synthetic_input: EWMAC proof purpose '{}' is not forward",
            proof.purpose().as_str()
        )));
    }
    if !matches!(
        input.data_origin,
        DataOriginClass::ReconstructedHistorical | DataOriginClass::ForwardRecorded
    ) || input.data_origin != proof.effective_data_origin()
    {
        return Err(DomainError::ValidationError(format!(
            "non_synthetic_input: EWMAC input data_origin '{}' does not match verified proof origin '{}'",
            input.data_origin.as_str(),
            proof.effective_data_origin().as_str()
        )));
    }
    if !input.instrument.eq_ignore_ascii_case(proof.instrument()) {
        return Err(DomainError::ValidationError(format!(
            "preregistration_mismatch: EWMAC input instrument '{}' does not match proof instrument '{}'",
            input.instrument,
            proof.instrument()
        )));
    }
    if input.calendar.version != proof.calendar_version()
        || input.calendar.sha256 != proof.calendar_sha256()
    {
        return Err(DomainError::ValidationError(format!(
            "preregistration_mismatch: EWMAC input calendar ({}:{}) does not match proof calendar ({}:{})",
            input.calendar.version,
            input.calendar.sha256,
            proof.calendar_version(),
            proof.calendar_sha256()
        )));
    }
    if input.decision_time < proof.allowed_decision_start()
        || input.decision_time > proof.allowed_decision_end()
    {
        return Err(DomainError::ValidationError(format!(
            "preregistration_mismatch: EWMAC decision_time '{}' outside proof window [{}, {}]",
            input.decision_time,
            proof.allowed_decision_start(),
            proof.allowed_decision_end()
        )));
    }
    evaluate_ewmac_decision_core(input)
}

fn evaluate_ewmac_decision_core(
    input: &EwmacDecisionInput<'_>,
) -> DomainResult<EwmacDecisionStepOutcome> {
    let ind = compute_ewmac_indicators(input.eligible_bars_up_to_prev);
    let signal_id = compute_signal_id(
        EWMAC_STRATEGY_ID,
        EWMAC_STRATEGY_VERSION,
        input.instrument,
        input.decision_time,
    );
    let session_status = if is_trading_day(
        input.calendar,
        input.instrument,
        input.decision_time.date_naive(),
    ) {
        "open".to_string()
    } else {
        "closed".to_string()
    };

    let make_abstain = |kind: EwmacDecisionKind,
                        reason: &str,
                        next_dir: Option<Direction>|
     -> DomainResult<EwmacDecisionStepOutcome> {
        let (supporting_evidence, opposing_evidence) =
            build_evidence_items(next_dir, ind.bar_count, ind.forecast, kind, Some(reason));
        let rec = EwmacDecisionRecord {
            signal_id: signal_id.clone(),
            decision_time: input.decision_time,
            strategy_id: EWMAC_STRATEGY_ID.to_string(),
            strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
            engine_version: input.engine_version.to_string(),
            instrument: input.instrument.to_string(),
            calendar_version: input.calendar.version.clone(),
            calendar_sha256: input.calendar.sha256.clone(),
            config_versions_sha256: input.config_versions_sha256.clone(),
            decision: kind,
            reason: Some(reason.to_string()),
            eligible_bar_count: ind.bar_count,
            ema16: opt_dec_to_audited(ind.ema16, "insufficient_bars"),
            ema64: opt_dec_to_audited(ind.ema64, "insufficient_bars"),
            volatility: opt_dec_to_audited(ind.volatility, "insufficient_bars_for_volatility"),
            forecast: opt_dec_to_audited(ind.forecast, "volatility_unavailable_or_zero"),
            atr20: opt_dec_to_audited(ind.atr20, "insufficient_bars_for_atr20"),
            direction_before: input.prior_direction,
            direction_after: next_dir,
            signal_quote: input.signal_quote.clone(),
            session_status: session_status.clone(),
            event_status: input.event_status,
            warm_up_status: input.warm_up_status.to_string(),
            supporting_evidence,
            opposing_evidence,
            instrument_origin: "user_selected".to_string(),
            promotion_status: "research".to_string(),
            data_origin: input.data_origin,
            prior_signal_exit_status: PriorExitEventStatus::NotApplicable,
            candidate: None,
            exit_event: None,
            exit_event_failure: None,
        };
        rec.validate()?;
        Ok(EwmacDecisionStepOutcome {
            record: rec,
            next_direction: next_dir,
            next_last_signal: input.prior_signal.cloned(),
            next_exit_seq_state: input.prior_exit_seq_state,
        })
    };

    // T1: data/tick/quote/warm_up eligibility (Bab 6 step 2, K-51 A9, P-04, P-08, M9).
    if !input.previous_trading_day_eligible {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "previous_bar_not_fresh",
            input.prior_direction,
        );
    }
    if input.warm_up_active {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "warm_up",
            input.prior_direction,
        );
    }
    if input.tick_size <= Decimal::ZERO {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "tick_invalid",
            input.prior_direction,
        );
    }
    let Some(quote) = input.signal_quote.as_ref() else {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "quote_unavailable",
            input.prior_direction,
        );
    };
    // T2: warmup count < 300 eligible bars (L-08, M5).
    if ind.bar_count < EWMAC_WARMUP_BARS {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "bars_below_300",
            input.prior_direction,
        );
    }
    let (Some(vol), Some(forecast), Some(atr20)) = (ind.volatility, ind.forecast, ind.atr20) else {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "volatility_zero",
            input.prior_direction,
        );
    };
    if vol <= Decimal::ZERO {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "volatility_zero",
            input.prior_direction,
        );
    }

    // AUD-P0-RESEARCH-26: route normalized forecast through `combine_forecasts_and_gates` (M7).
    let decls = vec![SourceDeclaration {
        id: EWMAC_SOURCE_ID.to_string(),
        version: EWMAC_STRATEGY_VERSION.to_string(),
        family: EWMAC_SIGNAL_FAMILY.to_string(),
        output: SourceOutputContract::Forecast {
            definition: "clamp((EMA16 - EMA64) / EWMA32_vol * 4.1, -20, 20)".to_string(),
            scale_min: input.forecast_config.scale_min,
            scale_max: input.forecast_config.scale_max,
        },
    }];
    let values = vec![ForecastValue {
        source_id: EWMAC_SOURCE_ID.to_string(),
        family: EWMAC_SIGNAL_FAMILY.to_string(),
        value: forecast,
        decision_time: input.decision_time,
    }];
    let combined = combine_forecasts_and_gates(
        &decls,
        &values,
        &[],
        None,
        input.forecast_config,
        input.decision_time,
    )?;

    let new_direction = match combined.decision {
        CombinedDecision::Abstain => {
            // T4: |forecast| < threshold preserves prior direction (M8).
            return make_abstain(
                EwmacDecisionKind::AbstainNoSetup,
                "below_threshold",
                input.prior_direction,
            );
        }
        CombinedDecision::Candidate => match combined.direction {
            Some(dir) => dir,
            None => {
                return make_abstain(
                    EwmacDecisionKind::AbstainNoSetup,
                    "below_threshold",
                    input.prior_direction,
                );
            }
        },
        CombinedDecision::BlockedByGate => {
            return make_abstain(
                EwmacDecisionKind::AbstainInsufficientData,
                "blocked_by_gate",
                input.prior_direction,
            );
        }
    };

    // T3: initial direction is recorded without issuing a signal (P-05, M6).
    let Some(prev_dir) = input.prior_direction else {
        return make_abstain(
            EwmacDecisionKind::AbstainNoSetup,
            "initial_direction",
            Some(new_direction),
        );
    };
    // T5: unchanged direction.
    if new_direction == prev_dir {
        return make_abstain(
            EwmacDecisionKind::AbstainNoSetup,
            "direction_unchanged",
            Some(prev_dir),
        );
    }

    // T6: direction flipped, check calendar covers full 250 trading day timeout (D-1, K-55, M27).
    let Ok(timeout_utc) = compute_timeout_utc(
        input.calendar,
        input.instrument,
        input.decision_time.date_naive(),
    ) else {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "timeout_calendar_not_covered",
            Some(prev_dir),
        );
    };

    // Entry limit & SL computed strictly from `mid_signal` (L-14, L-16, P-08, P-09, M10, M11).
    let mid_signal = quote.mid;
    let (entry_limit_price, stop_loss) = match new_direction {
        Direction::Long => (
            round_down_to_increment(mid_signal + EWMAC_ENTRY_ATR_MULT * atr20, input.tick_size)?,
            round_down_to_increment(mid_signal - EWMAC_SL_ATR_MULT * atr20, input.tick_size)?,
        ),
        Direction::Short => (
            round_up_to_increment(mid_signal - EWMAC_ENTRY_ATR_MULT * atr20, input.tick_size)?,
            round_up_to_increment(mid_signal + EWMAC_SL_ATR_MULT * atr20, input.tick_size)?,
        ),
    };
    if entry_limit_price <= Decimal::ZERO || stop_loss <= Decimal::ZERO {
        return make_abstain(
            EwmacDecisionKind::AbstainInsufficientData,
            "price_not_positive",
            Some(prev_dir),
        );
    }

    let entry_zone_low = mid_signal.min(entry_limit_price);
    let entry_zone_high = mid_signal.max(entry_limit_price);
    let reversal_id = compute_reversal_id(
        EWMAC_STRATEGY_ID,
        EWMAC_STRATEGY_VERSION,
        input.instrument,
        input.decision_time,
        new_direction,
    );
    let expiry_utc = input.decision_time + Duration::hours(EWMAC_EXPIRY_HOURS);

    // T7: emit or record failure of ExitEvent for prior signal (D-2, K-55).
    let (prior_signal_exit_status, exit_event, exit_event_failure) =
        if let Some(prior_sig) = input.prior_signal {
            let emitted = emit_reversal_exit_event(
                prior_sig,
                &signal_id,
                input.decision_time,
                input.prior_exit_seq_state,
            )?;
            (emitted.status, emitted.event, emitted.failure)
        } else {
            (PriorExitEventStatus::NotApplicable, None, None)
        };

    let candidate = EwmacSignalCandidate {
        signal_id: signal_id.clone(),
        reversal_id,
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
        engine_version: input.engine_version.to_string(),
        instrument: input.instrument.to_string(),
        decision_time: input.decision_time,
        direction: new_direction,
        exit_kind: ExitKind::SignalReversal,
        mid_signal,
        entry_limit_price,
        entry_zone_low,
        entry_zone_high,
        stop_loss,
        expiry_utc,
        timeout_utc,
        timeout_calendar_version: input.calendar.version.clone(),
        timeout_calendar_sha256: input.calendar.sha256.clone(),
        invalidation_conditions: vec![
            "stop_loss_hit".to_string(),
            "signal_direction_reversal".to_string(),
            "order_expiry_24h".to_string(),
            "timeout_250_trading_days".to_string(),
        ],
        prior_signal_exit_status,
        legs: vec![EwmacLegSpec {
            direction: new_direction,
            risk_fraction: Decimal::ONE,
        }],
        data_origin: input.data_origin,
    };

    let (supporting_evidence, opposing_evidence) = build_evidence_items(
        Some(new_direction),
        ind.bar_count,
        Some(forecast),
        EwmacDecisionKind::SignalCandidate,
        None,
    );
    let record = EwmacDecisionRecord {
        signal_id,
        decision_time: input.decision_time,
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
        engine_version: input.engine_version.to_string(),
        instrument: input.instrument.to_string(),
        calendar_version: input.calendar.version.clone(),
        calendar_sha256: input.calendar.sha256.clone(),
        config_versions_sha256: input.config_versions_sha256.clone(),
        decision: EwmacDecisionKind::SignalCandidate,
        reason: None,
        eligible_bar_count: ind.bar_count,
        ema16: opt_dec_to_audited(ind.ema16, "unavailable"),
        ema64: opt_dec_to_audited(ind.ema64, "unavailable"),
        volatility: AuditedValue::known(vol),
        forecast: AuditedValue::known(forecast),
        atr20: AuditedValue::known(atr20),
        direction_before: Some(prev_dir),
        direction_after: Some(new_direction),
        signal_quote: Some(quote.clone()),
        session_status,
        event_status: input.event_status,
        warm_up_status: input.warm_up_status.to_string(),
        supporting_evidence,
        opposing_evidence,
        instrument_origin: "user_selected".to_string(),
        promotion_status: "research".to_string(),
        data_origin: input.data_origin,
        prior_signal_exit_status,
        candidate: Some(candidate.clone()),
        exit_event,
        exit_event_failure,
    };
    record.validate()?;

    Ok(EwmacDecisionStepOutcome {
        record,
        next_direction: Some(new_direction),
        next_last_signal: Some(candidate),
        // Exit event numbers are per signal: the new signal starts with none applied.
        next_exit_seq_state: ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        },
    })
}
