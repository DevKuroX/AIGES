//! Rule tests for the fill model: batch P0C-01 Bab 4.3 boundaries (1 ms before, at, after),
//! long/short mirror symmetry, seeded property tests, typed input errors, proportion gate.

mod common;

use aiges_saksi_stats::fill::{
    proportion_report, simulate_fill, simulate_run, Bar, ExitEvent, ExitEventResult, ExitReason,
    FillDirection, FillError, FillKind, FillNote, FillOutcome, FillStatus, Interval, PriceInput,
    ProportionConclusion, Quote, ZoneFlag,
};
use common::{load, Fixture};
use rust_decimal::Decimal;

const T0: i64 = 1_736_121_600_000; // 2025-01-06T00:00:00Z, t0 of E-01
const LAT: i64 = 500;
const DAY: i64 = 86_400_000;
const EXPIRY: i64 = T0 + DAY;
const MIRROR: i64 = 220_000;

fn base() -> Fixture {
    load("E-01").0
}

fn q(t: i64, seq: u64, bid: i64, ask: i64) -> Quote {
    Quote {
        t,
        seq,
        bid,
        ask,
        received_t: None,
    }
}

/// Order resting (never marketable) until a crossing quote at `cross_t`.
fn resting_with_cross(cross_t: Option<i64>) -> Fixture {
    let mut f = base();
    f.quotes = vec![q(T0 + 600, 0, 110070, 110080)];
    if let Some(t) = cross_t {
        f.quotes.push(q(t, 1, 110035, 110045));
    }
    f.quotes.sort_by_key(|x| (x.t, x.seq));
    f
}

fn lockout(start: i64, end: i64) -> Interval {
    Interval { start, end }
}

fn mp(p: &PriceInput) -> PriceInput {
    match p {
        PriceInput::Points(x) => PriceInput::Points(MIRROR - x),
        PriceInput::Decimal(d) => PriceInput::Decimal(Decimal::new(MIRROR, 5) - d),
    }
}

fn mirror(f: &Fixture) -> Fixture {
    let mut m = f.clone();
    m.signal.direction = match f.signal.direction {
        FillDirection::Long => FillDirection::Short,
        FillDirection::Short => FillDirection::Long,
    };
    m.signal.entry_zone = (mp(&f.signal.entry_zone.1), mp(&f.signal.entry_zone.0));
    m.signal.sl = mp(&f.signal.sl);
    m.signal.tp = f.signal.tp.as_ref().map(mp);
    m.quotes = f
        .quotes
        .iter()
        .map(|x| Quote {
            bid: if x.ask > 0 { MIRROR - x.ask } else { x.ask },
            ask: if x.bid > 0 { MIRROR - x.bid } else { x.bid },
            ..*x
        })
        .collect();
    let mb = |b: &Bar| Bar {
        open: MIRROR - b.open,
        high: MIRROR - b.low,
        low: MIRROR - b.high,
        close: MIRROR - b.close,
        ..*b
    };
    m.entry_bars = f.entry_bars.iter().map(mb).collect();
    m.bars_after_fill = f.bars_after_fill.iter().map(mb).collect();
    if let Some(sw) = &mut m.params.swap {
        std::mem::swap(&mut sw.long_points_per_lot, &mut sw.short_points_per_lot);
    }
    m
}

/// What the mirrored scenario must produce, derived from the long outcome.
fn mirror_outcome(o: &FillOutcome, keep_money: bool) -> FillOutcome {
    let mut m = o.clone();
    if let Some(f) = &mut m.fill {
        f.price = MIRROR - f.price;
        f.zone_flag = f.zone_flag.map(|z| match z {
            ZoneFlag::BelowZone => ZoneFlag::AboveZone,
            ZoneFlag::AboveZone => ZoneFlag::BelowZone,
        });
    }
    if let Some(x) = &mut m.exit {
        x.price = MIRROR - x.price;
    }
    m.stale_mark = o.stale_mark.map(|s| MIRROR - s);
    for n in &mut m.notes {
        if let FillNote::PriceOffGrid { raw, digits } = n {
            if let Ok(d) = raw.parse::<Decimal>() {
                *raw = (Decimal::new(MIRROR, *digits) - d).to_string();
            }
        }
    }
    if !keep_money {
        m.money = None;
    }
    m
}

/// Runs the scenario long and mirrored short; the short result must be the mirror image.
fn both(f: &Fixture) -> FillOutcome {
    let long = simulate_fill(&f.input()).expect("valid scenario");
    let short = simulate_fill(&mirror(f).input()).expect("valid mirrored scenario");
    let conv = f.conversion.is_some();
    let mut got = short.clone();
    if conv {
        got.money = None;
    }
    assert_eq!(
        got,
        mirror_outcome(&long, !conv),
        "short is not the mirror of long"
    );
    long
}

// ---------------------------------------------------------------- symmetry (criterion 3)

