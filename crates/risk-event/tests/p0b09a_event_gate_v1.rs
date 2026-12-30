//! P0B-09 part A: Event Gate v1 at decision time (criteria 1–6 and `FR-EVENT-05`).
//! All bars are labelled synthetic; the economic calendar in criteria 2–3 is the real 2027 file.

use aiges_domain::{
    assess_economic_blackout, load_economic_calendar_from_str, load_economic_event_policy_from_str,
    Availability, EconomicBlackoutAssessment, EconomicBlackoutStatus, EconomicCalendarCoverage,
    EconomicCalendarVersion, EconomicEvent, EconomicEventCategory, EconomicEventImpact,
    EconomicEventStatus, EconomicEventTime, EventDecision, MarketClockAssessment,
};
use aiges_risk_event::{
    apply_event_gate_to_origin, evaluate_event_gate_v1, load_event_gate_v1_config_from_str,
    DailyBarInput, EventClass, EventGateOrigin, EventGateV1Assessment, EventGateV1Config,
    EventGateV1Error, EventGateV1Input, EventGateV1ReasonCode as Code, MarketConditionLabel,
    NOT_CONFIGURED,
};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;
use std::collections::BTreeSet;

const CONFIG_TOML: &str =
    include_str!("../../../config/event_gate.fx_crypto_exploratory_v0_1.toml");
const CALENDAR_2027: &str = include_str!("../../../config/economic_calendar.official_v0_1.toml");
const POLICY_V0_2: &str = include_str!("../../../config/economic_event_policy.v0_2.toml");
const FIXTURE_SHA: &str = "abababababababababababababababababababababababababababababababab";

fn t(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .unwrap()
        .with_timezone(&Utc)
}

fn d(raw: &str) -> NaiveDate {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").unwrap()
}

fn dec(raw: &str) -> Decimal {
    raw.parse().unwrap()
}

fn cfg() -> EventGateV1Config {
    load_event_gate_v1_config_from_str(CONFIG_TOML).unwrap()
}

fn market(av: Option<Availability>) -> MarketClockAssessment {
    MarketClockAssessment {
        availability: av,
        calendar_status: if av.is_some() {
            "available"
        } else {
            "deferred_no_provider"
        }
        .to_string(),
        calendar_id: av.map(|_| "venue_fixture".to_string()),
        calendar_version: av.map(|_| "v_fixture".to_string()),
        calendar_source: None,
        calendar_source_status: None,
        reason: Some("synthetic market clock fixture".to_string()),
    }
}

fn open() -> MarketClockAssessment {
    market(Some(Availability::Open))
}

fn eco(status: EconomicBlackoutStatus) -> EconomicBlackoutAssessment {
    let has_cal = status != EconomicBlackoutStatus::Unavailable;
    EconomicBlackoutAssessment {
        status,
        calendar_version: has_cal.then(|| "fixture_calendar".to_string()),
        calendar_recorded_at: has_cal.then(|| t("2026-12-30T00:00:00Z")),
        calendar_sha256: has_cal.then(|| FIXTURE_SHA.to_string()),
        causing_events: vec![],
        blackout_ends_at_utc: None,
        warning_events: vec![],
        coverage_gaps: vec![],
        reason: format!("synthetic economic fixture {status:?}"),
    }
}

