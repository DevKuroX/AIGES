//! Read-only CFD stock probe for P0A-04 (A-03). No order endpoints, no raw data committed.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use serde::Serialize;
use serde_json::{json, Value};

use crate::analysis::{
    analyze_quality, build_revision_snapshot, diff_revisions, parse_exness_candles,
    timeframe_seconds, ParsedCandle, RevisionDiffReport, RevisionSnapshot,
};
use crate::client::{AccountSummary, ExnessClientError, ExnessReadOnlyClient};
use crate::stock::{
    classify_d1_gap, classify_gap, compute_stock_spread_stats, is_in_session, is_stock_category,
    parse_available_instruments, parse_trade_sessions, select_liquid_stocks,
    us_equity_regular_session_utc, GapKind, SessionWindow, StockSpreadStats,
};

const PREFERRED_LIQUID: &[&str] = &["AAPL", "MSFT", "NVDA", "AMZN", "TSLA"];
const SPLIT_EVENTS: &[(&str, &str, u32)] = &[
    ("AAPL", "2020-08-31", 4),
    ("TSLA", "2022-08-25", 3),
    ("NVDA", "2024-06-10", 10),
    ("AMZN", "2022-06-06", 20),
    ("GOOGL", "2022-07-18", 20),
];

#[derive(Debug, Clone)]
pub struct StockProbeConfig {
    pub results_dir: std::path::PathBuf,
    pub raw_dir: std::path::PathBuf,
    pub top_n: usize,
}

#[derive(Debug, Serialize)]
struct GapInfo {
    from_utc: String,
    to_utc: String,
    gap_seconds: i64,
    classification: GapKind,
}

#[derive(Debug, Serialize)]
struct StockHistorySummary {
    symbol: String,
    timeframe: String,
    earliest_utc: Option<String>,
    latest_utc: Option<String>,
    bar_count: usize,
    bid_ask_separate: bool,
    timezone_all_utc: bool,
    duplicate_timestamps: usize,
    non_monotonic_timestamps: usize,
    ask_lt_bid_count: usize,
    zero_or_negative_price_count: usize,
    ohlc_invalid_count: usize,
    gap_outside_session_count: usize,
    gap_inside_session_count: usize,
    missing_bars_estimate: usize,
    bars_outside_session_count: usize,
    top_gaps: Vec<GapInfo>,
    spread_close: StockSpreadStats,
    max_abs_jump_gt_50bps_count: usize,
    probe_note: Option<String>,
}

#[derive(Debug, Serialize)]
struct SessionComparisonRow {
    date: String,
    provider_open_utc: Option<String>,
    provider_close_utc: Option<String>,
    us_open_utc: String,
    us_close_utc: String,
    open_diff_minutes: Option<i64>,
    close_diff_minutes: Option<i64>,
    matches_us_regular: bool,
}

#[derive(Debug, Serialize)]
struct StockConditionSummary {
    symbol: String,
    category: String,
    calc_mode: String,
    trade_mode: String,
    point_digits: Value,
    contract_size: Value,
    volume_min: Value,
    volume_step: Value,
    volume_max: Value,
    margin_percent: Value,
    swap_long: Value,
    swap_short: Value,
    swap_multipliers: Value,
    trade_sessions_enabled_utc: Vec<String>,
    session_comparison: Vec<SessionComparisonRow>,
}

#[derive(Debug, Serialize)]
struct SplitCheck {
    symbol: String,
    event_date: Option<String>,
    split_ratio: Option<u32>,
    prev_bar_date: Option<String>,
    prev_close: Option<String>,
    event_bar_date: Option<String>,
    event_open: Option<String>,
    observed_open_ratio: Option<f64>,
    expected_unadjusted_ratio: Option<f64>,
    split_sized_drop_observed: Option<bool>,
    note: String,
}

#[derive(Debug, Serialize)]
struct StockProbeSummary {
    generated_at_utc: String,
    account: AccountSummary,
    max_candles_per_request: i64,
    availability: Value,
    selected_symbols: Vec<String>,
    selection_note: String,
    conditions: Vec<StockConditionSummary>,
    history: Vec<StockHistorySummary>,
    corporate_action_checks: Vec<SplitCheck>,
    survivorship_bias: Value,
    revision_check: Value,
    requests_total: u64,
    http_429_count: u64,
    verdicts: BTreeMap<String, String>,
    limitations: Vec<String>,
}