#[test]
fn every_reference_scenario_mirrors_to_short() {
    let dir = common::reference_dir().join("fixtures");
    let mut n = 0;
    for e in std::fs::read_dir(dir).expect("fixtures dir").flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("E-") || name.starts_with("Q-")) {
            continue;
        }
        let (f, _) = load(name.trim_end_matches(".json"));
        assert_eq!(f.signal.direction, FillDirection::Long, "{name}");
        both(&f);
        n += 1;
    }
    assert!(n >= 30, "only {n} scenarios mirrored");
}

#[test]
fn short_uses_bid_for_entry_and_ask_for_exit() {
    let (f, _) = load("E-05");
    let s = simulate_fill(&mirror(&f).input()).expect("valid");
    let fill = s.fill.expect("filled");
    let exit = s.exit.expect("exit");
    // Mirrored fill quote at .600 is bid 109960 / ask 109970: short sells at the bid.
    assert_eq!(fill.price, 109_960);
    // Mirrored SL quote bid 110190 / ask 110200: stop buys at the ask plus slippage.
    assert_eq!((exit.price, exit.reason), (110_202, ExitReason::Sl));
}

// ----------------------------------------------------- Bab 4.3 order creation (criterion 2)

#[test]
fn lockout_active_at_t0_boundaries() {
    // Ends 1 ms before, exactly at, and 1 ms after t0 ([start, end) half-open).
    for (end, want) in [
        (T0 - 1, FillStatus::OpenAtEnd),
        (T0, FillStatus::OpenAtEnd),
        (T0 + 1, FillStatus::NotCreatedLockout),
    ] {
        let mut f = base();
        f.lockouts = vec![lockout(T0 - 3_600_000, end)];
        assert_eq!(both(&f).status, want, "lockout end t0{:+}", end - T0);
    }
}

#[test]
fn lockout_at_signal_blocks_even_if_over_before_evaluation_case_11() {
    // Starts 1 ms before, at, and 1 ms after t0; always over before the account evaluation.
    let eval = T0 + 10_000;
    for (start, want) in [
        (T0 - 1, FillStatus::NotCreatedLockout),
        (T0, FillStatus::NotCreatedLockout),
        (T0 + 1, FillStatus::OpenAtEnd),
    ] {
        let mut f = base();
        f.signal.account_eval_t = Some(eval);
        f.quotes = vec![q(eval + LAT, 0, 110030, 110040)];
        f.lockouts = vec![lockout(start, T0 + 5_000)];
        assert_eq!(both(&f).status, want, "start t0{:+}", start - T0);
    }
}

#[test]
fn lockout_active_at_account_evaluation_boundaries() {
    let eval = T0 + 10_000;
    for (end, want) in [
        (eval - 1, FillStatus::OpenAtEnd),
        (eval, FillStatus::OpenAtEnd),
        (eval + 1, FillStatus::NotCreatedLockout),
    ] {
        let mut f = base();
        f.signal.account_eval_t = Some(eval);
        f.quotes = vec![q(eval + LAT, 0, 110030, 110040)];
        f.lockouts = vec![lockout(T0 + 1_000, end)];
        assert_eq!(both(&f).status, want, "end eval{:+}", end - eval);
    }
}

#[test]
fn activation_after_expiry_is_not_created_boundaries() {
    for (act, want) in [
        (EXPIRY - 1, FillStatus::OpenAtEnd),
        (EXPIRY, FillStatus::OpenAtEnd),
        (EXPIRY + 1, FillStatus::NotCreatedExpired),
    ] {
        let mut f = base();
        f.signal.account_eval_t = Some(act - LAT);
        f.quotes = vec![
            q(EXPIRY - 1, 0, 110030, 110040),
            q(EXPIRY, 1, 110030, 110040),
        ];
        assert_eq!(both(&f).status, want, "activation expiry{:+}", act - EXPIRY);
    }
}

#[test]
fn case_4_confirmed_exactly_at_24h_latency_500_and_0() {
    let mut f = base();
    f.signal.account_eval_t = Some(EXPIRY);
    f.quotes = vec![q(EXPIRY, 0, 110030, 110040)];
    assert_eq!(both(&f).status, FillStatus::NotCreatedExpired);
    f.params.latency_ms = 0;
    let o = both(&f);
    assert_eq!(o.status, FillStatus::OpenAtEnd);
    assert_eq!(o.fill.map(|x| x.t), Some(EXPIRY));
    // A run configuration still refuses latency 0 (P0B-04-A15).
    assert_eq!(
        simulate_run(&f.input()),
        Err(FillError::NonPositiveLatency(0))
    );
}

#[test]
fn lockout_between_evaluation_and_activation_case_8_boundaries() {
    let act = T0 + LAT;
    for (start, want) in [
        (act - 1, FillStatus::NotCreatedLockout),
        (act, FillStatus::NotCreatedLockout),
        (act + 1, FillStatus::OpenAtEnd),
    ] {
        let mut f = base();
        f.lockouts = vec![lockout(start, start + 60_000)];
        // Marketable quote before the cancellation would take effect.
        f.quotes = vec![q(act, 0, 110030, 110040)];
        assert_eq!(both(&f).status, want, "start act{:+}", start - act);
    }
}