/// Fixture calendar with one high USD CPI event inside the 2027-05-04 bar.
fn fixture_calendar() -> EconomicCalendarVersion {
    EconomicCalendarVersion {
        version: "fixture_calendar".to_string(),
        sha256: FIXTURE_SHA.to_string(),
        recorded_at: t("2026-12-30T00:00:00Z"),
        coverage: vec![EconomicCalendarCoverage {
            source: "fixture".to_string(),
            host: "bls.gov".to_string(),
            currency: "USD".to_string(),
            categories: vec![EconomicEventCategory::Cpi],
            covered_from: t("2027-01-01T00:00:00Z"),
            covered_to: t("2027-12-31T23:59:59Z"),
        }],
        uncovered: vec![],
        events: vec![EconomicEvent {
            id: "usd-cpi-2027-05-04".to_string(),
            title: "CPI (synthetic fixture)".to_string(),
            country: "US".to_string(),
            currency: "USD".to_string(),
            category: EconomicEventCategory::Cpi,
            impact: EconomicEventImpact::High,
            time: EconomicEventTime::At(t("2027-05-04T12:30:00Z")),
            status: EconomicEventStatus::Scheduled,
            source_url: "https://www.bls.gov/schedule/2027/05_sched.htm".to_string(),
            source_published_at: None,
            retrieved_at: t("2026-12-30T00:00:00Z"),
        }],
    }
}

fn bar(date: NaiveDate, low: &str, high: &str, close: &str) -> DailyBarInput {
    DailyBarInput {
        bar_date: date,
        high: dec(high),
        low: dec(low),
        close: dec(close),
        available_at: (date + Duration::days(1))
            .and_time(NaiveTime::MIN)
            .and_utc(),
    }
}

/// `n` flat bars ending on `last`: TR = 0.1 each, so ATR = 0.1 exactly. The last bar's high
/// is `last_high` (1.1 = normal; 1.3 = TR 0.3 = exactly 3 x ATR).
fn bars(n: usize, last: NaiveDate, last_high: &str) -> Vec<DailyBarInput> {
    (0..n)
        .map(|i| {
            let date = last - Duration::days((n - 1 - i) as i64);
            let high = if i == n - 1 { last_high } else { "1.1" };
            bar(date, "1.0", high, "1.05")
        })
        .collect()
}

const DECISION: &str = "2027-05-05T12:00:00Z";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shock {
    None,
    Unexplained,
    Explained,
    TooFewBars,
    Stale,
    InvalidPrice,
}

fn shock_bars(s: Shock) -> Vec<DailyBarInput> {
    let last = d("2027-05-04");
    match s {
        Shock::None => bars(30, last, "1.1"),
        Shock::Unexplained => {
            // Shock in the 2027-05-03 bar, where the fixture calendar has no event.
            let mut b = bars(29, d("2027-05-03"), "1.3");
            b.iter_mut()
                .for_each(|x| x.available_at = x.available_at.max(t("2027-05-04T00:00:00Z")));
            b
        }
        Shock::Explained => bars(30, last, "1.3"),
        Shock::TooFewBars => bars(21, last, "1.1"),
        Shock::Stale => bars(30, d("2027-05-01"), "1.1"),
        Shock::InvalidPrice => {
            let mut b = bars(30, last, "1.1");
            b[10].high = dec("0.9");
            b
        }
    }
}

fn run(
    mc: &MarketClockAssessment,
    e: &EconomicBlackoutAssessment,
    cal: Option<&EconomicCalendarVersion>,
    b: &[DailyBarInput],
    at: &str,
    base: &str,
    quote: &str,
) -> EventGateV1Assessment {
    let config = cfg();
    evaluate_event_gate_v1(&EventGateV1Input {
        decision_time: t(at),
        instrument: &format!("{base}{quote}"),
        base_currency: base,
        quote_currency: quote,
        market_clock: mc,
        economic: e,
        economic_calendar: cal,
        daily_bars: b,
        config: &config,
    })
    .unwrap()
}

const ECO_STATUSES: [EconomicBlackoutStatus; 6] = [
    EconomicBlackoutStatus::Clear,
    EconomicBlackoutStatus::Warning,
    EconomicBlackoutStatus::Lockout,
    EconomicBlackoutStatus::Unavailable,
    EconomicBlackoutStatus::Expired,
    EconomicBlackoutStatus::NotCovered,
];

