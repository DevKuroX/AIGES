use std::collections::BTreeSet;

use rust_decimal::Decimal;

use super::money::compute_money;
use super::{
    ExitEvent, ExitEventLogEntry, ExitEventResult, ExitReason, ExitRecord, FillDirection,
    FillError, FillInput, FillKind, FillNote, FillOutcome, FillRecord, FillStatus, Interval,
    QualityParams, QualityReport, Quote, TimeMs, ZoneFlag, FILL_SIMULATOR_VERSION,
};

/// Resolved signal levels in points.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Levels {
    pub dir: FillDirection,
    pub zone_lo: i64,
    pub zone_hi: i64,
    /// Worst entry price: zone top for long, zone bottom for short (`SAKSI-C02`).
    pub limit: i64,
    pub sl: i64,
    pub tp: Option<i64>,
}

/// Run-level entry point: a run configuration with `latency_ms <= 0` is rejected
/// (`P0B-04-A15`). The pure core [`simulate_fill`] keeps the inclusive boundary of
/// `SAKSI-C01` and accepts 0.
pub fn simulate_run(input: &FillInput<'_>) -> Result<FillOutcome, FillError> {
    if input.params.latency_ms <= 0 {
        return Err(FillError::NonPositiveLatency(input.params.latency_ms));
    }
    simulate_fill(input)
}