#[test]
fn lockout_started_and_ended_before_evaluation_case_12() {
    let eval = T0 + 10_000;
    let mut f = base();
    f.signal.account_eval_t = Some(eval);
    f.quotes = vec![q(eval + LAT, 0, 110030, 110040)];
    f.lockouts = vec![lockout(T0 + 1_000, T0 + 2_000)];
    assert_eq!(both(&f).status, FillStatus::OpenAtEnd);
}

#[test]
fn case_1_no_old_position_evaluated_at_signal_active_plus_500() {
    let mut f = base();
    f.quotes = vec![
        q(T0 + 499, 0, 110030, 110040),
        q(T0 + 500, 1, 110031, 110041),
    ];
    let o = both(&f);
    assert_eq!(o.fill.map(|x| (x.t, x.price)), Some((T0 + 500, 110041)));
}

#[test]
fn case_2_evaluated_at_close_plus_700_keeps_levels() {
    let mut f = base();
    f.signal.account_eval_t = Some(T0 + 700);
    f.quotes = vec![
        q(T0 + 1_199, 0, 110030, 110040),
        q(T0 + 1_200, 1, 110031, 110041),
    ];
    let o = both(&f);
    assert_eq!(o.fill.map(|x| (x.t, x.price)), Some((T0 + 1_200, 110041)));
}

// --------------------------------------------------- Bab 4.3 cancellation (criterion 2)

#[test]
fn cancellation_is_inclusive_at_lockout_plus_latency_case_9() {
    let start = T0 + 3_600_000;
    let cancel = start + LAT;
    for (cross, want) in [
        (cancel - 1, FillStatus::OpenAtEnd),
        (cancel, FillStatus::Cancelled),
        (cancel + 1, FillStatus::Cancelled),
    ] {
        let mut f = resting_with_cross(Some(cross));
        f.lockouts = vec![lockout(start, start + 60_000)];
        let o = both(&f);
        assert_eq!(o.status, want, "quote cancel{:+}", cross - cancel);
        if want == FillStatus::Cancelled {
            assert_eq!(o.cancel_t, Some(cancel));
            assert!(o.fill.is_none());
        } else {
            assert_eq!(o.fill.map(|x| x.kind), Some(FillKind::RestingCrossed));
        }
    }
}

#[test]
fn cancellation_versus_expiry_boundaries() {
    for (cancel, want) in [
        (EXPIRY - 1, FillStatus::Cancelled),
        (EXPIRY, FillStatus::Cancelled),
        (EXPIRY + 1, FillStatus::ExpiredUnfilled),
    ] {
        let mut f = resting_with_cross(None);
        f.lockouts = vec![lockout(cancel - LAT, cancel + 60_000)];
        let o = both(&f);
        assert_eq!(o.status, want, "cancel expiry{:+}", cancel - EXPIRY);
        assert_eq!(o.cancel_t.is_some(), want == FillStatus::Cancelled);
    }
}

#[test]
fn unconfirmed_cancellation_is_not_cancelled_and_fill_is_kept_case_13() {
    let start = T0 + 3_600_000;
    let cancel = start + LAT;
    for cross in [cancel - 1, cancel, cancel + 1] {
        let mut f = resting_with_cross(Some(cross));
        f.lockouts = vec![lockout(start, start + 60_000)];
        f.cancel_confirmed = false;
        let o = both(&f);
        assert_eq!(
            o.status,
            FillStatus::OpenAtEnd,
            "quote cancel{:+}",
            cross - cancel
        );
        assert_eq!(o.fill.map(|x| x.t), Some(cross));
    }
    let mut f = resting_with_cross(None);
    f.lockouts = vec![lockout(start, start + 60_000)];
    f.cancel_confirmed = false;
    let o = both(&f);
    assert_eq!(o.status, FillStatus::CancelUnconfirmed);
    assert_ne!(o.status, FillStatus::Cancelled);
}

#[test]
fn lockout_after_fill_leaves_position_case_10() {
    let (f, _) = load("E-05");
    let plain = both(&f);
    let fill_t = plain.fill.expect("filled").t;
    for start in [fill_t - 1, fill_t, fill_t + 1] {
        let mut g = f.clone();
        g.lockouts = vec![lockout(start, start + 7_200_000)];
        let o = both(&g);
        assert_eq!(o.exit, plain.exit, "lockout start fill{:+}", start - fill_t);
        assert_eq!(o.status, FillStatus::FilledClosed);
    }
}

#[test]
fn expiry_is_inclusive_for_fills() {
    for (t, want) in [
        (EXPIRY - 1, FillStatus::OpenAtEnd),
        (EXPIRY, FillStatus::OpenAtEnd),
        (EXPIRY + 1, FillStatus::ExpiredUnfilled),
    ] {
        let mut f = resting_with_cross(Some(t));
        f.lockouts.clear();
        assert_eq!(both(&f).status, want, "cross expiry{:+}", t - EXPIRY);
    }
}