/// Independent oracle: the lead's table, row by row.
fn oracle(
    mc: Option<Availability>,
    e: EconomicBlackoutStatus,
    s: Shock,
) -> (EventDecision, bool, BTreeSet<Code>) {
    use EventDecision::*;
    let mut rows: Vec<(Code, EventDecision, bool)> = vec![];
    match mc {
        Some(Availability::Open) => {}
        Some(_) => rows.push((Code::MarketNotOpen, Lockout, false)),
        None => rows.push((Code::VenueCalendarMissing, Warning, false)),
    }
    match e {
        EconomicBlackoutStatus::Clear => {}
        EconomicBlackoutStatus::Lockout => rows.push((Code::EconomicLockout, Lockout, false)),
        EconomicBlackoutStatus::Warning => rows.push((Code::EconomicWarning, Warning, true)),
        EconomicBlackoutStatus::Unavailable => {
            rows.push((Code::EconomicCalendarUnavailable, Warning, false))
        }
        EconomicBlackoutStatus::Expired => {
            rows.push((Code::EconomicCalendarExpired, Warning, false))
        }
        EconomicBlackoutStatus::NotCovered => {
            rows.push((Code::EconomicCalendarNotCovered, Warning, false))
        }
    }
    // Without the calendar version (Unavailable) no event can explain the shock.
    let explained_possible = e != EconomicBlackoutStatus::Unavailable;
    match s {
        Shock::None => {}
        Shock::Unexplained => rows.push((Code::PriceShockUnexplained, Lockout, false)),
        Shock::Explained if explained_possible => {
            rows.push((Code::PriceShockExplainedByScheduledEvent, Warning, true))
        }
        Shock::Explained => rows.push((Code::PriceShockUnexplained, Lockout, false)),
        Shock::TooFewBars | Shock::Stale | Shock::InvalidPrice => {
            rows.push((Code::ShockCheckUnavailable, Warning, false))
        }
    }
    let decision = rows.iter().map(|r| r.1).max().unwrap_or(Clear);
    let bot = rows.iter().all(|r| r.2);
    (decision, bot, rows.iter().map(|r| r.0).collect())
}

const SHOCKS: [Shock; 6] = [
    Shock::None,
    Shock::Unexplained,
    Shock::Explained,
    Shock::TooFewBars,
    Shock::Stale,
    Shock::InvalidPrice,
];
const MARKETS: [Option<Availability>; 5] = [
    Some(Availability::Open),
    Some(Availability::Closed),
    Some(Availability::Holiday),
    Some(Availability::Maintenance),
    None,
];

/// Kriteria 1: every table row, and every combination (5 x 6 x 6 = 180), equals the strictest.
#[test]
fn k1_every_row_and_every_combination_yields_the_strictest_decision() {
    let cal = fixture_calendar();
    let mut seen_codes = BTreeSet::new();
    let mut count = 0;
    for mc in MARKETS {
        for e in ECO_STATUSES {
            for s in SHOCKS {
                let ea = eco(e);
                let cal_ref = ea.calendar_sha256.as_ref().map(|_| &cal);
                let a = run(
                    &market(mc),
                    &ea,
                    cal_ref,
                    &shock_bars(s),
                    DECISION,
                    "EUR",
                    "USD",
                );
                let (want, bot, codes) = oracle(mc, e, s);
                let got: BTreeSet<Code> = a.reasons.iter().map(|r| r.code).collect();
                assert_eq!(a.decision, want, "{mc:?} {e:?} {s:?}: {:?}", a.reasons);
                assert_eq!(a.bot_entry_allowed, bot, "{mc:?} {e:?} {s:?}");
                assert_eq!(got, codes, "{mc:?} {e:?} {s:?}: all reasons recorded");
                assert_eq!(
                    a.decision,
                    a.reasons
                        .iter()
                        .map(|r| r.decision)
                        .max()
                        .unwrap_or(EventDecision::Clear)
                );
                seen_codes.extend(got);
                count += 1;
            }
        }
    }
    assert_eq!(count, 180);
    // Every row of the table occurred at least once.
    assert_eq!(seen_codes.len(), 10, "{seen_codes:?}");
    // The "otherwise" row.
    let a = run(
        &open(),
        &eco(EconomicBlackoutStatus::Clear),
        Some(&cal),
        &shock_bars(Shock::None),
        DECISION,
        "EUR",
        "USD",
    );
    assert_eq!(
        (a.decision, a.bot_entry_allowed),
        (EventDecision::Clear, true)
    );
    assert!(a.reasons.is_empty());
}