/// Simulates one hypothetical limit order and the position it opens.
pub fn simulate_fill(input: &FillInput<'_>) -> Result<FillOutcome, FillError> {
    validate(input)?;
    let p = input.params;
    let s = input.signal;
    let tick = input.instrument.tick_points;
    let latency = p.latency_ms;

    let (usable, quality) = scan_quality(input.quotes, &p.quality);
    let mut out = FillOutcome {
        simulator_version: FILL_SIMULATOR_VERSION,
        params_version: p.version.clone(),
        status: FillStatus::ExpiredUnfilled,
        fill: None,
        exit: None,
        ambiguous: false,
        stale_mark: None,
        cancel_t: None,
        notes: Vec::new(),
        exit_event_log: Vec::new(),
        quality,
        money: None,
    };

    // SAKSI-C05: levels off the grid make the signal not executable.
    let levels = match resolve_levels(input) {
        Ok(l) => l,
        Err(FillError::PriceOffGrid { raw, digits }) => {
            out.status = FillStatus::NotExecutable;
            out.notes.push(FillNote::PriceOffGrid { raw, digits });
            return Ok(out);
        }
        Err(e) => return Err(e),
    };

    // SAKSI-C06: signal issued while the instrument cannot be traded.
    if in_any(input.non_tradable, s.t0) {
        out.status = FillStatus::Blocked;
        out.notes.push(FillNote::BlockedNonTradable);
        return Ok(out);
    }

    let (accepted, rejects) = validate_events(input.exit_events, &s.signal_id);
    out.exit_event_log = rejects;

    // Order creation (batch P0C-01 Bab 4.3, FR-EVENT-03, SAKSI-C01).
    let eval_t = s.account_eval_t.unwrap_or(s.t0);
    let active_t = eval_t.checked_add(latency).ok_or(FillError::TimeOverflow)?;
    let not_created = if in_any(input.lockouts, s.t0) || in_any(input.lockouts, eval_t) {
        Some(FillStatus::NotCreatedLockout)
    } else if active_t > s.expiry {
        Some(FillStatus::NotCreatedExpired)
    } else if input
        .lockouts
        .iter()
        .any(|l| l.start <= active_t && l.end > eval_t)
    {
        Some(FillStatus::NotCreatedLockout)
    } else {
        None
    };
    if let Some(status) = not_created {
        out.status = status;
        finish_event_log(&mut out, &accepted, None, None, None);
        return Ok(out);
    }

    // First LOCKOUT starting after activation cancels the order at start + latency (inclusive).
    let cancel_t = match input.lockouts.iter().find(|l| l.start > active_t) {
        Some(l) => Some(
            l.start
                .checked_add(latency)
                .ok_or(FillError::TimeOverflow)?,
        ),
        None => None,
    };

    // Entry: limit order active from active_t until expiry or cancellation.
    let mut fill: Option<(usize, FillRecord)> = None;
    let mut seen_eligible = false;
    for (pos, q) in usable.iter().enumerate() {
        if input.cancel_confirmed && cancel_t.is_some_and(|c| q.t >= c) {
            break;
        }
        if q.t > s.expiry {
            break;
        }
        if q.t < active_t || in_any(input.non_tradable, q.t) {
            continue;
        }
        let crossed = match levels.dir {
            FillDirection::Long => q.ask <= levels.limit.saturating_sub(tick),
            FillDirection::Short => q.bid >= levels.limit.saturating_add(tick),
        };
        let first = !seen_eligible;
        seen_eligible = true;
        if !crossed {
            continue;
        }
        let record = if first {
            let price = match levels.dir {
                FillDirection::Long => q.ask,
                FillDirection::Short => q.bid,
            };
            let zone_flag = match levels.dir {
                FillDirection::Long if price < levels.zone_lo => Some(ZoneFlag::BelowZone),
                FillDirection::Short if price > levels.zone_hi => Some(ZoneFlag::AboveZone),
                _ => None,
            };
            FillRecord {
                t: q.t,
                seq: q.seq,
                price,
                kind: FillKind::MarketableAtActivation,
                zone_flag,
            }
        } else {
            FillRecord {
                t: q.t,
                seq: q.seq,
                price: levels.limit,
                kind: FillKind::RestingCrossed,
                zone_flag: None,
            }
        };
        fill = Some((pos, record));
        break;
    }

    let Some((fill_pos, fill_rec)) = fill else {
        out.status = match cancel_t {
            Some(c) if c <= s.expiry => {
                if input.cancel_confirmed {
                    // Bab 4.3 (lead, B-A4): `cancel_t` is reported for CANCELLED only.
                    out.cancel_t = Some(c);
                    FillStatus::Cancelled
                } else {
                    FillStatus::CancelUnconfirmed
                }
            }
            _ => {
                if bar_touched_zone(input, &levels, active_t) {
                    out.notes.push(FillNote::BarTouchNoQuoteEvidence);
                    FillStatus::UnfilledNoQuoteEvidence
                } else {
                    FillStatus::ExpiredUnfilled
                }
            }
        };
        finish_event_log(&mut out, &accepted, None, None, None);
        return Ok(out);
    };
    out.fill = Some(fill_rec);

    // Position: checked from the next quote (P0B-04-A14); LOCKOUT does not touch it.
    let slip = p.slippage_points;
    let mut consumed: Option<usize> = None;
    let mut exit: Option<ExitRecord> = None;
    let mut incomplete = false;
    let fill_quote = usable[fill_pos];
    let mut prev_t = fill_quote.t;
    let mut prev_mark = exit_side(levels.dir, &fill_quote);
    for q in usable.iter().skip(fill_pos + 1) {
        if in_any(input.non_tradable, q.t) {
            continue;
        }
        if input
            .non_tradable
            .iter()
            .any(|iv| iv.start > prev_t && iv.start <= q.t)
        {
            // Bab 4.3 (B-A4): the mark before the last closure is kept.
            if out.stale_mark.is_none() {
                out.notes.push(FillNote::FrozenNonTradable);
            }
            out.stale_mark = Some(prev_mark);
        }
        let (sl_hit, tp_hit) = protective_hits(&levels, q, tick);
        if let Some(max_gap) = p.quality.max_feed_gap_ms {
            let gap =
                q.t.saturating_sub(prev_t)
                    .saturating_sub(overlap(input.non_tradable, prev_t, q.t));
            if gap > max_gap && (sl_hit || tp_hit) {
                out.quality.feed_gaps.push((prev_t, q.t));
                out.notes.push(FillNote::FeedGapSpansLevel {
                    from: prev_t,
                    to: q.t,
                });
                incomplete = true;
                break;
            }
        }
        let market = match levels.dir {
            FillDirection::Long => q.bid.saturating_sub(slip),
            FillDirection::Short => q.ask.saturating_add(slip),
        };
        let due = due_event(&accepted, latency, q.t);
        let hit = if sl_hit {
            Some((market, ExitReason::Sl))
        } else if let (true, Some(tp)) = (tp_hit, levels.tp) {
            Some((tp, ExitReason::Tp))
        } else if due.is_some() {
            consumed = due;
            Some((market, ExitReason::ExitEvent))
        } else if q.t >= s.timeout {
            Some((market, ExitReason::Timeout))
        } else {
            None
        };
        if let Some((price, reason)) = hit {
            exit = Some(ExitRecord {
                t: q.t,
                seq: Some(q.seq),
                price,
                reason,
            });
            break;
        }
        prev_t = q.t;
        prev_mark = exit_side(levels.dir, q);
    }

    // Bar-only exits after the tick record ends (SAKSI-C03, K-58 butir 1). A bar counts
    // when it closes after the last tick (Bab 4.3, B-A1), even if it opened earlier.
    if exit.is_none() && !incomplete {
        let last_tick_t = usable.iter().map(|x| x.t).max().unwrap_or(fill_rec.t);
        let mut bars: Vec<_> = input
            .bars_after_fill
            .iter()
            .filter(|b| b.close_t > last_tick_t)
            .collect();
        bars.sort_by_key(|b| b.open_t);
        for b in bars {
            let (sl_hit, tp_hit) = match levels.dir {
                FillDirection::Long => (
                    b.low <= levels.sl,
                    levels
                        .tp
                        .is_some_and(|tp| b.high >= tp.saturating_add(tick)),
                ),
                FillDirection::Short => (
                    b.high >= levels.sl,
                    levels.tp.is_some_and(|tp| b.low <= tp.saturating_sub(tick)),
                ),
            };
            let ev_due = due_event(&accepted, latency, b.close_t).is_some();
            let timeout_due = b.close_t >= s.timeout;
            // The touch may precede the position: never let that path favour the result.
            let before_fill = b.open_t < fill_rec.t;
            if sl_hit {
                let price = match levels.dir {
                    FillDirection::Long => levels.sl.min(b.open).saturating_sub(slip),
                    FillDirection::Short => levels.sl.max(b.open).saturating_add(slip),
                };
                if tp_hit {
                    out.ambiguous = true;
                    out.notes.push(FillNote::BarSlAndTpAmbiguous);
                } else if ev_due {
                    out.ambiguous = true;
                    out.notes.push(FillNote::BarSlAndExitEventAmbiguous);
                } else if before_fill {
                    out.ambiguous = true;
                    out.notes.push(FillNote::BarStartsBeforeFillAmbiguous);
                }
                exit = Some(ExitRecord {
                    t: b.close_t,
                    seq: None,
                    price,
                    reason: ExitReason::Sl,
                });
                break;
            }
            if tp_hit && (before_fill || ev_due || timeout_due) {
                out.notes.push(FillNote::BarTpUnresolved);
                incomplete = true;
                break;
            }
            if let (true, Some(tp)) = (tp_hit, levels.tp) {
                exit = Some(ExitRecord {
                    t: b.close_t,
                    seq: None,
                    price: tp,
                    reason: ExitReason::Tp,
                });
                break;
            }
            if ev_due || timeout_due {
                out.notes.push(FillNote::BarOnlyMarketExitNoQuote);
                incomplete = true;
                break;
            }
        }
    }

    out.exit = exit;
    finish_event_log(&mut out, &accepted, Some(fill_rec.t), consumed, exit);
    out.status = match (exit, incomplete) {
        (_, true) => FillStatus::Incomplete,
        (Some(x), false) => {
            match compute_money(input, &levels, &fill_rec, &fill_quote, &x, &usable) {
                Some(m) => {
                    out.money = Some(m);
                    FillStatus::FilledClosed
                }
                None => {
                    out.notes.push(FillNote::ConversionUnavailable);
                    FillStatus::Incomplete
                }
            }
        }
        (None, false) => FillStatus::OpenAtEnd,
    };
    Ok(out)
}