// -------------------------------------------------------------- exits

#[test]
fn exit_event_wins_over_timeout_on_same_quote_case_19() {
    let (mut f, _) = load("E-13");
    let timeout = f.signal.timeout;
    f.quotes.truncate(3);
    f.quotes.push(q(timeout, 3, 110100, 110110));
    f.has_exit_events = true;
    f.exit_events = vec![ExitEvent {
        event_id: "X19".into(),
        signal_id: f.signal.signal_id.clone(),
        seq: 1,
        t: timeout - LAT,
    }];
    let o = both(&f);
    let x = o.exit.expect("exit");
    assert_eq!(
        (x.reason, x.t, x.price),
        (ExitReason::ExitEvent, timeout, 110098)
    );
    assert_eq!(o.exit_event_log[0].result, ExitEventResult::Executed);
}

#[test]
fn bar_only_sl_alone_is_not_ambiguous_k58() {
    let (mut f, _) = load("E-08");
    f.signal.tp = None;
    let o = both(&f);
    let x = o.exit.expect("exit");
    assert_eq!((x.reason, x.price), (ExitReason::Sl, 109_798));
    assert!(!o.ambiguous);
}

#[test]
fn bar_only_sl_with_due_exit_event_is_ambiguous_k58() {
    let (mut f, _) = load("E-08");
    f.signal.tp = None;
    f.has_exit_events = true;
    f.exit_events = vec![ExitEvent {
        event_id: "XB".into(),
        signal_id: f.signal.signal_id.clone(),
        seq: 1,
        t: f.bars_after_fill[0].open_t,
    }];
    let o = both(&f);
    assert!(o.ambiguous);
    assert_eq!(o.exit.map(|x| x.reason), Some(ExitReason::Sl));
}

#[test]
fn bar_only_sl_exit_uses_open_when_gapped_below_sl() {
    let (mut f, _) = load("E-08");
    f.bars_after_fill[0].open = 109_750;
    f.bars_after_fill[0].high = 110_600;
    let x = both(&f).exit.expect("exit");
    assert_eq!(x.price, 109_748);
}

#[test]
fn tp_needs_one_tick_penetration() {
    let (mut f, _) = load("E-09");
    f.quotes.truncate(3);
    f.quotes.push(q(T0 + 3_600_000, 3, 110500, 110510));
    let o = both(&f);
    assert_eq!(o.status, FillStatus::OpenAtEnd, "touching TP is not a fill");
    f.quotes[3].bid = 110501;
    f.quotes[3].ask = 110511;
    assert_eq!(both(&f).exit.map(|x| x.price), Some(110_500));
}

#[test]
fn entry_limit_needs_one_tick_penetration() {
    let mut f = base();
    f.quotes = vec![q(T0 + 600, 0, 110040, 110050)];
    assert_eq!(
        both(&f).status,
        FillStatus::ExpiredUnfilled,
        "ask at limit only touches"
    );
    f.quotes[0] = q(T0 + 600, 0, 110039, 110049);
    assert_eq!(both(&f).fill.map(|x| x.price), Some(110_049));
}

#[test]
fn conversion_uses_no_quote_after_valuation_time() {
    let (mut f, _) = load("E-21");
    let before = simulate_fill(&f.input()).expect("valid");
    let exit_t = before.exit.expect("exit").t;
    // A later quote with a very different rate must not move any money value.
    f.quotes.push(q(exit_t + 1, 99, 50_000, 50_010));
    let after = simulate_fill(&f.input()).expect("valid");
    assert_eq!(before, after);
    // A quote just before the exit is used only if it is the latest at exit time.
    let m = after.money.expect("money");
    assert_eq!(m.price_pnl.to_string(), "32.99");
}

// ------------------------------------------------------------ typed errors (criterion 6)

#[test]
fn off_grid_price_is_a_typed_error_and_not_executable() {
    let f = base();
    let err = f
        .instrument
        .to_points(&PriceInput::Decimal("1.098005".parse().expect("decimal")))
        .expect_err("off grid");
    assert_eq!(
        err,
        FillError::PriceOffGrid {
            raw: "1.098005".into(),
            digits: 5
        }
    );
    let (g, _) = load("E-18");
    let o = simulate_fill(&g.input()).expect("signal-level off grid is an outcome");
    assert_eq!(o.status, FillStatus::NotExecutable);
    assert!(matches!(o.notes[0], FillNote::PriceOffGrid { .. }));
}

#[test]
fn run_latency_zero_or_negative_is_rejected() {
    let mut f = base();
    for v in [0, -1] {
        f.params.latency_ms = v;
        assert_eq!(
            simulate_run(&f.input()),
            Err(FillError::NonPositiveLatency(v))
        );
    }
    assert_eq!(
        simulate_fill(&f.input()),
        Err(FillError::NegativeLatency(-1))
    );
    f.params.latency_ms = 1;
    assert!(simulate_run(&f.input()).is_ok());
}

