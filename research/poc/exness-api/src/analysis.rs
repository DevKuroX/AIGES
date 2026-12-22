use std::collections::{BTreeMap, HashMap, HashSet};
use std::str::FromStr;

use chrono::{DateTime, Datelike, Timelike, Utc, Weekday};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedCandle {
    pub timestamp_utc: DateTime<Utc>,
    pub raw_time_str: String,
    pub bid_open: Decimal,
    pub bid_high: Decimal,
    pub bid_low: Decimal,
    pub bid_close: Decimal,
    pub ask_open: Decimal,
    pub ask_high: Decimal,
    pub ask_low: Decimal,
    pub ask_close: Decimal,
    pub volume: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpreadStats {
    pub unit: String,
    pub sample_count: usize,
    pub min: f64,
    pub median: f64,
    pub p90: f64,
    pub p99: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GapSample {
    pub from_utc: String,
    pub to_utc: String,
    pub gap_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualitySummary {
    pub instrument: String,
    pub timeframe: String,
    pub bar_count: usize,
    pub earliest_utc: Option<String>,
    pub latest_utc: Option<String>,
    pub bid_ask_separate: bool,
    pub timezone_all_utc: bool,
    pub open_hours_utc_histogram: BTreeMap<u32, usize>,
    pub volume_nonzero_count: usize,
    pub volume_zero_count: usize,
    pub volume_min: Option<String>,
    pub volume_max: Option<String>,
    pub duplicate_timestamps: usize,
    pub non_monotonic_timestamps: usize,
    pub ask_lt_bid_count: usize,
    pub zero_or_negative_price_count: usize,
    pub ohlc_invalid_count: usize,
    pub jump_gt_50bps_count: usize,
    pub weekday_gap_count: usize,
    pub weekend_or_holiday_gap_count: usize,
    pub max_weekday_gap_sec: i64,
    pub top_weekday_gaps: Vec<GapSample>,
    pub spread_close: SpreadStats,
    pub spread_open: SpreadStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionSnapshot {
    pub captured_at_utc: String,
    pub instrument: String,
    pub timeframe: String,
    pub from_utc: String,
    pub to_utc: String,
    pub bar_count: usize,
    pub bar_hashes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionDiffReport {
    pub instrument: String,
    pub timeframe: String,
    pub run1_captured_at_utc: String,
    pub run2_captured_at_utc: String,
    pub elapsed_seconds: i64,
    pub run1_bar_count: usize,
    pub run2_bar_count: usize,
    pub common_bars: usize,
    pub unchanged_bars: usize,
    pub modified_bars: usize,
    pub added_bars: usize,
    pub removed_bars: usize,
    pub sample_modified_timestamps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DukascopyComparisonRow {
    pub instrument: String,
    pub period: String,
    pub dukascopy_nonempty_hours: usize,
    pub exness_h1_bars_in_week: usize,
    pub overlapping_hours: usize,
    pub dukascopy_tick_spread_pips: SpreadStats,
    pub exness_h1_close_spread_overlap_pips: SpreadStats,
    pub exness_h1_open_spread_overlap_pips: SpreadStats,
    pub example_hour_utc: Option<String>,
    pub example_dukascopy_close_spread_pips: Option<f64>,
    pub example_exness_close_spread_pips: Option<f64>,
    pub example_mid_close_diff_pips: Option<f64>,
}

pub fn pip_size_for(instrument: &str) -> Decimal {
    if instrument.ends_with("JPY") {
        Decimal::new(1, 2) // 0.01
    } else {
        Decimal::new(1, 4) // 0.0001
    }
}

pub fn timeframe_seconds(tf: &str) -> i64 {
    match tf {
        "S1" => 1,
        "S5" => 5,
        "S15" => 15,
        "M1" => 60,
        "M3" => 180,
        "M5" => 300,
        "M10" => 600,
        "M15" => 900,
        "M30" => 1800,
        "H1" => 3600,
        "H2" => 7200,
        "H4" => 14400,
        "D1" => 86400,
        _ => 3600,
    }
}

fn parse_dec(v: &serde_json::Value) -> Option<Decimal> {
    match v {
        serde_json::Value::String(s) => Decimal::from_str(s.trim()).ok(),
        serde_json::Value::Number(n) => Decimal::from_str(&n.to_string()).ok(),
        _ => None,
    }
}

pub fn parse_exness_candles(resp: &serde_json::Value) -> (Vec<ParsedCandle>, bool) {
    let mut out = Vec::new();
    let mut all_had_separate_bid_ask = true;
    let Some(arr) = resp.get("candles").and_then(|v| v.as_array()) else {
        return (out, false);
    };

    for item in arr {
        let Some(raw_time) = item.get("time").and_then(|v| v.as_str()) else {
            continue;
        };
        let Ok(dt) = DateTime::parse_from_rfc3339(raw_time) else {
            continue;
        };
        let ts_utc = dt.with_timezone(&Utc);

        let bid = item.get("bid");
        let ask = item.get("ask");
        let (Some(b), Some(a)) = (bid, ask) else {
            all_had_separate_bid_ask = false;
            continue;
        };

        let get_ohlc = |obj: &serde_json::Value| -> Option<(Decimal, Decimal, Decimal, Decimal)> {
            let o = obj
                .get("open")
                .or_else(|| obj.get("o"))
                .and_then(parse_dec)?;
            let h = obj
                .get("high")
                .or_else(|| obj.get("h"))
                .and_then(parse_dec)?;
            let l = obj
                .get("low")
                .or_else(|| obj.get("l"))
                .and_then(parse_dec)?;
            let c = obj
                .get("close")
                .or_else(|| obj.get("c"))
                .and_then(parse_dec)?;
            Some((o, h, l, c))
        };

        let (Some((bo, bh, bl, bc)), Some((ao, ah, al, ac))) = (get_ohlc(b), get_ohlc(a)) else {
            all_had_separate_bid_ask = false;
            continue;
        };

        let vol = item
            .get("volume")
            .and_then(parse_dec)
            .unwrap_or(Decimal::ZERO);

        out.push(ParsedCandle {
            timestamp_utc: ts_utc,
            raw_time_str: raw_time.to_string(),
            bid_open: bo,
            bid_high: bh,
            bid_low: bl,
            bid_close: bc,
            ask_open: ao,
            ask_high: ah,
            ask_low: al,
            ask_close: ac,
            volume: vol,
        });
    }

    let sep = !out.is_empty() && all_had_separate_bid_ask;
    (out, sep)
}

fn compute_spread_stats(mut vals: Vec<f64>, unit: &str) -> SpreadStats {
    if vals.is_empty() {
        return SpreadStats {
            unit: unit.to_string(),
            sample_count: 0,
            min: 0.0,
            median: 0.0,
            p90: 0.0,
            p99: 0.0,
            max: 0.0,
        };
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = vals.len();
    let pct = |p: f64| -> f64 {
        let idx = ((p / 100.0) * ((n - 1) as f64)).round() as usize;
        vals[idx.min(n - 1)]
    };
    SpreadStats {
        unit: unit.to_string(),
        sample_count: n,
        min: vals[0],
        median: pct(50.0),
        p90: pct(90.0),
        p99: pct(99.0),
        max: vals[n - 1],
    }
}

fn is_weekend_or_major_holiday_gap(prev: DateTime<Utc>, curr: DateTime<Utc>) -> bool {
    let gap_sec = (curr - prev).num_seconds();
    // Standard FX weekend closure: Fri >= 19:00 UTC -> Sun >= 19:00 UTC or Mon <= 03:00 UTC
    if prev.weekday() == Weekday::Fri
        && prev.hour() >= 19
        && matches!(curr.weekday(), Weekday::Sun | Weekday::Mon)
        && gap_sec <= 60 * 3600
    {
        return true;
    }
    // D1 Friday -> Sunday/Monday
    if prev.weekday() == Weekday::Fri && matches!(curr.weekday(), Weekday::Sun | Weekday::Mon) {
        return true;
    }
    // Christmas (Dec 24-26) or New Year (Dec 31-Jan 2)
    let is_hol = |d: DateTime<Utc>| {
        (d.month() == 12 && d.day() >= 24 && d.day() <= 26)
            || (d.month() == 12 && d.day() == 31)
            || (d.month() == 1 && d.day() <= 2)
    };
    is_hol(prev) || is_hol(curr)
}

pub fn analyze_quality(
    instrument: &str,
    timeframe: &str,
    candles: &[ParsedCandle],
    bid_ask_separate: bool,
) -> QualitySummary {
    let pip = pip_size_for(instrument);
    let step_sec = timeframe_seconds(timeframe);

    let mut open_hours = BTreeMap::new();
    let mut tz_all_utc = true;
    let mut vol_nonzero = 0usize;
    let mut vol_zero = 0usize;
    let mut vol_min: Option<Decimal> = None;
    let mut vol_max: Option<Decimal> = None;

    let mut seen_ts = HashSet::new();
    let mut dup_ts = 0usize;
    let mut non_mono = 0usize;
    let mut ask_lt_bid = 0usize;
    let mut zero_neg = 0usize;
    let mut ohlc_inv = 0usize;
    let mut jump_50bps = 0usize;

    let mut weekday_gaps = Vec::new();
    let mut weekend_or_holiday_gaps = 0usize;

    let mut spreads_close = Vec::with_capacity(candles.len());
    let mut spreads_open = Vec::with_capacity(candles.len());

    let mut prev_ts: Option<DateTime<Utc>> = None;
    let mut prev_mid_close: Option<Decimal> = None;
    let two = Decimal::from(2);
    let bps_threshold = Decimal::new(50, 4); // 0.0050 = 50 bps

    for c in candles {
        if !(c.raw_time_str.ends_with('Z') || c.raw_time_str.ends_with("+00:00")) {
            tz_all_utc = false;
        }
        *open_hours.entry(c.timestamp_utc.hour()).or_insert(0) += 1;

        if c.volume > Decimal::ZERO {
            vol_nonzero += 1;
        } else {
            vol_zero += 1;
        }
        vol_min = Some(match vol_min {
            Some(m) => m.min(c.volume),
            None => c.volume,
        });
        vol_max = Some(match vol_max {
            Some(m) => m.max(c.volume),
            None => c.volume,
        });

        if !seen_ts.insert(c.timestamp_utc) {
            dup_ts += 1;
        }
        if let Some(pts) = prev_ts {
            if c.timestamp_utc <= pts {
                non_mono += 1;
            } else {
                let dt_sec = (c.timestamp_utc - pts).num_seconds();
                if dt_sec > step_sec {
                    if is_weekend_or_major_holiday_gap(pts, c.timestamp_utc) {
                        weekend_or_holiday_gaps += 1;
                    } else {
                        weekday_gaps.push(GapSample {
                            from_utc: pts.to_rfc3339(),
                            to_utc: c.timestamp_utc.to_rfc3339(),
                            gap_seconds: dt_sec,
                        });
                    }
                }
            }
        }
        prev_ts = Some(c.timestamp_utc);

        let prices = [
            c.bid_open,
            c.bid_high,
            c.bid_low,
            c.bid_close,
            c.ask_open,
            c.ask_high,
            c.ask_low,
            c.ask_close,
        ];
        if prices.iter().any(|p| *p <= Decimal::ZERO) {
            zero_neg += 1;
        }
        if c.ask_open < c.bid_open
            || c.ask_high < c.bid_high
            || c.ask_low < c.bid_low
            || c.ask_close < c.bid_close
        {
            ask_lt_bid += 1;
        }
        let bid_invalid = c.bid_high < c.bid_open.max(c.bid_close)
            || c.bid_low > c.bid_open.min(c.bid_close)
            || c.bid_high < c.bid_low;
        let ask_invalid = c.ask_high < c.ask_open.max(c.ask_close)
            || c.ask_low > c.ask_open.min(c.ask_close)
            || c.ask_high < c.ask_low;
        if bid_invalid || ask_invalid {
            ohlc_inv += 1;
        }

        let mid_c = (c.bid_close + c.ask_close) / two;
        if let Some(pm) = prev_mid_close {
            if pm > Decimal::ZERO && ((mid_c - pm).abs() / pm) > bps_threshold {
                jump_50bps += 1;
            }
        }
        prev_mid_close = Some(mid_c);

        if let Some(sc) = ((c.ask_close - c.bid_close) / pip).to_f64() {
            spreads_close.push(sc);
        }
        if let Some(so) = ((c.ask_open - c.bid_open) / pip).to_f64() {
            spreads_open.push(so);
        }
    }

    weekday_gaps.sort_by_key(|a| std::cmp::Reverse(a.gap_seconds));
    let max_weekday_gap_sec = weekday_gaps.first().map(|g| g.gap_seconds).unwrap_or(0);
    let weekday_gap_count = weekday_gaps.len();
    let top_weekday_gaps = weekday_gaps.into_iter().take(5).collect();

    QualitySummary {
        instrument: instrument.to_string(),
        timeframe: timeframe.to_string(),
        bar_count: candles.len(),
        earliest_utc: candles.first().map(|c| c.timestamp_utc.to_rfc3339()),
        latest_utc: candles.last().map(|c| c.timestamp_utc.to_rfc3339()),
        bid_ask_separate,
        timezone_all_utc: tz_all_utc,
        open_hours_utc_histogram: open_hours,
        volume_nonzero_count: vol_nonzero,
        volume_zero_count: vol_zero,
        volume_min: vol_min.map(|v| v.to_string()),
        volume_max: vol_max.map(|v| v.to_string()),
        duplicate_timestamps: dup_ts,
        non_monotonic_timestamps: non_mono,
        ask_lt_bid_count: ask_lt_bid,
        zero_or_negative_price_count: zero_neg,
        ohlc_invalid_count: ohlc_inv,
        jump_gt_50bps_count: jump_50bps,
        weekday_gap_count,
        weekend_or_holiday_gap_count: weekend_or_holiday_gaps,
        max_weekday_gap_sec,
        top_weekday_gaps,
        spread_close: compute_spread_stats(spreads_close, "pip"),
        spread_open: compute_spread_stats(spreads_open, "pip"),
    }
}

pub fn hash_candle(c: &ParsedCandle) -> String {
    let canonical = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        c.timestamp_utc.to_rfc3339(),
        c.bid_open.normalize(),
        c.bid_high.normalize(),
        c.bid_low.normalize(),
        c.bid_close.normalize(),
        c.ask_open.normalize(),
        c.ask_high.normalize(),
        c.ask_low.normalize(),
        c.ask_close.normalize(),
        c.volume.normalize()
    );
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

pub fn build_revision_snapshot(
    instrument: &str,
    timeframe: &str,
    from_utc: &str,
    to_utc: &str,
    candles: &[ParsedCandle],
) -> RevisionSnapshot {
    let mut hashes = BTreeMap::new();
    for c in candles {
        hashes.insert(c.timestamp_utc.to_rfc3339(), hash_candle(c));
    }
    RevisionSnapshot {
        captured_at_utc: Utc::now().to_rfc3339(),
        instrument: instrument.to_string(),
        timeframe: timeframe.to_string(),
        from_utc: from_utc.to_string(),
        to_utc: to_utc.to_string(),
        bar_count: hashes.len(),
        bar_hashes: hashes,
    }
}

pub fn diff_revisions(run1: &RevisionSnapshot, run2: &RevisionSnapshot) -> RevisionDiffReport {
    let t1 = DateTime::parse_from_rfc3339(&run1.captured_at_utc)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());
    let t2 = DateTime::parse_from_rfc3339(&run2.captured_at_utc)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());

    let mut common = 0usize;
    let mut unchanged = 0usize;
    let mut modified = Vec::new();
    let mut removed = 0usize;
    let mut added = 0usize;

    for (ts, h1) in &run1.bar_hashes {
        match run2.bar_hashes.get(ts) {
            Some(h2) => {
                common += 1;
                if h1 == h2 {
                    unchanged += 1;
                } else {
                    modified.push(ts.clone());
                }
            }
            None => removed += 1,
        }
    }
    for ts in run2.bar_hashes.keys() {
        if !run1.bar_hashes.contains_key(ts) {
            added += 1;
        }
    }

    RevisionDiffReport {
        instrument: run1.instrument.clone(),
        timeframe: run1.timeframe.clone(),
        run1_captured_at_utc: run1.captured_at_utc.clone(),
        run2_captured_at_utc: run2.captured_at_utc.clone(),
        elapsed_seconds: (t2 - t1).num_seconds(),
        run1_bar_count: run1.bar_count,
        run2_bar_count: run2.bar_count,
        common_bars: common,
        unchanged_bars: unchanged,
        modified_bars: modified.len(),
        added_bars: added,
        removed_bars: removed,
        sample_modified_timestamps: modified.into_iter().take(10).collect(),
    }
}

pub fn compare_with_dukascopy(
    duka_json: &serde_json::Value,
    exness_h1_by_symbol: &HashMap<String, Vec<ParsedCandle>>,
) -> Vec<DukascopyComparisonRow> {
    let mut rows = Vec::new();
    let Some(summaries) = duka_json.get("summaries").and_then(|v| v.as_array()) else {
        return rows;
    };

    for s in summaries {
        let Some(sym) = s.get("symbol").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(period) = s.get("period").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(ex_bars) = exness_h1_by_symbol.get(sym) else {
            continue;
        };

        let pip = pip_size_for(sym);
        let pip_f = pip.to_f64().unwrap_or(0.0001);

        let mut duka_hours = HashSet::new();
        let mut all_week_hours = HashSet::new();
        if let Some(files) = s.get("files").and_then(|v| v.as_array()) {
            for f in files {
                if let Some(h) = f.get("hour_utc").and_then(|v| v.as_str()) {
                    if let Ok(dt) = DateTime::parse_from_rfc3339(h) {
                        let utc = dt.with_timezone(&Utc);
                        all_week_hours.insert(utc);
                        let status = f.get("http_status").and_then(|v| v.as_i64()).unwrap_or(0);
                        let ticks = f.get("tick_count").and_then(|v| v.as_i64()).unwrap_or(0);
                        if status == 200 && ticks > 0 {
                            duka_hours.insert(utc);
                        }
                    }
                }
            }
        }

        let mut ex_in_week = 0usize;
        let mut overlap_close = Vec::new();
        let mut overlap_open = Vec::new();
        let mut ex_by_hour: HashMap<DateTime<Utc>, &ParsedCandle> = HashMap::new();

        for b in ex_bars {
            if all_week_hours.contains(&b.timestamp_utc) {
                ex_in_week += 1;
                ex_by_hour.insert(b.timestamp_utc, b);
            }
            if duka_hours.contains(&b.timestamp_utc) {
                if let Some(sc) = ((b.ask_close - b.bid_close) / pip).to_f64() {
                    overlap_close.push(sc);
                }
                if let Some(so) = ((b.ask_open - b.bid_open) / pip).to_f64() {
                    overlap_open.push(so);
                }
            }
        }

        let sp = s.get("spread");
        let duka_spread = SpreadStats {
            unit: "pip".to_string(),
            sample_count: duka_hours.len(),
            min: 0.0,
            median: sp
                .and_then(|v| v.get("median"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            p90: sp
                .and_then(|v| v.get("p90"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            p99: sp
                .and_then(|v| v.get("p99"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            max: sp
                .and_then(|v| v.get("max"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
        };

        let mut example_hour = None;
        let mut ex_duka_sp = None;
        let mut ex_exn_sp = None;
        let mut ex_mid_diff = None;

        if let Some(bar) = s
            .get("h1_aggregation")
            .and_then(|h| h.get("example_reconciled_bar"))
        {
            if let Some(hstr) = bar.get("hour_utc").and_then(|v| v.as_str()) {
                example_hour = Some(hstr.to_string());
                let d_bc = bar
                    .get("bid")
                    .and_then(|a| a.as_array())
                    .and_then(|a| a.get(3))
                    .and_then(|v| v.as_f64());
                let d_ac = bar
                    .get("ask")
                    .and_then(|a| a.as_array())
                    .and_then(|a| a.get(3))
                    .and_then(|v| v.as_f64());
                if let (Some(bc), Some(ac)) = (d_bc, d_ac) {
                    ex_duka_sp = Some((ac - bc) / pip_f);
                    if let Ok(dt) = DateTime::parse_from_rfc3339(hstr) {
                        if let Some(eb) = ex_by_hour.get(&dt.with_timezone(&Utc)) {
                            let e_sp = ((eb.ask_close - eb.bid_close) / pip).to_f64();
                            ex_exn_sp = e_sp;
                            let d_mid = (bc + ac) / 2.0;
                            let e_mid = ((eb.bid_close + eb.ask_close) / Decimal::from(2))
                                .to_f64()
                                .unwrap_or(0.0);
                            ex_mid_diff = Some((e_mid - d_mid).abs() / pip_f);
                        }
                    }
                }
            }
        }

        rows.push(DukascopyComparisonRow {
            instrument: sym.to_string(),
            period: period.to_string(),
            dukascopy_nonempty_hours: duka_hours.len(),
            exness_h1_bars_in_week: ex_in_week,
            overlapping_hours: overlap_close.len(),
            dukascopy_tick_spread_pips: duka_spread,
            exness_h1_close_spread_overlap_pips: compute_spread_stats(overlap_close, "pip"),
            exness_h1_open_spread_overlap_pips: compute_spread_stats(overlap_open, "pip"),
            example_hour_utc: example_hour,
            example_dukascopy_close_spread_pips: ex_duka_sp,
            example_exness_close_spread_pips: ex_exn_sp,
            example_mid_close_diff_pips: ex_mid_diff,
        });
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_anomalies_and_computes_spread() {
        let resp = json!({
            "candles": [
                {
                    "time": "2026-12-07T00:00:00Z",
                    "bid": {"open": 1.10000, "high": 1.10100, "low": 1.09900, "close": 1.10050},
                    "ask": {"open": 1.10010, "high": 1.10110, "low": 1.09910, "close": 1.10060},
                    "volume": 120
                },
                {
                    "time": "2026-12-07T01:00:00Z",
                    "bid": {"open": 1.10050, "high": 1.10200, "low": 1.10000, "close": 1.10150},
                    "ask": {"open": 1.10040, "high": 1.10210, "low": 1.10010, "close": 1.10160},
                    "volume": 80
                }
            ]
        });
        let (bars, sep) = parse_exness_candles(&resp);
        assert!(sep);
        assert_eq!(bars.len(), 2);
        let q = analyze_quality("EURUSD", "H1", &bars, sep);
        assert_eq!(q.ask_lt_bid_count, 1); // bar 2 ask_open < bid_open
        assert_eq!(q.duplicate_timestamps, 0);
        assert_eq!(q.non_monotonic_timestamps, 0);
        assert!((q.spread_close.median - 1.0).abs() < 1e-6);
    }

    #[test]
    fn revision_diff_catches_single_bar_change() {
        let resp1 = json!({
            "candles": [{
                "time": "2026-12-07T00:00:00Z",
                "bid": {"open": 1.10000, "high": 1.10100, "low": 1.09900, "close": 1.10050},
                "ask": {"open": 1.10010, "high": 1.10110, "low": 1.09910, "close": 1.10060},
                "volume": 120
            }]
        });
        let resp2 = json!({
            "candles": [{
                "time": "2026-12-07T00:00:00Z",
                "bid": {"open": 1.10000, "high": 1.10100, "low": 1.09900, "close": 1.10051},
                "ask": {"open": 1.10010, "high": 1.10110, "low": 1.09910, "close": 1.10060},
                "volume": 120
            }]
        });
        let (b1, _) = parse_exness_candles(&resp1);
        let (b2, _) = parse_exness_candles(&resp2);
        let s1 = build_revision_snapshot("EURUSD", "H1", "a", "b", &b1);
        let s2 = build_revision_snapshot("EURUSD", "H1", "a", "b", &b2);
        let d = diff_revisions(&s1, &s2);
        assert_eq!(d.modified_bars, 1);
        assert_eq!(d.unchanged_bars, 0);
    }
}