fn exit_side(dir: FillDirection, q: &Quote) -> i64 {
    match dir {
        FillDirection::Long => q.bid,
        FillDirection::Short => q.ask,
    }
}

/// SL is a stop: touched on the exit side. TP is a resting limit: must be crossed by a tick
/// (`SAKSI-C02`, `C04`).
fn protective_hits(levels: &Levels, q: &Quote, tick: i64) -> (bool, bool) {
    match levels.dir {
        FillDirection::Long => (
            q.bid <= levels.sl,
            levels.tp.is_some_and(|tp| q.bid >= tp.saturating_add(tick)),
        ),
        FillDirection::Short => (
            q.ask >= levels.sl,
            levels.tp.is_some_and(|tp| q.ask <= tp.saturating_sub(tick)),
        ),
    }
}

/// First accepted event whose execution time `t + latency` has come. An event issued before
/// the fill still applies to the position (`SAKSI-C11`, Bab 4.3, B-A2); the caller only
/// offers quotes after the filling one.
fn due_event(accepted: &[&ExitEvent], latency: i64, t: TimeMs) -> Option<usize> {
    accepted
        .iter()
        .position(|e| e.t.saturating_add(latency) <= t)
}

fn finish_event_log(
    out: &mut FillOutcome,
    accepted: &[&ExitEvent],
    fill_t: Option<TimeMs>,
    consumed: Option<usize>,
    exit: Option<ExitRecord>,
) {
    for (i, e) in accepted.iter().enumerate() {
        let result = if consumed == Some(i) {
            ExitEventResult::Executed
        } else if fill_t.is_none() {
            ExitEventResult::NotApplicableNoPosition
        } else if exit.is_some() {
            ExitEventResult::NotApplicableClosed
        } else {
            ExitEventResult::Pending
        };
        out.exit_event_log.push(ExitEventLogEntry {
            event_id: e.event_id.clone(),
            result,
        });
    }
}