/// Kriteria 2a: TR exactly 3 x ATR locks; one tick (0.00001) below does not.
#[test]
fn k2_shock_boundary_exactly_three_atr_locks_one_tick_below_does_not() {
    let last = d("2027-05-03");
    let e = eco(EconomicBlackoutStatus::Clear);
    let cal = fixture_calendar();
    let at = "2027-05-04T12:00:00Z";
    let exact = run(
        &open(),
        &e,
        Some(&cal),
        &bars(30, last, "1.3"),
        at,
        "EUR",
        "USD",
    );
    assert_eq!(exact.shock.previous_atr, Some(dec("0.1")));
    assert_eq!(exact.shock.last_true_range, Some(dec("0.3")));
    assert!(exact.shock.shock);
    assert_eq!(
        exact.decision,
        EventDecision::Lockout,
        "{:?}",
        exact.reasons
    );
    let below = run(
        &open(),
        &e,
        Some(&cal),
        &bars(30, last, "1.29999"),
        at,
        "EUR",
        "USD",
    );
    assert!(!below.shock.shock);
    assert_eq!(
        (below.decision, below.bot_entry_allowed),
        (EventDecision::Clear, true)
    );
    assert_eq!(
        below.dimensions.market_condition,
        Some(MarketConditionLabel::Normal)
    );
    assert_eq!(
        exact.dimensions.market_condition,
        Some(MarketConditionLabel::Shock)
    );
    assert_eq!(exact.dimensions.tr_atr_ratio, Some(dec("3")));
}

struct Real {
    cal: EconomicCalendarVersion,
    policy: aiges_domain::EconomicEventPolicy,
}

fn real() -> Real {
    Real {
        cal: load_economic_calendar_from_str(CALENDAR_2027).unwrap(),
        policy: load_economic_event_policy_from_str(POLICY_V0_2).unwrap(),
    }
}

fn run_real(
    r: &Real,
    at: &str,
    base: &str,
    quote: &str,
    b: &[DailyBarInput],
) -> EventGateV1Assessment {
    let e = assess_economic_blackout(std::slice::from_ref(&r.cal), &r.policy, base, quote, t(at));
    let cal = e.calendar_sha256.as_ref().map(|_| &r.cal);
    run(&open(), &e, cal, b, at, base, quote)
}

/// Kriteria 2b: the 30-minute blackout is inclusive; one second outside is not (real 2027 Fed).
#[test]
fn k2_blackout_thirty_minutes_inclusive_one_second_outside_clear() {
    let r = real();
    let b = bars(30, d("2027-03-16"), "1.1");
    for at in [
        "2027-03-17T17:30:00Z",
        "2027-03-17T18:00:00Z",
        "2027-03-17T18:30:00Z",
    ] {
        let a = run_real(&r, at, "EUR", "USD", &b);
        assert_eq!(a.decision, EventDecision::Lockout, "{at}: {:?}", a.reasons);
        assert!(!a.bot_entry_allowed);
    }
    for at in ["2027-03-17T17:29:59Z", "2027-03-17T18:30:01Z"] {
        let a = run_real(&r, at, "EUR", "USD", &b);
        assert_eq!(
            (a.decision, a.bot_entry_allowed),
            (EventDecision::Clear, true),
            "{at}: {:?}",
            a.reasons
        );
    }
}