#[test]
fn expiry_before_t0_is_rejected() {
    let mut f = base();
    f.signal.expiry = T0 - 1;
    assert_eq!(simulate_fill(&f.input()), Err(FillError::ExpiryBeforeT0));
    f.signal.expiry = T0;
    assert!(simulate_fill(&f.input()).is_ok());
}

#[test]
fn account_eval_before_t0_is_rejected() {
    let mut f = base();
    f.signal.account_eval_t = Some(T0 - 1);
    assert_eq!(
        simulate_fill(&f.input()),
        Err(FillError::AccountEvalBeforeT0)
    );
    f.signal.account_eval_t = Some(T0);
    assert!(simulate_fill(&f.input()).is_ok());
}

#[test]
fn zero_lots_and_bad_lots_are_rejected() {
    let mut f = base();
    f.params.lots = Decimal::ZERO;
    assert_eq!(simulate_fill(&f.input()), Err(FillError::NonPositiveLots));
    f.params.lots = "0.015".parse().expect("decimal");
    assert_eq!(simulate_fill(&f.input()), Err(FillError::LotsOffStep));
    f.params.lots = "0.005".parse().expect("decimal");
    assert_eq!(simulate_fill(&f.input()), Err(FillError::LotsBelowMinimum));
}

#[test]
fn malformed_intervals_and_bars_are_rejected() {
    let mut f = base();
    f.lockouts = vec![lockout(T0 + 10, T0 + 10)];
    assert!(matches!(
        simulate_fill(&f.input()),
        Err(FillError::InvalidInterval { .. })
    ));
    f.lockouts = vec![lockout(T0 + 20, T0 + 30), lockout(T0 + 10, T0 + 15)];
    assert_eq!(simulate_fill(&f.input()), Err(FillError::LockoutsNotSorted));
    let (mut g, _) = load("E-04");
    g.entry_bars[0].low = g.entry_bars[0].high + 1;
    assert!(matches!(
        simulate_fill(&g.input()),
        Err(FillError::InvalidBar { .. })
    ));
}

// ------------------------------------------------------------ proportions (criterion 7)

fn outcomes(expired: usize, filled: usize, ambiguous: usize) -> Vec<FillOutcome> {
    let e = simulate_fill(&load("E-02").0.input()).expect("E-02");
    let c = simulate_fill(&load("E-05").0.input()).expect("E-05");
    let a = simulate_fill(&load("E-08").0.input()).expect("E-08");
    assert_eq!(e.status, FillStatus::ExpiredUnfilled);
    assert!(a.ambiguous && !c.ambiguous);
    let mut v = vec![e; expired];
    v.extend(std::iter::repeat_n(c, filled - ambiguous));
    v.extend(std::iter::repeat_n(a, ambiguous));
    v
}

#[test]
fn proportion_exactly_ten_percent_is_not_inconclusive() {
    let r = proportion_report(&outcomes(1, 9, 0));
    assert_eq!(
        (r.expired_unfilled.count, r.expired_unfilled.denominator),
        (1, 10)
    );
    assert_eq!(r.conclusion, ProportionConclusion::WithinThreshold);
    let r = proportion_report(&outcomes(0, 10, 1));
    assert_eq!((r.ambiguous.count, r.ambiguous.denominator), (1, 10));
    assert_eq!(r.conclusion, ProportionConclusion::WithinThreshold);
}

#[test]
fn proportion_above_ten_percent_is_inconclusive() {
    // 2 / 19 = 10.5 %
    assert_eq!(
        proportion_report(&outcomes(2, 17, 0)).conclusion,
        ProportionConclusion::Inconclusive
    );
    assert_eq!(
        proportion_report(&outcomes(0, 19, 2)).conclusion,
        ProportionConclusion::Inconclusive
    );
}

#[test]
fn proportion_zero_denominator_is_no_conclusion_not_zero_percent() {
    let r = proportion_report(&[]);
    assert_eq!(r.conclusion, ProportionConclusion::NoData);
    assert_eq!(r.expired_unfilled.exceeds_pct(10), None);
    // Orders exist but none filled: the ambiguous share has no denominator.
    let r = proportion_report(&outcomes(1, 0, 0));
    assert_eq!(r.ambiguous.denominator, 0);
    assert_eq!(r.ambiguous.exceeds_pct(10), None);
    let blocked = simulate_fill(&load("E-20").0.input()).expect("E-20");
    let r = proportion_report(&[blocked]);
    assert_eq!(r.expired_unfilled.denominator, 0);
    assert_eq!(r.conclusion, ProportionConclusion::NoData);
}

// ------------------------------------------------------ property tests (criteria 3, 4, 5)

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
}