/// `SAKSI-C11`: duplicate, out-of-order, or foreign events are logged, not executed.
fn validate_events<'a>(
    events: &'a [ExitEvent],
    signal_id: &str,
) -> (Vec<&'a ExitEvent>, Vec<ExitEventLogEntry>) {
    let mut accepted = Vec::new();
    let mut rejects = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut last: Option<(u64, TimeMs)> = None;
    for e in events {
        let result = if e.signal_id != signal_id {
            Some(ExitEventResult::IgnoredOtherSignal)
        } else if seen.contains(e.event_id.as_str()) {
            Some(ExitEventResult::NotApplicableDuplicate)
        } else if last.is_some_and(|(seq, t)| e.seq <= seq || e.t < t) {
            Some(ExitEventResult::RejectedOutOfOrder)
        } else {
            None
        };
        match result {
            Some(r) => rejects.push(ExitEventLogEntry {
                event_id: e.event_id.clone(),
                result: r,
            }),
            None => {
                seen.insert(e.event_id.as_str());
                last = Some((e.seq, e.t));
                accepted.push(e);
            }
        }
    }
    (accepted, rejects)
}

/// Wick evidence only: a bar in the active window that reaches the limit, without any quote.
fn bar_touched_zone(input: &FillInput<'_>, levels: &Levels, active_t: TimeMs) -> bool {
    input.entry_bars.iter().any(|b| {
        b.close_t >= active_t
            && b.open_t <= input.signal.expiry
            && match levels.dir {
                FillDirection::Long => b.low <= levels.limit,
                FillDirection::Short => b.high >= levels.limit,
            }
    })
}

fn in_any(intervals: &[Interval], t: TimeMs) -> bool {
    intervals.iter().any(|iv| iv.contains(t))
}

/// Milliseconds of `(from, to)` covered by non-tradable intervals (not counted as feed gap).
fn overlap(intervals: &[Interval], from: TimeMs, to: TimeMs) -> i64 {
    intervals
        .iter()
        .map(|iv| iv.end.min(to).saturating_sub(iv.start.max(from)).max(0))
        .fold(0_i64, i64::saturating_add)
}

/// Flags quotes; returns the usable ones (valid, not duplicate, in order) in record order.
fn scan_quality(quotes: &[Quote], qp: &QualityParams) -> (Vec<Quote>, QualityReport) {
    let mut report = QualityReport::default();
    let mut usable = Vec::new();
    let mut seen: BTreeSet<(TimeMs, u64)> = BTreeSet::new();
    let mut last: Option<(TimeMs, u64)> = None;
    for (i, q) in quotes.iter().enumerate() {
        if q.bid <= 0 || q.ask <= 0 || q.bid >= q.ask {
            report.invalid.push(i);
            continue;
        }
        let key = (q.t, q.seq);
        if seen.contains(&key) {
            report.duplicates.push(i);
            continue;
        }
        if last.is_some_and(|l| key < l) {
            report.out_of_order.push(i);
            continue;
        }
        seen.insert(key);
        last = Some(key);
        if let (Some(reference), Some(mult)) =
            (qp.reference_spread_points, qp.spread_spike_multiple)
        {
            if q.ask.saturating_sub(q.bid) > reference.saturating_mul(mult) {
                report.spread_spikes.push(i);
            }
        }
        if let (Some(max), Some(recv)) = (qp.max_clock_skew_ms, q.received_t) {
            if recv.saturating_sub(q.t).saturating_abs() > max {
                report.clock_skew.push(i);
            }
        }
        usable.push(*q);
    }
    (usable, report)
}

