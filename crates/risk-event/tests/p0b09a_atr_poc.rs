//! P0B-09 part A PoC: the gate's ATR equals EWMAC `atr20` on every bar (K-58 butir 5).

use aiges_research::{compute_ewmac_indicators, EligibleMidDailyBar};
use aiges_risk_event::{daily_atr_series, DailyBarInput};
use chrono::{Duration, NaiveDate, NaiveTime};
use rust_decimal::Decimal;

/// Deterministic synthetic mid bars (labelled synthetic, not market data).
fn synthetic(n: usize, seed: u64) -> Vec<(NaiveDate, Decimal, Decimal, Decimal, Decimal)> {
    let mut state = seed;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as i64
    };
    let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
    let mut close = Decimal::new(110_000, 5); // 1.10000
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let open = close;
        let drift = Decimal::new(next() % 401 - 200, 5);
        let close_i = (open + drift).max(Decimal::new(50_000, 5));
        let up = Decimal::new(next() % 300, 5);
        let down = Decimal::new(next() % 300, 5);
        let high = open.max(close_i) + up;
        let low = open.min(close_i) - down;
        out.push((start + Duration::days(i as i64), open, high, low, close_i));
        close = close_i;
    }
    out
}

#[test]
fn poc_atr_matches_ewmac_atr20_on_every_bar() {
    for (seed, n) in [(7_u64, 320_usize), (11, 400), (2027, 300)] {
        let raw = synthetic(n, seed);
        let ewmac_bars: Vec<EligibleMidDailyBar> = raw
            .iter()
            .map(|(d, o, h, l, c)| EligibleMidDailyBar {
                trade_date: *d,
                open: *o,
                high: *h,
                low: *l,
                close: *c,
                hour_count: 24,
            })
            .collect();
        let gate_bars: Vec<DailyBarInput> = raw
            .iter()
            .map(|(d, _, h, l, c)| DailyBarInput {
                bar_date: *d,
                high: *h,
                low: *l,
                close: *c,
                available_at: (*d + Duration::days(1)).and_time(NaiveTime::MIN).and_utc(),
            })
            .collect();
        let ours = daily_atr_series(&gate_bars, 20);
        assert_eq!(ours.len(), n);
        let mut defined = 0;
        for i in 0..n {
            let theirs = compute_ewmac_indicators(&ewmac_bars[..=i]).atr20;
            assert_eq!(ours[i], theirs, "seed {seed} bar {i}");
            if theirs.is_some() {
                defined += 1;
            }
        }
        // ATR is first defined after 20 true ranges, i.e. at bar index 20.
        assert!(ours[19].is_none() && ours[20].is_some(), "seed {seed}");
        assert_eq!(defined, n - 20, "seed {seed}");
    }
}