fn save_json<T: Serialize>(path: &Path, val: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    fs::write(path, body).map_err(|e| e.to_string())
}

fn fmt_utc(dt: DateTime<Utc>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn fmt_hms(sec: u32) -> String {
    format!("{:02}:{:02}:{:02}", sec / 3600, (sec % 3600) / 60, sec % 60)
}

async fn find_earliest_candle(
    client: &ExnessReadOnlyClient,
    instrument: &str,
    tf: &str,
    now: DateTime<Utc>,
) -> (Option<DateTime<Utc>>, usize, bool, Option<String>) {
    let mut reqs = 0usize;
    let probes = [
        "2010-01-01T00:00:00Z",
        "2015-01-01T00:00:00Z",
        "2018-01-01T00:00:00Z",
        "2020-01-01T00:00:00Z",
        "2022-01-01T00:00:00Z",
        "2024-01-01T00:00:00Z",
        "2025-01-01T00:00:00Z",
        "2026-01-01T00:00:00Z",
    ];
    for p in probes {
        reqs += 1;
        match client
            .get_candles_from_count(instrument, tf, p, 5, "both")
            .await
        {
            Ok(v) => {
                let (bars, s) = parse_exness_candles(&v);
                if !bars.is_empty() {
                    return (Some(bars[0].timestamp_utc), reqs, s, None);
                }
            }
            Err(e) => {
                let not_found = matches!(&e, ExnessClientError::Api { status: 404, .. });
                if not_found || p == probes[probes.len() - 1] {
                    return (None, reqs, false, Some(e.to_string()));
                }
            }
        }
    }
    reqs += 1;
    let now_iso = now.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    match client
        .get_candles_from_count(instrument, tf, &now_iso, -1000, "both")
        .await
    {
        Ok(v) => {
            let (bars, s) = parse_exness_candles(&v);
            (bars.first().map(|b| b.timestamp_utc), reqs, s, None)
        }
        Err(e) => (None, reqs, false, Some(e.to_string())),
    }
}

async fn fetch_range_paginated(
    client: &ExnessReadOnlyClient,
    instrument: &str,
    tf: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    max_candles_per_req: i64,
) -> Result<(Vec<ParsedCandle>, usize, bool), String> {
    let step_sec = timeframe_seconds(tf);
    let mut cursor = start;
    let mut all = Vec::new();
    let mut reqs = 0usize;
    let mut sep_all = true;
    while cursor < end {
        let from_iso = cursor.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        reqs += 1;
        let resp = client
            .get_candles_from_count(instrument, tf, &from_iso, max_candles_per_req, "both")
            .await
            .map_err(|e| e.to_string())?;
        let (bars, sep) = parse_exness_candles(&resp);
        if bars.is_empty() {
            break;
        }
        if !sep {
            sep_all = false;
        }
        let last_ts = bars.last().unwrap().timestamp_utc;
        for b in bars {
            if b.timestamp_utc >= start && b.timestamp_utc <= end {
                all.push(b);
            }
        }
        if last_ts >= end {
            break;
        }
        let next_cursor = last_ts + Duration::seconds(step_sec);
        if next_cursor <= cursor {
            break;
        }
        cursor = next_cursor;
    }
    Ok((all, reqs, sep_all))
}

fn summarize_history(
    symbol: &str,
    timeframe: &str,
    bars: &[ParsedCandle],
    bid_ask_separate: bool,
    sessions: &[SessionWindow],
) -> StockHistorySummary {
    let step_sec = timeframe_seconds(timeframe);
    let mut gaps: Vec<GapInfo> = Vec::new();
    let mut outside = 0usize;
    let mut inside = 0usize;
    let mut missing_est = 0usize;
    let mut bars_outside = 0usize;
    let mut prev_ts: Option<DateTime<Utc>> = None;
    let mut prev_mid: Option<rust_decimal::Decimal> = None;
    let mut jumps = 0usize;
    let two = rust_decimal::Decimal::from(2);

    for c in bars {
        if timeframe == "H1" && !sessions.is_empty() && !is_in_session(c.timestamp_utc, sessions) {
            bars_outside += 1;
        }
        if let Some(pts) = prev_ts {
            let delta = (c.timestamp_utc - pts).num_seconds();
            if delta > step_sec {
                let kind = if timeframe == "H1" {
                    classify_gap(pts, c.timestamp_utc, sessions, step_sec)
                } else {
                    classify_d1_gap(pts, c.timestamp_utc, sessions)
                };
                match kind {
                    GapKind::OutsideSession => outside += 1,
                    GapKind::InsideSession => inside += 1,
                }
                if delta % step_sec == 0 {
                    missing_est += ((delta / step_sec) - 1).max(0) as usize;
                } else {
                    missing_est += 1;
                }
                gaps.push(GapInfo {
                    from_utc: pts.to_rfc3339(),
                    to_utc: c.timestamp_utc.to_rfc3339(),
                    gap_seconds: delta,
                    classification: kind,
                });
            }
        }
        prev_ts = Some(c.timestamp_utc);
        let mid = (c.bid_close + c.ask_close) / two;
        if let Some(pm) = prev_mid {
            if pm > rust_decimal::Decimal::ZERO {
                if let Some(v) =
                    rust_decimal::prelude::ToPrimitive::to_f64(&((mid - pm).abs() / pm))
                {
                    if v > 0.0050 {
                        jumps += 1;
                    }
                }
            }
        }
        prev_mid = Some(mid);
    }

    let q = analyze_quality(symbol, timeframe, bars, bid_ask_separate);
    gaps.sort_by_key(|g| std::cmp::Reverse(g.gap_seconds));
    let top_gaps = gaps.into_iter().take(5).collect();

    StockHistorySummary {
        symbol: symbol.to_string(),
        timeframe: timeframe.to_string(),
        earliest_utc: bars.first().map(|c| fmt_utc(c.timestamp_utc)),
        latest_utc: bars.last().map(|c| fmt_utc(c.timestamp_utc)),
        bar_count: bars.len(),
        bid_ask_separate,
        timezone_all_utc: q.timezone_all_utc,
        duplicate_timestamps: q.duplicate_timestamps,
        non_monotonic_timestamps: q.non_monotonic_timestamps,
        ask_lt_bid_count: q.ask_lt_bid_count,
        zero_or_negative_price_count: q.zero_or_negative_price_count,
        ohlc_invalid_count: q.ohlc_invalid_count,
        gap_outside_session_count: outside,
        gap_inside_session_count: inside,
        missing_bars_estimate: missing_est,
        bars_outside_session_count: bars_outside,
        top_gaps,
        spread_close: compute_stock_spread_stats(bars),
        max_abs_jump_gt_50bps_count: jumps,
        probe_note: None,
    }
}

fn provider_window_for_weekday(sessions: &[SessionWindow], weekday: u32) -> Option<(u32, u32)> {
    let wins: Vec<&SessionWindow> = sessions.iter().filter(|s| s.weekday == weekday).collect();
    if wins.is_empty() {
        return None;
    }
    let open = wins.iter().map(|s| s.start_sec).min()?;
    let close = wins.iter().map(|s| s.end_sec).max()?;
    Some((open, close))
}

fn session_comparison(sessions: &[SessionWindow]) -> Vec<SessionComparisonRow> {
    let dates = [
        NaiveDate::from_ymd_opt(2026, 3, 6).unwrap(),
        NaiveDate::from_ymd_opt(2026, 3, 9).unwrap(),
        NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
        NaiveDate::from_ymd_opt(2026, 11, 2).unwrap(),
    ];
    let mut rows = Vec::new();
    for date in dates {
        let (us_open, us_close) = us_equity_regular_session_utc(date);
        let wd = date.weekday().num_days_from_monday();
        let (p_open, p_close) = match provider_window_for_weekday(sessions, wd) {
            Some((o, c)) => (Some(o), Some(c)),
            None => (None, None),
        };
        let us_open_sec = us_open.timestamp() % 86_400;
        let us_close_sec = us_close.timestamp() % 86_400;
        let open_diff = p_open.map(|o| (i64::from(o) - us_open_sec) / 60);
        let close_diff = p_close.map(|c| (i64::from(c) - us_close_sec) / 60);
        rows.push(SessionComparisonRow {
            date: date.to_string(),
            provider_open_utc: p_open.map(fmt_hms),
            provider_close_utc: p_close.map(fmt_hms),
            us_open_utc: fmt_hms(us_open_sec as u32),
            us_close_utc: fmt_hms(us_close_sec as u32),
            open_diff_minutes: open_diff,
            close_diff_minutes: close_diff,
            matches_us_regular: open_diff == Some(0) && close_diff == Some(0),
        });
    }
    rows
}

fn split_checks(symbol: &str, d1_bars: &[ParsedCandle]) -> Vec<SplitCheck> {
    let events: Vec<&(&str, &str, u32)> = SPLIT_EVENTS
        .iter()
        .filter(|(s, _, _)| s.eq_ignore_ascii_case(symbol))
        .collect();
    if events.is_empty() {
        return vec![SplitCheck {
            symbol: symbol.to_string(),
            event_date: None,
            split_ratio: None,
            prev_bar_date: None,
            prev_close: None,
            event_bar_date: None,
            event_open: None,
            observed_open_ratio: None,
            expected_unadjusted_ratio: None,
            split_sized_drop_observed: None,
            note: "No known split event in SPLIT_EVENTS for this symbol; dividend/split adjustment not proven from candles alone.".to_string(),
        }];
    }
    let mut out = Vec::new();
    for (_, date_str, ratio) in events {
        let Ok(event_date) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") else {
            continue;
        };
        let prev = d1_bars
            .iter()
            .rev()
            .find(|b| b.timestamp_utc.date_naive() < event_date);
        let event = d1_bars
            .iter()
            .find(|b| b.timestamp_utc.date_naive() >= event_date);
        let (Some(p), Some(e)) = (prev, event) else {
            out.push(SplitCheck {
                symbol: symbol.to_string(),
                event_date: Some(date_str.to_string()),
                split_ratio: Some(*ratio),
                prev_bar_date: None,
                prev_close: None,
                event_bar_date: None,
                event_open: None,
                observed_open_ratio: None,
                expected_unadjusted_ratio: Some(1.0 / f64::from(*ratio)),
                split_sized_drop_observed: None,
                note: "Split date outside fetched D1 history or adjacent bars missing.".to_string(),
            });
            continue;
        };
        let p_close = rust_decimal::prelude::ToPrimitive::to_f64(&p.bid_close).unwrap_or(0.0);
        let e_open = rust_decimal::prelude::ToPrimitive::to_f64(&e.bid_open).unwrap_or(0.0);
        let obs = if p_close > 0.0 {
            Some(e_open / p_close)
        } else {
            None
        };
        let expected = 1.0 / f64::from(*ratio);
        let drop_obs = obs.map(|r| r < 0.5);
        out.push(SplitCheck {
            symbol: symbol.to_string(),
            event_date: Some(date_str.to_string()),
            split_ratio: Some(*ratio),
            prev_bar_date: Some(p.timestamp_utc.date_naive().to_string()),
            prev_close: Some(p.bid_close.to_string()),
            event_bar_date: Some(e.timestamp_utc.date_naive().to_string()),
            event_open: Some(e.bid_open.to_string()),
            observed_open_ratio: obs,
            expected_unadjusted_ratio: Some(expected),
            split_sized_drop_observed: drop_obs,
            note: if drop_obs == Some(true) {
                "Split-sized price drop observed; CFD appears unadjusted for this split.".to_string()
            } else {
                "No split-sized drop observed around known split date; price series appears continuous/adjusted (absence does not prove dividend adjustment).".to_string()
            },
        });
    }
    out
}

