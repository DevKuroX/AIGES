//! Pure helpers for the read-only CFD stock validation (P0A-04, A-03).

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};

use crate::analysis::ParsedCandle;

/// Provider category filter for CFD stocks. Matches only explicit stock/share/equity
/// categories; forex, crypto, indices, metals, and energies must never pass.
pub fn is_stock_category(category: &str) -> bool {
    let c = category.trim().to_ascii_lowercase();
    c.contains("stock") || c.contains("share") || c == "equity" || c == "equities"
}

/// Extracts symbol names from `getAvailableInstrumentList` (`["EURUSD", ...]` or
/// `[{"instrument": "EURUSD", ...}]`).
pub fn parse_available_instruments(resp: &serde_json::Value) -> Vec<String> {
    resp.get("instruments")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.as_str().map(str::to_string).or_else(|| {
                        x.get("instrument")
                            .and_then(|n| n.as_str())
                            .map(str::to_string)
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWindow {
    /// Monday = 0 .. Sunday = 6 (UTC).
    pub weekday: u32,
    pub start_sec: u32,
    pub end_sec: u32,
}

fn parse_day(s: &str) -> Option<u32> {
    match s.trim().to_ascii_lowercase().as_str() {
        "mon" | "monday" => Some(0),
        "tue" | "tuesday" => Some(1),
        "wed" | "wednesday" => Some(2),
        "thu" | "thursday" => Some(3),
        "fri" | "friday" => Some(4),
        "sat" | "saturday" => Some(5),
        "sun" | "sunday" => Some(6),
        _ => None,
    }
}

fn parse_hms(s: &str) -> Option<u32> {
    let mut it = s.trim().split(':');
    let h: u32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let sec: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    if h > 23 || m > 59 || sec > 59 {
        return None;
    }
    Some(h * 3600 + m * 60 + sec)
}

/// Parses Exness `trade_sessions` (UTC weekly schedule) into enabled windows.
pub fn parse_trade_sessions(trade_sessions: &serde_json::Value) -> Vec<SessionWindow> {
    let mut out = Vec::new();
    let Some(arr) = trade_sessions.as_array() else {
        return out;
    };
    for item in arr {
        let enabled = item
            .get("trade_mode")
            .and_then(|v| v.as_str())
            .map(|s| s.eq_ignore_ascii_case("enabled"))
            .unwrap_or(false);
        if !enabled {
            continue;
        }
        let Some(start_raw) = item.get("week_start_time").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(end_raw) = item.get("week_end_time").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some((sd, st)) = start_raw.split_once(',') else {
            continue;
        };
        let Some((ed, et)) = end_raw.split_once(',') else {
            continue;
        };
        let (Some(sw), Some(ew), Some(ss), Some(es)) =
            (parse_day(sd), parse_day(ed), parse_hms(st), parse_hms(et))
        else {
            continue;
        };
        // Normalize an end time of 23:59:59 to the full day; inclusive endpoints.
        let end_sec = (es + 1).min(86_400);
        if sw == ew {
            out.push(SessionWindow {
                weekday: sw,
                start_sec: ss,
                end_sec,
            });
        } else {
            // Multi-day window: split at midnight.
            out.push(SessionWindow {
                weekday: sw,
                start_sec: ss,
                end_sec: 86_400,
            });
            let mut d = (sw + 1) % 7;
            while d != ew {
                out.push(SessionWindow {
                    weekday: d,
                    start_sec: 0,
                    end_sec: 86_400,
                });
                d = (d + 1) % 7;
            }
            out.push(SessionWindow {
                weekday: ew,
                start_sec: 0,
                end_sec,
            });
        }
    }
    out
}

fn weekday_mon0(dt: DateTime<Utc>) -> u32 {
    dt.weekday().num_days_from_monday()
}

/// True when `dt` falls inside any enabled provider session window (UTC).
pub fn is_in_session(dt: DateTime<Utc>, sessions: &[SessionWindow]) -> bool {
    let sec = dt.num_seconds_from_midnight();
    let wd = weekday_mon0(dt);
    sessions
        .iter()
        .any(|s| s.weekday == wd && sec >= s.start_sec && sec < s.end_sec)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapKind {
    OutsideSession,
    InsideSession,
}

/// Classifies a gap between two consecutive H1 bars. Any expected session bar start
/// strictly after `prev` and before `curr` makes it `InsideSession`.
pub fn classify_gap(
    prev: DateTime<Utc>,
    curr: DateTime<Utc>,
    sessions: &[SessionWindow],
    step_sec: i64,
) -> GapKind {
    if sessions.is_empty() {
        return GapKind::OutsideSession;
    }
    let step = Duration::seconds(step_sec.max(1));
    let mut probe = prev + step;
    while probe < curr {
        if is_in_session(probe, sessions) {
            return GapKind::InsideSession;
        }
        probe += step;
    }
    GapKind::OutsideSession
}

/// Classifies a D1 gap: if any weekday strictly between the two dates has an enabled
/// session, the gap is inside the provider session schedule.
pub fn classify_d1_gap(
    prev: DateTime<Utc>,
    curr: DateTime<Utc>,
    sessions: &[SessionWindow],
) -> GapKind {
    if sessions.is_empty() {
        return GapKind::OutsideSession;
    }
    let mut d = prev.date_naive() + Duration::days(1);
    let end = curr.date_naive();
    while d < end {
        let wd = d.weekday().num_days_from_monday();
        if sessions.iter().any(|s| s.weekday == wd) {
            return GapKind::InsideSession;
        }
        d += Duration::days(1);
    }
    GapKind::OutsideSession
}

/// US equity regular session (09:30-16:00 America/New_York) in UTC for `date`,
/// applying US DST rules (second Sunday March 02:00 local, first Sunday November 02:00 local).
pub fn us_equity_regular_session_utc(date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    fn nth_sunday(year: i32, month: u32, n: u32) -> NaiveDate {
        let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid month");
        let offset = 6 - first.weekday().num_days_from_monday(); // Mon=0 -> +6, Sat=5 -> +1, Sun=6 -> +0
        let first_sunday = first + Duration::days(i64::from(offset));
        first_sunday + Duration::days(i64::from((n - 1) * 7))
    }
    let year = date.year();
    let dst_start = nth_sunday(year, 3, 2);
    let dst_end = nth_sunday(year, 11, 1);
    let is_dst = date >= dst_start && date < dst_end;
    let offset_hours = if is_dst { -4 } else { -5 };
    let open_local = date.and_hms_opt(9, 30, 0).expect("valid time");
    let close_local = date.and_hms_opt(16, 0, 0).expect("valid time");
    let open_utc = Utc.from_utc_datetime(&open_local) + Duration::hours(-offset_hours);
    let close_utc = Utc.from_utc_datetime(&close_local) + Duration::hours(-offset_hours);
    (open_utc, close_utc)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockSpreadStats {
    pub sample_count: usize,
    pub median_abs: f64,
    pub median_bps: f64,
    pub p99_bps: f64,
    pub max_bps: f64,
}

fn percentile(sorted: &[f64], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((pct / 100.0) * ((sorted.len() - 1) as f64)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// Close spread (ask_close - bid_close) in absolute price units and bps of mid.
pub fn compute_stock_spread_stats(candles: &[ParsedCandle]) -> StockSpreadStats {
    let mut abs = Vec::with_capacity(candles.len());
    let mut bps = Vec::with_capacity(candles.len());
    for c in candles {
        let diff = c.ask_close - c.bid_close;
        let mid = (c.ask_close + c.bid_close) / rust_decimal::Decimal::from(2);
        if let (Some(d), Some(m)) = (diff.to_f64(), mid.to_f64()) {
            if m > 0.0 {
                abs.push(d);
                bps.push(d / m * 10_000.0);
            }
        }
    }
    let mut abs_sorted = abs.clone();
    abs_sorted.sort_by(|a, b| a.total_cmp(b));
    bps.sort_by(|a, b| a.total_cmp(b));
    StockSpreadStats {
        sample_count: bps.len(),
        median_abs: percentile(&abs_sorted, 50.0),
        median_bps: percentile(&bps, 50.0),
        p99_bps: percentile(&bps, 99.0),
        max_bps: bps.last().copied().unwrap_or(0.0),
    }
}

/// Picks up to `n` preferred liquid symbols present in the stock set; fills remaining
/// slots from the sorted stock list.
pub fn select_liquid_stocks(stock_symbols: &[String], preferred: &[&str], n: usize) -> Vec<String> {
    let mut out = Vec::new();
    for p in preferred {
        if out.len() >= n {
            break;
        }
        if let Some(s) = stock_symbols.iter().find(|s| s.eq_ignore_ascii_case(p)) {
            if !out.contains(s) {
                out.push(s.clone());
            }
        }
    }
    let mut sorted = stock_symbols.to_vec();
    sorted.sort();
    for s in sorted {
        if out.len() >= n {
            break;
        }
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::parse_exness_candles;
    use serde_json::json;

    fn sample_sessions() -> serde_json::Value {
        json!([
            { "trade_mode": "trading_disabled", "week_start_time": "Mon, 00:00:00", "week_end_time": "Mon, 14:29:59" },
            { "trade_mode": "enabled", "week_start_time": "Mon, 14:30:00", "week_end_time": "Mon, 20:59:59" },
            { "trade_mode": "enabled", "week_start_time": "Tue, 14:30:00", "week_end_time": "Tue, 20:59:59" }
        ])
    }

    #[test]
    fn stock_category_filter_rejects_forex_crypto_and_indices() {
        let fixture = [
            ("EURUSD", "Majors"),
            ("BTCUSD", "Crypto"),
            ("US500", "Indices"),
            ("XAUUSD", "Metals"),
            ("AAPL", "Stocks"),
            ("MSFT", "US Shares"),
            ("NVDA", "Equity"),
        ];
        let stocks: Vec<&str> = fixture
            .iter()
            .filter(|(_, c)| is_stock_category(c))
            .map(|(s, _)| *s)
            .collect();
        assert_eq!(stocks, vec!["AAPL", "MSFT", "NVDA"]);
        assert!(!is_stock_category("Majors"));
        assert!(!is_stock_category("Crypto"));
        assert!(!is_stock_category("Indices"));
        assert!(!is_stock_category(""));
    }

    #[test]
    fn session_classifier_marks_bars_and_gaps_outside_session() {
        let sessions = parse_trade_sessions(&sample_sessions());
        assert_eq!(sessions.len(), 2);

        let in_sess = Utc.with_ymd_and_hms(2026, 12, 21, 15, 0, 0).unwrap();
        let out_sess = Utc.with_ymd_and_hms(2026, 12, 21, 10, 0, 0).unwrap();
        let end_in = Utc.with_ymd_and_hms(2026, 12, 21, 20, 59, 59).unwrap();
        let end_out = Utc.with_ymd_and_hms(2026, 12, 21, 21, 0, 0).unwrap();
        assert!(is_in_session(in_sess, &sessions));
        assert!(!is_in_session(out_sess, &sessions));
        assert!(is_in_session(end_in, &sessions));
        assert!(!is_in_session(end_out, &sessions));

        // 10:00 -> 16:00 Monday: the missing 15:00 bar is inside session -> InsideSession.
        let curr = Utc.with_ymd_and_hms(2026, 12, 21, 16, 0, 0).unwrap();
        assert_eq!(
            classify_gap(out_sess, curr, &sessions, 3600),
            GapKind::InsideSession
        );
        // 16:00 -> 22:00 Monday: missing 17:00..21:00 are inside session -> InsideSession.
        let late = Utc.with_ymd_and_hms(2026, 12, 21, 22, 0, 0).unwrap();
        assert_eq!(
            classify_gap(curr, late, &sessions, 3600),
            GapKind::InsideSession
        );
        // 22:00 -> 23:00 Monday: no expected bar inside session -> OutsideSession.
        let late2 = Utc.with_ymd_and_hms(2026, 12, 21, 23, 0, 0).unwrap();
        assert_eq!(
            classify_gap(late, late2, &sessions, 3600),
            GapKind::OutsideSession
        );
        // D1 gap Monday -> Wednesday: Tuesday has a session -> InsideSession.
        let mon = Utc.with_ymd_and_hms(2026, 12, 21, 0, 0, 0).unwrap();
        let wed = Utc.with_ymd_and_hms(2026, 12, 23, 0, 0, 0).unwrap();
        assert_eq!(classify_d1_gap(mon, wed, &sessions), GapKind::InsideSession);
    }

    #[test]
    fn us_equity_session_converts_to_utc_across_dst() {
        // 2026: DST starts Mar 8, ends Nov 1.
        let (o, c) = us_equity_regular_session_utc(NaiveDate::from_ymd_opt(2026, 3, 6).unwrap());
        assert_eq!(o, Utc.with_ymd_and_hms(2026, 3, 6, 14, 30, 0).unwrap());
        assert_eq!(c, Utc.with_ymd_and_hms(2026, 3, 6, 21, 0, 0).unwrap());
        let (o, c) = us_equity_regular_session_utc(NaiveDate::from_ymd_opt(2026, 3, 9).unwrap());
        assert_eq!(o, Utc.with_ymd_and_hms(2026, 3, 9, 13, 30, 0).unwrap());
        assert_eq!(c, Utc.with_ymd_and_hms(2026, 3, 9, 20, 0, 0).unwrap());
        let (o, c) = us_equity_regular_session_utc(NaiveDate::from_ymd_opt(2026, 11, 2).unwrap());
        assert_eq!(o, Utc.with_ymd_and_hms(2026, 11, 2, 14, 30, 0).unwrap());
        assert_eq!(c, Utc.with_ymd_and_hms(2026, 11, 2, 21, 0, 0).unwrap());
        // Regression P0A-04-A1: 2025-03-01 & 2025-11-01 are Saturdays (DST starts Sun Mar 9, ends Sun Nov 2);
        // 2026-03-01 & 2026-11-01 are Sundays (DST starts Sun Mar 8, ends Sun Nov 1).
        let (o, c) = us_equity_regular_session_utc(NaiveDate::from_ymd_opt(2026, 3, 8).unwrap());
        assert_eq!(o, Utc.with_ymd_and_hms(2026, 3, 8, 13, 30, 0).unwrap());
        assert_eq!(c, Utc.with_ymd_and_hms(2026, 3, 8, 20, 0, 0).unwrap());
        let (o, c) = us_equity_regular_session_utc(NaiveDate::from_ymd_opt(2025, 3, 9).unwrap());
        assert_eq!(o, Utc.with_ymd_and_hms(2025, 3, 9, 13, 30, 0).unwrap());
        assert_eq!(c, Utc.with_ymd_and_hms(2025, 3, 9, 20, 0, 0).unwrap());
        let (o, c) = us_equity_regular_session_utc(NaiveDate::from_ymd_opt(2025, 11, 2).unwrap());
        assert_eq!(o, Utc.with_ymd_and_hms(2025, 11, 2, 14, 30, 0).unwrap());
        assert_eq!(c, Utc.with_ymd_and_hms(2025, 11, 2, 21, 0, 0).unwrap());
    }

    #[test]
    fn stock_spread_stats_use_absolute_price_and_bps() {
        let resp = json!({
            "candles": [{
                "time": "2026-12-21T15:00:00Z",
                "bid": {"open": 200.00, "high": 201.00, "low": 199.00, "close": 200.00},
                "ask": {"open": 200.10, "high": 201.10, "low": 199.10, "close": 200.10},
                "volume": 100
            }]
        });
        let (bars, sep) = parse_exness_candles(&resp);
        assert!(sep);
        let s = compute_stock_spread_stats(&bars);
        assert_eq!(s.sample_count, 1);
        assert!((s.median_abs - 0.10).abs() < 1e-9);
        assert!((s.median_bps - (0.10 / 200.05 * 10_000.0)).abs() < 1e-6);
    }
}