fn random_scenario(rng: &mut SplitMix64) -> Fixture {
    let mut f = base();
    let zone_hi = 110_050;
    let zone_lo = zone_hi - rng.range(0, 80);
    f.signal.entry_zone = (PriceInput::Points(zone_lo), PriceInput::Points(zone_hi));
    let sl = zone_lo - rng.range(20, 400);
    f.signal.sl = PriceInput::Points(sl);
    f.signal.tp = if rng.range(0, 1) == 1 {
        Some(PriceInput::Points(zone_hi + rng.range(20, 500)))
    } else {
        None
    };
    f.params.slippage_points = rng.range(0, 5);
    f.signal.timeout = T0 + rng.range(2, 20) * DAY;
    let n = rng.range(3, 40);
    let mut t = T0;
    let mut mid = 110_050 + rng.range(-60, 60);
    f.quotes.clear();
    for seq in 0..n {
        t += rng.range(1, 6 * 3_600_000);
        mid += rng.range(-120, 120);
        let spread = rng.range(1, 30);
        f.quotes.push(q(
            t,
            seq as u64,
            mid - spread / 2 - 1,
            mid + spread - spread / 2,
        ));
    }
    if rng.range(0, 2) == 0 {
        f.has_exit_events = true;
        f.exit_events = vec![ExitEvent {
            event_id: "XR".into(),
            signal_id: f.signal.signal_id.clone(),
            seq: 1,
            t: T0 + rng.range(0, 5 * DAY),
        }];
    }
    if rng.range(0, 3) == 0 {
        let s = T0 + rng.range(1, 2 * DAY);
        f.lockouts = vec![lockout(s, s + rng.range(1, 3_600_000))];
        f.cancel_confirmed = rng.range(0, 1) == 0;
    }
    f
}

#[test]
fn property_future_quotes_limit_and_sl_bounds_and_mirror() {
    let mut rng = SplitMix64(0x5AC5_1C01_B000_0001);
    let (mut closed, mut filled, mut sl_exits) = (0, 0, 0);
    for case in 0..600 {
        let f = random_scenario(&mut rng);
        let o = both(&f);
        let limit = 110_050;
        if let Some(fill) = o.fill {
            filled += 1;
            assert!(
                fill.price <= limit,
                "case {case}: limit filled worse than limit"
            );
        }
        if let Some(x) = o.exit {
            closed += 1;
            // Criterion 4: more quotes after the exit change nothing.
            // Appended after the last recorded quote, so they are in order and valid.
            let mut g = f.clone();
            let mut t = f.quotes.iter().map(|qq| qq.t).max().unwrap_or(x.t).max(x.t);
            for k in 0..rng.range(1, 10) {
                t += rng.range(1, 3_600_000);
                let mid = 110_000 + rng.range(-2_000, 2_000);
                g.quotes
                    .push(q(t, 1_000 + k as u64, mid, mid + rng.range(1, 30)));
            }
            assert_eq!(simulate_fill(&g.input()).expect("valid"), o, "case {case}");
            // And the record cut at the exit gives the same trade.
            let mut h = f.clone();
            h.quotes.retain(|qq| qq.t <= x.t);
            let cut = simulate_fill(&h.input()).expect("valid");
            assert_eq!(
                (
                    cut.status,
                    cut.fill,
                    cut.exit,
                    &cut.money,
                    &cut.exit_event_log
                ),
                (o.status, o.fill, o.exit, &o.money, &o.exit_event_log),
                "case {case}: cut record"
            );
            if x.reason == ExitReason::Sl {
                sl_exits += 1;
                let exec = f
                    .quotes
                    .iter()
                    .find(|qq| qq.t == x.t)
                    .expect("exit quote")
                    .bid;
                assert!(
                    x.price <= exec,
                    "case {case}: SL better than executable bid"
                );
            }
        }
    }
    assert!(closed >= 200, "only {closed} closed cases");
    assert!(
        filled >= 200 && sl_exits >= 50,
        "filled {filled}, sl {sl_exits}"
    );
}

#[test]
fn r_at_fill_is_empty_when_planned_risk_at_fill_not_positive() {
    // SL 109800, slippage 2, commission 0.70: ask 109791 gives (-9 + 2) points = -0.70 + 0.70 = 0.
    for (ask, at_fill, has_r) in [
        (109_790, "-0.10", false),
        (109_791, "0.00", false),
        (109_792, "0.10", true),
    ] {
        let mut f = base();
        f.quotes = vec![
            q(T0 + 600, 0, ask - 10, ask),
            q(T0 + 3_600_000, 1, 109_700, 109_710),
        ];
        let o = both(&f);
        let m = o.money.expect("closed trade");
        assert_eq!(m.planned_risk_at_fill.to_string(), at_fill, "ask {ask}");
        assert_eq!(m.r_at_fill.is_some(), has_r, "ask {ask}");
        assert_eq!(m.planned_risk_budget.to_string(), "25.90");
    }
}