fn value_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

pub async fn run_stock_cfd_probe(
    client: &ExnessReadOnlyClient,
    cfg: &StockProbeConfig,
    account: &AccountSummary,
    max_candles: i64,
) -> Result<(), String> {
    let now = Utc::now();
    let inst_resp = client
        .get_available_instruments()
        .await
        .map_err(|e| e.to_string())?;
    let symbols = parse_available_instruments(&inst_resp);

    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut stock_conditions: BTreeMap<String, Value> = BTreeMap::new();
    let mut stock_trade_mode_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut stock_with_nonempty_sessions = 0usize;
    let mut stock_with_enabled_sessions = 0usize;
    let mut condition_errors = 0usize;
    for sym in &symbols {
        match client.get_instrument_condition(sym).await {
            Ok(cond) => {
                let cat = cond
                    .get("category")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                *category_counts.entry(cat.clone()).or_insert(0) += 1;
                if is_stock_category(&cat) {
                    let tm = cond
                        .get("trade_mode")
                        .and_then(|v| v.as_str())
                        .unwrap_or("<missing>")
                        .to_string();
                    *stock_trade_mode_counts.entry(tm).or_insert(0) += 1;
                    let has_sessions = cond
                        .get("trade_sessions")
                        .and_then(|v| v.as_array())
                        .map(|a| !a.is_empty())
                        .unwrap_or(false);
                    if has_sessions {
                        stock_with_nonempty_sessions += 1;
                    }
                    if !parse_trade_sessions(cond.get("trade_sessions").unwrap_or(&Value::Null))
                        .is_empty()
                    {
                        stock_with_enabled_sessions += 1;
                    }
                    stock_conditions.insert(sym.clone(), cond);
                }
            }
            Err(_) => condition_errors += 1,
        }
    }

    let stock_symbols: Vec<String> = stock_conditions.keys().cloned().collect();
    let selected = select_liquid_stocks(&stock_symbols, PREFERRED_LIQUID, cfg.top_n);
    let availability = json!({
        "total_instruments": symbols.len(),
        "conditions_probed": symbols.len().saturating_sub(condition_errors),
        "condition_errors": condition_errors,
        "category_counts": category_counts,
        "stock_symbol_count": stock_symbols.len(),
        "stock_trade_mode_counts": stock_trade_mode_counts,
        "stock_with_nonempty_trade_sessions": stock_with_nonempty_sessions,
        "stock_with_enabled_trade_sessions": stock_with_enabled_sessions,
        "stock_examples": stock_symbols.iter().take(15).cloned().collect::<Vec<_>>(),
        "verdict": if stock_symbols.is_empty() { "FAIL" } else { "PASS" },
        "evidence": if stock_symbols.is_empty() {
            "No instrument with stock/share/equity category returned by getInstrumentCondition."
        } else {
            "Stock symbols filtered strictly by provider category via is_stock_category (never calc_mode)."
        }
    });

    let mut conditions_out = Vec::new();
    let mut history_out = Vec::new();
    let mut split_out = Vec::new();
    let mut revision_snapshots: Vec<RevisionSnapshot> = Vec::new();
    let mut all_conditions_complete = selected.len() == cfg.top_n;
    let mut all_depth_ok = !selected.is_empty();
    let mut all_bid_ask = !selected.is_empty();
    let mut all_sessions_ok = !selected.is_empty();
    let mut all_dst_aligned = true;

    for sym in &selected {
        let Some(cond) = stock_conditions.get(sym) else {
            all_conditions_complete = false;
            continue;
        };
        let sessions = parse_trade_sessions(cond.get("trade_sessions").unwrap_or(&Value::Null));
        if sessions.is_empty() {
            all_sessions_ok = false;
        }
        let session_cmp = session_comparison(&sessions);
        if !session_cmp.iter().all(|r| r.matches_us_regular) {
            all_dst_aligned = false;
        }
        let enabled_windows: Vec<String> = sessions
            .iter()
            .map(|s| {
                format!(
                    "wd{}:{}-{}",
                    s.weekday,
                    fmt_hms(s.start_sec),
                    fmt_hms(s.end_sec.min(86_399))
                )
            })
            .collect();
        let required_present = cond.get("point_digits").is_some()
            && cond.get("contract_size").is_some()
            && cond.get("volume_min").is_some()
            && cond.get("volume_step").is_some()
            && cond.get("margin_percent").is_some()
            && cond.get("swap_long").is_some()
            && cond.get("swap_short").is_some()
            && cond.get("trade_sessions").is_some();
        if !required_present {
            all_conditions_complete = false;
        }
        conditions_out.push(StockConditionSummary {
            symbol: sym.clone(),
            category: value_text(cond.get("category")),
            calc_mode: value_text(cond.get("calc_mode")),
            trade_mode: value_text(cond.get("trade_mode")),
            point_digits: cond.get("point_digits").cloned().unwrap_or(Value::Null),
            contract_size: cond.get("contract_size").cloned().unwrap_or(Value::Null),
            volume_min: cond.get("volume_min").cloned().unwrap_or(Value::Null),
            volume_step: cond.get("volume_step").cloned().unwrap_or(Value::Null),
            volume_max: cond.get("volume_max").cloned().unwrap_or(Value::Null),
            margin_percent: cond.get("margin_percent").cloned().unwrap_or(Value::Null),
            swap_long: cond.get("swap_long").cloned().unwrap_or(Value::Null),
            swap_short: cond.get("swap_short").cloned().unwrap_or(Value::Null),
            swap_multipliers: cond.get("swap_multipliers").cloned().unwrap_or(Value::Null),
            trade_sessions_enabled_utc: enabled_windows,
            session_comparison: session_cmp,
        });

        let mut d1_bars_for_split: Vec<ParsedCandle> = Vec::new();
        let mut instrument_not_found = false;
        for tf in ["H1", "D1"] {
            if instrument_not_found {
                history_out.push(StockHistorySummary {
                    symbol: sym.clone(),
                    timeframe: tf.to_string(),
                    earliest_utc: None,
                    latest_utc: None,
                    bar_count: 0,
                    bid_ask_separate: false,
                    timezone_all_utc: false,
                    duplicate_timestamps: 0,
                    non_monotonic_timestamps: 0,
                    ask_lt_bid_count: 0,
                    zero_or_negative_price_count: 0,
                    ohlc_invalid_count: 0,
                    gap_outside_session_count: 0,
                    gap_inside_session_count: 0,
                    missing_bars_estimate: 0,
                    bars_outside_session_count: 0,
                    top_gaps: vec![],
                    spread_close: compute_stock_spread_stats(&[]),
                    max_abs_jump_gt_50bps_count: 0,
                    probe_note: Some(
                        "skipped: earlier timeframe returned MARKET_INSTRUMENT_NOT_FOUND; no further candle requests made".to_string(),
                    ),
                });
                continue;
            }
            let (earliest, _probe_reqs, _sep, probe_note) =
                find_earliest_candle(client, sym, tf, now).await;
            if probe_note
                .as_deref()
                .map(|n| n.contains("MARKET_INSTRUMENT_NOT_FOUND"))
                .unwrap_or(false)
            {
                instrument_not_found = true;
            }
            let Some(start_dt) = earliest else {
                all_depth_ok = false;
                all_bid_ask = false;
                history_out.push(StockHistorySummary {
                    symbol: sym.clone(),
                    timeframe: tf.to_string(),
                    earliest_utc: None,
                    latest_utc: None,
                    bar_count: 0,
                    bid_ask_separate: false,
                    timezone_all_utc: false,
                    duplicate_timestamps: 0,
                    non_monotonic_timestamps: 0,
                    ask_lt_bid_count: 0,
                    zero_or_negative_price_count: 0,
                    ohlc_invalid_count: 0,
                    gap_outside_session_count: 0,
                    gap_inside_session_count: 0,
                    missing_bars_estimate: 0,
                    bars_outside_session_count: 0,
                    top_gaps: vec![],
                    spread_close: compute_stock_spread_stats(&[]),
                    max_abs_jump_gt_50bps_count: 0,
                    probe_note,
                });
                continue;
            };
            let (bars, _reqs, sep_all) =
                fetch_range_paginated(client, sym, tf, start_dt, now, max_candles).await?;
            if bars.is_empty() {
                all_depth_ok = false;
            }
            if !sep_all {
                all_bid_ask = false;
            }
            let mut summary = summarize_history(sym, tf, &bars, sep_all, &sessions);
            summary.probe_note = None;
            if summary.spread_close.sample_count == 0 && tf == "H1" {
                all_bid_ask = false;
            }
            if tf == "D1" {
                d1_bars_for_split = bars.clone();
                let rev_from = now - Duration::days(90);
                let slice: Vec<ParsedCandle> = bars
                    .iter()
                    .filter(|b| b.timestamp_utc >= rev_from)
                    .cloned()
                    .collect();
                if !slice.is_empty() {
                    revision_snapshots.push(build_revision_snapshot(
                        sym,
                        "D1",
                        &fmt_utc(rev_from),
                        &fmt_utc(now),
                        &slice,
                    ));
                }
            } else {
                let rev_from = now - Duration::days(30);
                let slice: Vec<ParsedCandle> = bars
                    .iter()
                    .filter(|b| b.timestamp_utc >= rev_from)
                    .cloned()
                    .collect();
                if !slice.is_empty() {
                    revision_snapshots.push(build_revision_snapshot(
                        sym,
                        "H1",
                        &fmt_utc(rev_from),
                        &fmt_utc(now),
                        &slice,
                    ));
                }
            }
            history_out.push(summary);
            eprintln!(
                "[P0A-04] {sym} {tf}: {} bars ({}..{})",
                bars.len(),
                bars.first()
                    .map(|b| fmt_utc(b.timestamp_utc))
                    .unwrap_or_default(),
                bars.last()
                    .map(|b| fmt_utc(b.timestamp_utc))
                    .unwrap_or_default()
            );
        }
        split_out.extend(split_checks(sym, &d1_bars_for_split));
    }

    fs::create_dir_all(&cfg.raw_dir).map_err(|e| e.to_string())?;
    save_json(
        &cfg.raw_dir.join("stock_revision_run1.json"),
        &revision_snapshots,
    )?;

    let (requests_total, http_429_count) = client.stats().await;
    let mut verdicts = BTreeMap::new();
    verdicts.insert(
        "1_availability".to_string(),
        if stock_symbols.is_empty() {
            "FAIL"
        } else {
            "PASS"
        }
        .to_string(),
    );
    verdicts.insert(
        "2_conditions".to_string(),
        if all_conditions_complete {
            "PASS"
        } else {
            "FAIL"
        }
        .to_string(),
    );
    verdicts.insert(
        "3_history_depth".to_string(),
        if all_depth_ok { "PASS" } else { "FAIL" }.to_string(),
    );
    verdicts.insert(
        "4_session_vs_us_equity".to_string(),
        if all_sessions_ok { "PASS" } else { "FAIL" }.to_string(),
    );
    verdicts.insert(
        "5_bid_ask_spread".to_string(),
        if all_bid_ask { "PASS" } else { "FAIL" }.to_string(),
    );
    verdicts.insert("6_corporate_action".to_string(), "INCONCLUSIVE".to_string());
    verdicts.insert("7_revision".to_string(), "NOT RUN".to_string());
    verdicts.insert(
        "8_request_limit".to_string(),
        if http_429_count == 0 && requests_total > 0 {
            "PASS"
        } else {
            "FAIL"
        }
        .to_string(),
    );
    verdicts.insert("9_survivorship_bias".to_string(), "PASS".to_string());

    let summary = StockProbeSummary {
        generated_at_utc: Utc::now().to_rfc3339(),
        account: account.clone(),
        max_candles_per_request: max_candles,
        availability,
        selected_symbols: selected.clone(),
        selection_note: "Preferred liquid US CFD stocks if present, else sorted available stock symbols; category filter uses provider category only.".to_string(),
        conditions: conditions_out,
        history: history_out,
        corporate_action_checks: split_out,
        survivorship_bias: json!({
            "current_stock_symbol_count": stock_symbols.len(),
            "delisted_history_available_from_api": false,
            "label": "survivorship_bias: getAvailableInstrumentList/getInstrumentCondition only return currently available symbols; historical delisted/removed stock CFDs are absent. Every stock dataset from this source must carry this label.",
            "evidence": "No delisted-instrument endpoint is present in the read-only Trader API client; only current snapshot endpoints are used."
        }),
        revision_check: Value::Null,
        requests_total,
        http_429_count,
        verdicts,
        limitations: vec![
            "Demo account only (is_demo=true); demo vs real feed parity unverified.".to_string(),
            "Survivorship bias: only currently listed CFD stock symbols are visible; delisted symbols are not retrievable.".to_string(),
            "Corporate action adjustment cannot be proven from candles alone; split-date jump checks are observational only.".to_string(),
            "D1 bars open at 00:00 UTC (provider convention), not at US cash-session close.".to_string(),
            if all_dst_aligned {
                "Provider trade_sessions matched US regular session across sampled March/November DST dates.".to_string()
            } else {
                "Provider trade_sessions did NOT match US regular session on all sampled March/November DST dates; see session_comparison rows.".to_string()
            },
        ],
    };
    save_json(&cfg.results_dir.join("summary.json"), &summary)?;
    eprintln!(
        "[P0A-04] summary written: stocks={}, selected={:?}, requests={}, 429={}",
        stock_symbols.len(),
        selected,
        requests_total,
        http_429_count
    );
    Ok(())
}