fn resolve_levels(input: &FillInput<'_>) -> Result<Levels, FillError> {
    let ins = input.instrument;
    let s = input.signal;
    let a = ins.to_points(&s.entry_zone.0)?;
    let b = ins.to_points(&s.entry_zone.1)?;
    let sl = ins.to_points(&s.sl)?;
    let tp = match &s.tp {
        Some(t) => Some(ins.to_points(t)?),
        None => None,
    };
    if a > b {
        return Err(FillError::InvalidEntryZone);
    }
    let limit = match s.direction {
        FillDirection::Long => b,
        FillDirection::Short => a,
    };
    let ok = match s.direction {
        FillDirection::Long => sl < limit && tp.is_none_or(|t| t > limit),
        FillDirection::Short => sl > limit && tp.is_none_or(|t| t < limit),
    };
    if !ok {
        return Err(FillError::InvalidProtectiveLevels);
    }
    Ok(Levels {
        dir: s.direction,
        zone_lo: a,
        zone_hi: b,
        limit,
        sl,
        tp,
    })
}

fn validate(input: &FillInput<'_>) -> Result<(), FillError> {
    let p = input.params;
    let s = input.signal;
    let ins = input.instrument;
    if p.latency_ms < 0 {
        return Err(FillError::NegativeLatency(p.latency_ms));
    }
    if p.slippage_points < 0 {
        return Err(FillError::NegativeSlippage(p.slippage_points));
    }
    if ins.digits > 12 {
        return Err(FillError::InvalidInstrument("digits must be <= 12"));
    }
    if ins.tick_points <= 0 {
        return Err(FillError::InvalidInstrument("tick_points must be > 0"));
    }
    if ins.contract_size <= Decimal::ZERO {
        return Err(FillError::InvalidInstrument("contract_size must be > 0"));
    }
    if ins.lot_step <= Decimal::ZERO || ins.lot_min <= Decimal::ZERO {
        return Err(FillError::InvalidInstrument(
            "lot_step and lot_min must be > 0",
        ));
    }
    if p.lots <= Decimal::ZERO {
        return Err(FillError::NonPositiveLots);
    }
    if p.lots < ins.lot_min {
        return Err(FillError::LotsBelowMinimum);
    }
    if !(p.lots % ins.lot_step).is_zero() {
        return Err(FillError::LotsOffStep);
    }
    if s.expiry < s.t0 {
        return Err(FillError::ExpiryBeforeT0);
    }
    if s.timeout < s.t0 {
        return Err(FillError::TimeoutBeforeT0);
    }
    if s.account_eval_t.is_some_and(|e| e < s.t0) {
        return Err(FillError::AccountEvalBeforeT0);
    }
    for iv in input.non_tradable.iter().chain(input.lockouts) {
        if iv.start >= iv.end {
            return Err(FillError::InvalidInterval {
                start: iv.start,
                end: iv.end,
            });
        }
    }
    if input.lockouts.windows(2).any(|w| w[0].start > w[1].start) {
        return Err(FillError::LockoutsNotSorted);
    }
    for b in input.entry_bars.iter().chain(input.bars_after_fill) {
        let ok = b.open_t <= b.close_t
            && b.low <= b.high
            && (b.low..=b.high).contains(&b.open)
            && (b.low..=b.high).contains(&b.close);
        if !ok {
            return Err(FillError::InvalidBar { open_t: b.open_t });
        }
    }
    if let Some(sw) = &p.swap {
        if sw.rollover_minute_utc >= 24 * 60 {
            return Err(FillError::InvalidSwapProfile);
        }
    }
    Ok(())
}