#[test]
fn conversion_ignores_later_seq_at_the_exit_millisecond() {
    let (f, _) = load("E-21");
    let before = simulate_fill(&f.input()).expect("valid");
    let x = before.exit.expect("exit");
    let exit_seq = f
        .quotes
        .iter()
        .find(|qq| qq.t == x.t)
        .expect("exit quote")
        .seq;
    // Same millisecond, later sequence number, very different rate: not yet known at exit.
    let mut g = f.clone();
    g.quotes.push(q(x.t, exit_seq + 1, 50_000, 50_010));
    assert_eq!(
        simulate_fill(&g.input()).expect("valid").money,
        before.money
    );
}

// ------------------------------------------- P0C-01-B-FIX: lead decisions 1-5 (Bab 4.3)

const H: i64 = 3_600_000;
const FILL_T: i64 = T0 + 600; // E-01 fill quote

fn bar_at(open_t: i64, close_t: i64, high: i64, low: i64) -> Bar {
    Bar {
        open_t,
        close_t,
        open: 110_000,
        high,
        low,
        close: 110_000,
    }
}

#[test]
fn d1_bar_counts_when_it_closes_after_the_last_tick() {
    // Last tick at 10:30; bar 10:00..close breaks the SL.
    let last = T0 + 10 * H + H / 2;
    for (close, want) in [
        (last - 1, FillStatus::OpenAtEnd),
        (last, FillStatus::OpenAtEnd),
        (last + 1, FillStatus::FilledClosed),
    ] {
        let mut f = base();
        f.quotes.push(q(last, 3, 109_990, 110_000));
        f.bars_after_fill = vec![bar_at(T0 + 10 * H, close, 110_060, 109_700)];
        let o = both(&f);
        assert_eq!(o.status, want, "close last{:+}", close - last);
        if want == FillStatus::FilledClosed {
            let x = o.exit.expect("exit");
            assert_eq!((x.reason, x.t, x.price), (ExitReason::Sl, close, 109_798));
            assert!(!o.ambiguous, "bar opened after the fill");
        }
    }
}

#[test]
fn d1_sl_in_bar_opening_before_fill_counts_and_is_ambiguous() {
    for (open, ambiguous) in [(FILL_T - 1, true), (FILL_T, false), (FILL_T + 1, false)] {
        let mut f = base();
        f.bars_after_fill = vec![bar_at(open, FILL_T + H, 110_060, 109_700)];
        let o = both(&f);
        assert_eq!(
            o.exit.map(|x| x.reason),
            Some(ExitReason::Sl),
            "open fill{:+}",
            open - FILL_T
        );
        assert_eq!(o.ambiguous, ambiguous, "open fill{:+}", open - FILL_T);
    }
}

#[test]
fn d1_tp_in_bar_opening_before_fill_is_incomplete() {
    for (open, want) in [
        (FILL_T - 1, FillStatus::Incomplete),
        (FILL_T, FillStatus::FilledClosed),
        (FILL_T + 1, FillStatus::FilledClosed),
    ] {
        let mut f = base();
        f.signal.tp = Some(PriceInput::Points(110_500));
        f.bars_after_fill = vec![bar_at(open, FILL_T + H, 110_600, 109_900)];
        let o = both(&f);
        assert_eq!(o.status, want, "open fill{:+}", open - FILL_T);
        assert!(!o.ambiguous);
    }
}

#[test]
fn d2_tp_with_due_exit_event_in_same_bar_is_incomplete() {
    let close = FILL_T + H;
    for (exec, want) in [
        (close - 1, FillStatus::Incomplete),
        (close, FillStatus::Incomplete),
        (close + 1, FillStatus::FilledClosed),
    ] {
        let mut f = base();
        f.signal.tp = Some(PriceInput::Points(110_500));
        f.bars_after_fill = vec![bar_at(FILL_T + 1, close, 110_600, 109_900)];
        f.has_exit_events = true;
        f.exit_events = vec![ExitEvent {
            event_id: "XD2".into(),
            signal_id: f.signal.signal_id.clone(),
            seq: 1,
            t: exec - LAT,
        }];
        let o = both(&f);
        assert_eq!(o.status, want, "event exec close{:+}", exec - close);
        if want == FillStatus::FilledClosed {
            assert_eq!(o.exit.map(|x| x.reason), Some(ExitReason::Tp));
        }
    }
}

#[test]
fn d2_tp_with_due_timeout_in_same_bar_is_incomplete_and_sl_still_wins() {
    let close = FILL_T + H;
    for (timeout, want) in [
        (close - 1, FillStatus::Incomplete),
        (close, FillStatus::Incomplete),
        (close + 1, FillStatus::FilledClosed),
    ] {
        let mut f = base();
        f.signal.tp = Some(PriceInput::Points(110_500));
        f.signal.timeout = timeout;
        f.bars_after_fill = vec![bar_at(FILL_T + 1, close, 110_600, 109_900)];
        assert_eq!(both(&f).status, want, "timeout close{:+}", timeout - close);
    }
    // SL in the same bar keeps priority (K-58 butir 1).
    let mut f = base();
    f.signal.tp = Some(PriceInput::Points(110_500));
    f.signal.timeout = close;
    f.bars_after_fill = vec![bar_at(FILL_T + 1, close, 110_600, 109_700)];
    let o = both(&f);
    assert_eq!(o.exit.map(|x| x.reason), Some(ExitReason::Sl));
    assert!(o.ambiguous);
}