/// Kriteria 3: real 2027 calendar, Fed 17 Mar 2027.
#[test]
fn k3_real_calendar_fed_locks_eurusd_btcusd_not_eurgbp_and_nzdusd_bot_held() {
    let r = real();
    let b = bars(30, d("2027-03-16"), "1.1");
    let at = "2027-03-17T18:00:00Z";
    for (base, quote) in [("EUR", "USD"), ("BTC", "USD")] {
        let a = run_real(&r, at, base, quote, &b);
        assert_eq!(
            a.decision,
            EventDecision::Lockout,
            "{base}{quote}: {:?}",
            a.reasons
        );
        assert!(!a.bot_entry_allowed);
        assert_eq!(a.dimensions.event_classes, vec![EventClass::Systemic]);
        assert_eq!(
            a.economic_calendar_sha256.as_deref(),
            Some(r.cal.sha256.as_str())
        );
    }
    let a = run_real(&r, at, "EUR", "GBP", &b);
    assert_eq!(
        (a.decision, a.bot_entry_allowed),
        (EventDecision::Clear, true),
        "{:?}",
        a.reasons
    );
    let a = run_real(&r, at, "NZD", "USD", &b);
    assert!(!a.bot_entry_allowed, "{:?}", a.reasons);
    assert_ne!(a.decision, EventDecision::Clear);
    assert!(a
        .reasons
        .iter()
        .any(|x| x.code == Code::EconomicCalendarNotCovered));
    // A quiet NZD day is still held for the bot.
    let a = run_real(
        &r,
        "2027-05-05T12:00:00Z",
        "NZD",
        "USD",
        &bars(30, d("2027-05-04"), "1.1"),
    );
    assert_eq!(a.decision, EventDecision::Warning);
    assert!(!a.bot_entry_allowed);
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Kriteria 4: 1,000 random cases; appending bars available after the decision never changes
/// the result.
#[test]
fn k4_random_future_bars_never_change_the_result() {
    let cal = fixture_calendar();
    let mut rng = Lcg(20270101);
    let mut shocks = 0;
    for case in 0..1000 {
        let n = rng.below(40) as usize;
        let last = d("2027-04-20") + Duration::days(rng.below(15) as i64);
        let mut b: Vec<DailyBarInput> = (0..n)
            .map(|i| {
                let date = last - Duration::days((n - 1 - i.min(n - 1)) as i64);
                let base = 100_000 + rng.below(2_000) as i64;
                let low = Decimal::new(base, 5);
                let wild = if i + 1 == n { 3 } else { 10 };
                let span = if rng.below(wild) == 0 { 6_000 } else { 400 };
                let high = Decimal::new(base + 1 + rng.below(span) as i64, 5);
                let close = Decimal::new(
                    base + rng.below((high - low).mantissa() as u64 + 1) as i64,
                    5,
                );
                let mut x = DailyBarInput {
                    bar_date: date,
                    high,
                    low,
                    close,
                    available_at: (date + Duration::days(1))
                        .and_time(NaiveTime::MIN)
                        .and_utc(),
                };
                if rng.below(50) == 0 {
                    x.low = Decimal::ZERO; // occasionally invalid
                }
                x
            })
            .collect();
        let decision = if n > 0 {
            b[n - 1].available_at + Duration::seconds(rng.below(3 * 86_400) as i64)
        } else {
            t("2027-05-01T00:00:00Z")
        };
        let mc = market(MARKETS[rng.below(5) as usize]);
        let e = eco(ECO_STATUSES[rng.below(6) as usize]);
        let calr = e.calendar_sha256.as_ref().map(|_| &cal);
        let config = cfg();
        let at = decision.to_rfc3339();
        let eval = |bars: &[DailyBarInput]| {
            evaluate_event_gate_v1(&EventGateV1Input {
                decision_time: decision,
                instrument: "EURUSD",
                base_currency: "EUR",
                quote_currency: "USD",
                market_clock: &mc,
                economic: &e,
                economic_calendar: calr,
                daily_bars: bars,
                config: &config,
            })
            .unwrap()
        };
        let before = eval(&b);
        if before.shock.shock {
            shocks += 1;
        }
        // Future bars: later dates, available only after the decision, wild prices.
        let start = b.last().map(|x| x.bar_date).unwrap_or(d("2027-04-01"));
        for k in 1..=(1 + rng.below(5)) {
            let date = start + Duration::days(k as i64);
            let mut x = bar(date, "0.5", "9.9", "5.0");
            x.available_at = x
                .available_at
                .max(decision + Duration::seconds(1 + rng.below(86_400) as i64));
            b.push(x);
        }
        let after = eval(&b);
        assert_eq!(
            serde_json::to_string(&before).unwrap(),
            serde_json::to_string(&after).unwrap(),
            "case {case} at {at}"
        );
    }
    assert!(
        shocks > 20,
        "random cases must include shocks, got {shocks}"
    );
}

/// Kriteria 5: manual only gets a warning; every other origin keeps LOCKOUT.
#[test]
fn k5_manual_lockout_becomes_warning_other_origins_stay_lockout() {
    let cal = fixture_calendar();
    let lock = run(
        &market(Some(Availability::Closed)),
        &eco(EconomicBlackoutStatus::Lockout),
        Some(&cal),
        &shock_bars(Shock::Unexplained),
        DECISION,
        "EUR",
        "USD",
    );
    assert_eq!(lock.decision, EventDecision::Lockout);
    let m = apply_event_gate_to_origin(&lock, EventGateOrigin::Manual);
    assert_eq!(
        (m.decision, m.entry_allowed, m.lockout_downgraded_to_warning),
        (EventDecision::Warning, true, true)
    );
    assert_eq!(m.gate_decision, EventDecision::Lockout);
    assert_eq!(m.reasons, lock.reasons, "original reasons carried");
    for o in [
        EventGateOrigin::Bot,
        EventGateOrigin::Strategy,
        EventGateOrigin::Worker,
        EventGateOrigin::Ai,
        EventGateOrigin::Mcp,
        EventGateOrigin::L2Approval,
    ] {
        let x = apply_event_gate_to_origin(&lock, o);
        assert_eq!(
            (x.decision, x.entry_allowed, x.lockout_downgraded_to_warning),
            (EventDecision::Lockout, false, false),
            "{o:?}"
        );
    }
    for o in [
        aiges_domain::AuthorizationOrigin::Bot,
        aiges_domain::AuthorizationOrigin::Worker,
        aiges_domain::AuthorizationOrigin::Ai,
        aiges_domain::AuthorizationOrigin::Mcp,
        aiges_domain::AuthorizationOrigin::L2Approval,
    ] {
        assert!(
            !apply_event_gate_to_origin(&lock, o.into()).entry_allowed,
            "{o:?}"
        );
    }
    // WARNING that holds the bot: still held for the bot, manual warned and allowed.
    let held = run(
        &open(),
        &eco(EconomicBlackoutStatus::NotCovered),
        Some(&cal),
        &shock_bars(Shock::None),
        DECISION,
        "EUR",
        "USD",
    );
    assert_eq!(
        (held.decision, held.bot_entry_allowed),
        (EventDecision::Warning, false)
    );
    assert!(!apply_event_gate_to_origin(&held, EventGateOrigin::Bot).entry_allowed);
    let m = apply_event_gate_to_origin(&held, EventGateOrigin::Manual);
    assert_eq!(
        (m.decision, m.entry_allowed, m.lockout_downgraded_to_warning),
        (EventDecision::Warning, true, false)
    );
}

/// Kriteria 6: no combination of missing inputs gives CLEAR or lets the bot enter.
#[test]
fn k6_no_combination_of_missing_inputs_is_clear_or_bot_allowed() {
    let cal = fixture_calendar();
    // bit 0 market calendar missing; bits 1-2 economic Unavailable/Expired/NotCovered;
    // bits 3-5 bars: empty / too few / stale / invalid price; bit 6 calendar version absent.
    let eco_missing = [
        None,
        Some(EconomicBlackoutStatus::Unavailable),
        Some(EconomicBlackoutStatus::Expired),
        Some(EconomicBlackoutStatus::NotCovered),
    ];
    let bar_missing: [Option<Vec<DailyBarInput>>; 5] = [
        None,
        Some(vec![]),
        Some(shock_bars(Shock::TooFewBars)),
        Some(shock_bars(Shock::Stale)),
        Some(shock_bars(Shock::InvalidPrice)),
    ];
    let mut checked = 0;
    for mc_missing in [false, true] {
        for em in eco_missing {
            for bm in &bar_missing {
                for cal_missing in [false, true] {
                    if !mc_missing && em.is_none() && bm.is_none() && !cal_missing {
                        continue; // nothing missing
                    }
                    let mc = if mc_missing { market(None) } else { open() };
                    let mut e = eco(em.unwrap_or(EconomicBlackoutStatus::Clear));
                    if cal_missing {
                        e.calendar_sha256 = None;
                        e.calendar_version = None;
                    }
                    let calr = e.calendar_sha256.as_ref().map(|_| &cal);
                    let b = bm.clone().unwrap_or_else(|| shock_bars(Shock::None));
                    let a = run(&mc, &e, calr, &b, DECISION, "EUR", "USD");
                    // A missing calendar version alone (with an otherwise Clear economic
                    // answer) only empties the distances; it is reported, never Clear+unknown.
                    if !mc_missing && em.is_none() && bm.is_none() && cal_missing {
                        assert!(a.dimensions.event_distance_note.is_some());
                        continue;
                    }
                    assert_ne!(
                        a.decision,
                        EventDecision::Clear,
                        "{mc_missing} {em:?} {} {cal_missing}",
                        bm.is_some()
                    );
                    assert!(
                        !a.bot_entry_allowed,
                        "{mc_missing} {em:?} {} {cal_missing}",
                        bm.is_some()
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked >= 70, "{checked}");
}

#[test]
fn bars_duplicate_unordered_or_early_are_rejected_with_error() {
    let cal = fixture_calendar();
    let e = eco(EconomicBlackoutStatus::Clear);
    let config = cfg();
    let mc = open();
    let eval = |b: &[DailyBarInput]| {
        evaluate_event_gate_v1(&EventGateV1Input {
            decision_time: t(DECISION),
            instrument: "EURUSD",
            base_currency: "EUR",
            quote_currency: "USD",
            market_clock: &mc,
            economic: &e,
            economic_calendar: Some(&cal),
            daily_bars: b,
            config: &config,
        })
    };
    let mut dup = shock_bars(Shock::None);
    dup.insert(5, dup[5].clone());
    assert!(matches!(eval(&dup), Err(EventGateV1Error::DuplicateBar(_))));
    let mut unordered = shock_bars(Shock::None);
    unordered.swap(3, 4);
    assert!(matches!(
        eval(&unordered),
        Err(EventGateV1Error::UnorderedBars { .. })
    ));
    let mut early = shock_bars(Shock::None);
    early[29].available_at = t("2027-05-04T23:00:00Z");
    assert!(matches!(
        eval(&early),
        Err(EventGateV1Error::BarAvailableBeforeEnd(_))
    ));
    // A duplicate among future bars is still rejected (input is validated whole).
    let mut fut = shock_bars(Shock::None);
    let mut x = fut[29].clone();
    x.available_at = t("2027-05-06T00:00:00Z");
    fut.push(x);
    assert!(eval(&fut).is_err());
    // The calendar must be the one the economic assessment used.
    let mut other = fixture_calendar();
    other.sha256 = "cd".repeat(32);
    let r = evaluate_event_gate_v1(&EventGateV1Input {
        decision_time: t(DECISION),
        instrument: "EURUSD",
        base_currency: "EUR",
        quote_currency: "USD",
        market_clock: &mc,
        economic: &e,
        economic_calendar: Some(&other),
        daily_bars: &shock_bars(Shock::None),
        config: &config,
    });
    assert!(matches!(r, Err(EventGateV1Error::CalendarMismatch(_))));
}

/// `FR-EVENT-05` dimensions, `not_configured`, serialization, versions and hashes.
#[test]
fn fr_event_05_dimensions_and_result_provenance() {
    let r = real();
    let at = "2027-03-17T13:00:00Z";
    let a = run_real(&r, at, "EUR", "USD", &bars(30, d("2027-03-16"), "1.1"));
    assert_eq!(
        a.dimensions.sessions,
        vec![
            "london_utc_fixed".to_string(),
            "new_york_utc_fixed".to_string()
        ]
    );
    let next = a.dimensions.next_event.clone().unwrap();
    assert_eq!(
        (next.event_id.as_str(), next.minutes, next.class),
        ("fed-fomc-2027-03-17", 300, EventClass::Systemic)
    );
    let last = a.dimensions.last_event.clone().unwrap();
    assert_eq!(
        (last.event_id.as_str(), last.class),
        ("bls-cpi-2027-03-10", EventClass::ScheduledMeasurable)
    );
    assert_eq!(last.minutes, 7 * 24 * 60 - 30);
    assert_eq!(a.shock.volume_shock, NOT_CONFIGURED);
    assert_eq!(a.shock.spread_shock, NOT_CONFIGURED);
    assert_eq!(
        a.dimensions.market_condition,
        Some(MarketConditionLabel::Normal)
    );
    assert_eq!(a.dimensions.tr_atr_ratio, Some(dec("1")));
    let c = cfg();
    assert_eq!(
        (a.config_version.as_str(), a.config_sha256.as_str()),
        (c.version.as_str(), c.sha256.as_str())
    );
    assert_eq!(a.decision_time, t(at));
    assert_eq!(
        a.economic_calendar_version.as_deref(),
        Some(r.cal.version.as_str())
    );
    // Deterministic and serialisable.
    let again = run_real(&r, at, "EUR", "USD", &bars(30, d("2027-03-16"), "1.1"));
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(json, serde_json::to_string(&again).unwrap());
    let back: EventGateV1Assessment = serde_json::from_str(&json).unwrap();
    assert_eq!(back, a);
    // Not covered: distances empty with a reason.
    let nz = run_real(&r, at, "NZD", "USD", &bars(30, d("2027-03-16"), "1.1"));
    assert!(nz.dimensions.next_event.is_none() && nz.dimensions.last_event.is_none());
    assert!(nz
        .dimensions
        .event_distance_note
        .as_deref()
        .unwrap()
        .contains("NOT_COVERED"));
    // Unexplained shock is classified as unscheduled_shock; unavailable shock has no label.
    let cal = fixture_calendar();
    let s = run(
        &open(),
        &eco(EconomicBlackoutStatus::Clear),
        Some(&cal),
        &shock_bars(Shock::Unexplained),
        DECISION,
        "EUR",
        "USD",
    );
    assert_eq!(
        s.dimensions.event_classes,
        vec![EventClass::UnscheduledShock]
    );
    let u = run(
        &open(),
        &eco(EconomicBlackoutStatus::Clear),
        Some(&cal),
        &shock_bars(Shock::TooFewBars),
        DECISION,
        "EUR",
        "USD",
    );
    assert!(
        u.dimensions.market_condition.is_none() && u.dimensions.market_condition_note.is_some()
    );
}

#[test]
fn config_loads_with_hash_and_rejects_unknown_fields() {
    let c = cfg();
    assert_eq!(
        c.version,
        aiges_risk_event::EVENT_GATE_FX_CRYPTO_V0_1_VERSION
    );
    assert_eq!((c.atr_period, c.shock_atr_multiple), (20, dec("3")));
    assert_eq!(c.sha256, aiges_domain::config_sha256(CONFIG_TOML));
    assert!(load_event_gate_v1_config_from_str(&format!("{CONFIG_TOML}\nextra = 1\n")).is_err());
    assert!(load_event_gate_v1_config_from_str(
        &CONFIG_TOML.replace("shock_atr_multiple = \"3\"", "shock_atr_multiple = \"0\"")
    )
    .is_err());
}