pub async fn run_stock_revision_check(
    client: &ExnessReadOnlyClient,
    cfg: &StockProbeConfig,
    max_candles: i64,
) -> Result<(), String> {
    let run1_path = cfg.raw_dir.join("stock_revision_run1.json");
    let run1_str = fs::read_to_string(&run1_path)
        .map_err(|e| format!("read {} failed: {e}", run1_path.display()))?;
    let run1_snaps: Vec<RevisionSnapshot> =
        serde_json::from_str(&run1_str).map_err(|e| e.to_string())?;
    let mut diffs: Vec<RevisionDiffReport> = Vec::new();
    for snap1 in &run1_snaps {
        let start = DateTime::parse_from_rfc3339(&snap1.from_utc)
            .map_err(|e| e.to_string())?
            .with_timezone(&Utc);
        let end = DateTime::parse_from_rfc3339(&snap1.to_utc)
            .map_err(|e| e.to_string())?
            .with_timezone(&Utc);
        let (bars2, _reqs, _) = fetch_range_paginated(
            client,
            &snap1.instrument,
            &snap1.timeframe,
            start,
            end,
            max_candles,
        )
        .await?;
        let snap2 = build_revision_snapshot(
            &snap1.instrument,
            &snap1.timeframe,
            &snap1.from_utc,
            &snap1.to_utc,
            &bars2,
        );
        let diff = diff_revisions(snap1, &snap2);
        eprintln!(
            "[P0A-04] revision {} {}: elapsed={}s common={} unchanged={} modified={}",
            diff.instrument,
            diff.timeframe,
            diff.elapsed_seconds,
            diff.common_bars,
            diff.unchanged_bars,
            diff.modified_bars
        );
        diffs.push(diff);
    }
    let non_empty = !diffs.is_empty();
    let elapsed_ok = non_empty && diffs.iter().all(|d| d.elapsed_seconds >= 3600);
    let all_identical = non_empty
        && diffs.iter().all(|d| {
            d.modified_bars == 0
                && d.added_bars == 0
                && d.removed_bars == 0
                && d.common_bars == d.run1_bar_count
                && d.common_bars == d.run2_bar_count
        });
    let report = json!({
        "captured_at_utc": Utc::now().to_rfc3339(),
        "elapsed_ge_1h": elapsed_ok,
        "all_identical": all_identical,
        "revision_snapshots_available": run1_snaps.len(),
        "note": if non_empty { "compared re-fetched windows against run-1 snapshots" } else { "no revision snapshots available (no stock history bars returned by provider); revision cannot be verified" },
        "items": diffs,
    });
    save_json(&cfg.results_dir.join("revision_check.json"), &report)?;

    // Update summary.json verdict 7 in place (UTF-8 written by this program).
    let summary_path = cfg.results_dir.join("summary.json");
    if let Ok(txt) = fs::read_to_string(&summary_path) {
        if let Ok(mut val) = serde_json::from_str::<Value>(&txt) {
            val["revision_check"] = report.clone();
            let verdict = if elapsed_ok && all_identical {
                "PASS"
            } else {
                "FAIL"
            };
            if let Some(v) = val.get_mut("verdicts").and_then(|v| v.as_object_mut()) {
                v.insert("7_revision".to_string(), Value::String(verdict.to_string()));
            }
            let (reqs, r429) = client.stats().await;
            val["revision_check_requests_total"] = json!(reqs);
            val["revision_check_http_429_count"] = json!(r429);
            save_json(&summary_path, &val)?;
        }
    }
    Ok(())
}