#[test]
fn d3_event_issued_before_fill_closes_the_position_on_first_quote_after_fill() {
    // Order rests, then fills at 5h; next quote at 6h.
    let fill_t = T0 + 5 * H;
    let next = T0 + 6 * H;
    for (exec, exit_t) in [(next - 1, Some(next)), (next, Some(next)), (next + 1, None)] {
        let mut f = resting_with_cross(Some(fill_t));
        f.quotes.push(q(next, 2, 110_000, 110_010));
        f.has_exit_events = true;
        f.exit_events = vec![ExitEvent {
            event_id: "XD3".into(),
            signal_id: f.signal.signal_id.clone(),
            seq: 1,
            t: fill_t - 200,
        }];
        // Event time fixed 200 ms before the fill; latency moves its execution time.
        f.params.latency_ms = exec - (fill_t - 200);
        let o = both(&f);
        assert_eq!(o.fill.map(|x| x.t), Some(fill_t));
        assert_eq!(o.exit.map(|x| x.t), exit_t, "exec next{:+}", exec - next);
        let want = if exit_t.is_some() {
            ExitEventResult::Executed
        } else {
            ExitEventResult::Pending
        };
        assert_eq!(o.exit_event_log[0].result, want);
    }
    // No position at all: not applicable.
    let mut f = resting_with_cross(None);
    f.has_exit_events = true;
    f.exit_events = vec![ExitEvent {
        event_id: "XD3".into(),
        signal_id: f.signal.signal_id.clone(),
        seq: 1,
        t: T0 + H,
    }];
    let o = both(&f);
    assert_eq!(
        o.exit_event_log[0].result,
        ExitEventResult::NotApplicableNoPosition
    );
}

fn swap_case(fill_t: i64, exit_t: i64) -> u32 {
    let (mut f, _) = load("E-16");
    f.quotes = vec![
        q(fill_t, 0, 110_030, 110_040),
        q(exit_t, 1, 110_100, 110_110),
    ];
    f.exit_events[0].t = exit_t - LAT;
    let o = both(&f);
    assert_eq!(o.exit.map(|x| x.t), Some(exit_t));
    o.money.expect("money").swap_detail.expect("swap").nights
}

#[test]
fn d4_rollover_counts_when_open_before_and_closed_at_or_after() {
    let mon = T0 + 21 * H; // Mon 21:00 rollover, multiplier 1
    let wed = T0 + 2 * DAY + 21 * H; // Wed 21:00 rollover, multiplier 3
    let exit = T0 + 3 * DAY + 10 * H;
    // Opening side: buka < r.
    assert_eq!(swap_case(mon - 1, exit), 5);
    assert_eq!(swap_case(mon, exit), 4);
    assert_eq!(swap_case(mon + 1, exit), 4);
    // Closing side: r <= tutup.
    let open = T0 + 10 * H + 600;
    assert_eq!(swap_case(open, wed - 1), 2);
    assert_eq!(swap_case(open, wed), 5);
    assert_eq!(swap_case(open, wed + 1), 5);
}

#[test]
fn d5_cancel_t_only_for_cancelled() {
    let start = T0 + H;
    for confirmed in [true, false] {
        let mut f = resting_with_cross(None);
        f.lockouts = vec![lockout(start, start + 60_000)];
        f.cancel_confirmed = confirmed;
        let o = both(&f);
        assert_eq!(o.cancel_t.is_some(), confirmed, "confirmed {confirmed}");
    }
}

#[test]
fn d5_stale_mark_is_last_price_before_the_last_closure() {
    let mut f = base();
    let c1 = T0 + 2 * H;
    let c2 = T0 + 6 * H;
    f.quotes.push(q(c1 - H, 3, 110_010, 110_020));
    f.quotes.push(q(c1 + 2 * H, 4, 110_015, 110_025));
    f.quotes.push(q(c2 - 1, 5, 110_005, 110_015));
    f.quotes.push(q(c2 + 2 * H, 6, 110_011, 110_021));
    f.non_tradable = vec![lockout(c1, c1 + H), lockout(c2, c2 + H)];
    let o = both(&f);
    assert_eq!(o.stale_mark, Some(110_005));
    // Filled exactly when a closure ends: never frozen, no stale mark.
    let mut g = base();
    g.non_tradable = vec![lockout(FILL_T - H, FILL_T)];
    g.quotes = vec![
        q(FILL_T, 0, 110_030, 110_040),
        q(FILL_T + H, 1, 110_031, 110_041),
    ];
    assert_eq!(both(&g).stale_mark, None);
}
