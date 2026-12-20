use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Normalized Spot kline bar (UTC milliseconds, exact Decimal prices/volumes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KlineBar {
    pub open_time_ms: i64,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    pub volume: Decimal,
    pub close_time_ms: i64,
    pub quote_volume: Decimal,
    pub trade_count: u64,
}

/// Real-time Spot `bookTicker` quote event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookTickerEvent {
    pub symbol: String,
    pub update_id: u64,
    pub bid: Decimal,
    pub bid_qty: Decimal,
    pub ask: Decimal,
    pub ask_qty: Decimal,
    pub receive_ts_us: i64,
}

/// Data quality summary over a series of klines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KlineQualitySummary {
    pub total_bars: usize,
    pub duplicate_timestamps: usize,
    pub non_monotonic_timestamps: usize,
    pub missing_bars: usize,
    pub invalid_ohlc: usize,
    pub non_positive_prices: usize,
}

fn parse_dec(label: &str, raw: &str) -> Result<Decimal, String> {
    Decimal::from_str(raw.trim()).map_err(|e| format!("invalid decimal for {label} '{raw}': {e}"))
}

fn normalize_ts_to_ms(raw_ts: i64) -> i64 {
    // Binance data.binance.vision switched 2025+ spot archives to microseconds (>= 1e15).
    if raw_ts >= 1_000_000_000_000_000 {
        raw_ts / 1_000
    } else {
        raw_ts
    }
}

/// Parses one element from Binance Spot `GET /api/v3/klines` JSON array.
/// Official schema:
/// `[0] open_time, [1] open, [2] high, [3] low, [4] close, [5] volume,
///  [6] close_time, [7] quote_asset_volume, [8] number_of_trades, ...`
pub fn parse_rest_kline_array(val: &serde_json::Value) -> Result<KlineBar, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| "kline row is not a JSON array".to_string())?;
    if arr.len() < 9 {
        return Err(format!("kline row has {} fields, expected >= 9", arr.len()));
    }
    let open_time_ms = arr[0]
        .as_i64()
        .ok_or_else(|| "kline[0] open_time is not i64".to_string())?;
    let open = parse_dec(
        "open",
        arr[1]
            .as_str()
            .ok_or_else(|| "kline[1] open not str".to_string())?,
    )?;
    let high = parse_dec(
        "high",
        arr[2]
            .as_str()
            .ok_or_else(|| "kline[2] high not str".to_string())?,
    )?;
    let low = parse_dec(
        "low",
        arr[3]
            .as_str()
            .ok_or_else(|| "kline[3] low not str".to_string())?,
    )?;
    let close = parse_dec(
        "close",
        arr[4]
            .as_str()
            .ok_or_else(|| "kline[4] close not str".to_string())?,
    )?;
    let volume = parse_dec(
        "volume",
        arr[5]
            .as_str()
            .ok_or_else(|| "kline[5] volume not str".to_string())?,
    )?;
    let close_time_ms = arr[6]
        .as_i64()
        .ok_or_else(|| "kline[6] close_time is not i64".to_string())?;
    let quote_volume = parse_dec(
        "quote_volume",
        arr[7]
            .as_str()
            .ok_or_else(|| "kline[7] quote_volume not str".to_string())?,
    )?;
    let trade_count = arr[8]
        .as_u64()
        .ok_or_else(|| "kline[8] trade_count is not u64".to_string())?;

    Ok(KlineBar {
        open_time_ms: normalize_ts_to_ms(open_time_ms),
        open,
        high,
        low,
        close,
        volume,
        close_time_ms: normalize_ts_to_ms(close_time_ms),
        quote_volume,
        trade_count,
    })
}

/// Parses one CSV line from `data.binance.vision` Spot klines archive.
pub fn parse_archive_kline_csv_line(line: &str) -> Result<KlineBar, String> {
    let cols: Vec<&str> = line.trim().split(',').collect();
    if cols.len() < 9 {
        return Err(format!(
            "archive CSV line has {} columns, expected >= 9",
            cols.len()
        ));
    }
    let open_time_ms = cols[0]
        .trim()
        .parse::<i64>()
        .map_err(|e| format!("archive col[0] open_time invalid: {e}"))?;
    let open = parse_dec("open", cols[1])?;
    let high = parse_dec("high", cols[2])?;
    let low = parse_dec("low", cols[3])?;
    let close = parse_dec("close", cols[4])?;
    let volume = parse_dec("volume", cols[5])?;
    let close_time_ms = cols[6]
        .trim()
        .parse::<i64>()
        .map_err(|e| format!("archive col[6] close_time invalid: {e}"))?;
    let quote_volume = parse_dec("quote_volume", cols[7])?;
    let trade_count = cols[8]
        .trim()
        .parse::<u64>()
        .map_err(|e| format!("archive col[8] trade_count invalid: {e}"))?;

    Ok(KlineBar {
        open_time_ms: normalize_ts_to_ms(open_time_ms),
        open,
        high,
        low,
        close,
        volume,
        close_time_ms: normalize_ts_to_ms(close_time_ms),
        quote_volume,
        trade_count,
    })
}

/// Validates a `bookTicker` event fail-closed (`bid > 0`, `ask > 0`, `ask >= bid`).
pub fn validate_book_ticker(ev: &BookTickerEvent) -> Result<(), &'static str> {
    if ev.bid <= Decimal::ZERO || ev.ask <= Decimal::ZERO {
        return Err("non_positive_price");
    }
    if ev.ask < ev.bid {
        return Err("crossed_book_ask_lt_bid");
    }
    Ok(())
}

/// Evaluates quality metrics on an ordered kline series.
pub fn check_klines_quality(bars: &[KlineBar], expected_step_ms: i64) -> KlineQualitySummary {
    let mut summary = KlineQualitySummary {
        total_bars: bars.len(),
        ..Default::default()
    };
    let mut prev_open: Option<i64> = None;
    for b in bars {
        if b.open <= Decimal::ZERO
            || b.high <= Decimal::ZERO
            || b.low <= Decimal::ZERO
            || b.close <= Decimal::ZERO
        {
            summary.non_positive_prices += 1;
        }
        let max_oc = b.open.max(b.close);
        let min_oc = b.open.min(b.close);
        if b.high < max_oc || b.low > min_oc || b.low > b.high {
            summary.invalid_ohlc += 1;
        }
        if let Some(prev) = prev_open {
            if b.open_time_ms == prev {
                summary.duplicate_timestamps += 1;
            } else if b.open_time_ms < prev {
                summary.non_monotonic_timestamps += 1;
            } else if expected_step_ms > 0 {
                let delta = b.open_time_ms - prev;
                if delta > expected_step_ms && delta % expected_step_ms == 0 {
                    summary.missing_bars += ((delta / expected_step_ms) - 1) as usize;
                } else if delta > expected_step_ms {
                    summary.missing_bars += 1;
                }
            }
        }
        prev_open = Some(b.open_time_ms);
    }
    summary
}

/// Canonical SHA-256 digest over OHLCV + open/close timestamps for exact comparison & revision checks.
pub fn canonical_klines_sha256(bars: &[KlineBar]) -> String {
    let mut hasher = Sha256::new();
    for b in bars {
        let line = format!(
            "{}|{}|{}|{}|{}|{}|{}\n",
            b.open_time_ms,
            b.open.normalize(),
            b.high.normalize(),
            b.low.normalize(),
            b.close.normalize(),
            b.volume.normalize(),
            b.close_time_ms
        );
        hasher.update(line.as_bytes());
    }
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_and_archive_kline_parsers_match_official_column_order() {
        // Official Binance Spot /api/v3/klines row shape: open != close to catch M1 swap!
        let rest_json: serde_json::Value = serde_json::json!([
            1730419200000_i64,
            "70292.01000000",
            "71632.89000000",
            "68830.00000000",
            "69482.22000000",
            "41234.56700000",
            1730505599999_i64,
            "2890123456.78000000",
            1234567_u64,
            "20000.00000000",
            "1400000000.00000000",
            "0"
        ]);
        let csv_line = "1730419200000,70292.01000000,71632.89000000,68830.00000000,69482.22000000,41234.56700000,1730505599999,2890123456.78000000,1234567,20000.00000000,1400000000.00000000,0";

        let r = parse_rest_kline_array(&rest_json).unwrap();
        let a = parse_archive_kline_csv_line(csv_line).unwrap();
        assert_eq!(r, a);
        assert_eq!(r.open, Decimal::from_str("70292.01").unwrap());
        assert_eq!(r.high, Decimal::from_str("71632.89").unwrap());
        assert_eq!(r.low, Decimal::from_str("68830.00").unwrap());
        assert_eq!(r.close, Decimal::from_str("69482.22").unwrap());
        assert_ne!(r.open, r.close);
        assert_eq!(
            canonical_klines_sha256(std::slice::from_ref(&r)),
            canonical_klines_sha256(&[a])
        );
    }

    #[test]
    fn quality_checker_detects_crossed_book_and_ohlc_and_gaps() {
        // Crossed book (ask < bid) must be rejected (catches M3).
        let crossed = BookTickerEvent {
            symbol: "BTCUSDT".to_string(),
            update_id: 1,
            bid: Decimal::from_str("100.50").unwrap(),
            bid_qty: Decimal::from_str("1.0").unwrap(),
            ask: Decimal::from_str("100.40").unwrap(),
            ask_qty: Decimal::from_str("1.0").unwrap(),
            receive_ts_us: 1_000,
        };
        assert_eq!(
            validate_book_ticker(&crossed),
            Err("crossed_book_ask_lt_bid")
        );

        let valid = BookTickerEvent {
            ask: Decimal::from_str("100.60").unwrap(),
            ..crossed
        };
        assert!(validate_book_ticker(&valid).is_ok());

        // Gap + invalid OHLC detection on klines
        let b1 = KlineBar {
            open_time_ms: 0,
            open: Decimal::from(100),
            high: Decimal::from(110),
            low: Decimal::from(90),
            close: Decimal::from(105),
            volume: Decimal::from(10),
            close_time_ms: 3_599_999,
            quote_volume: Decimal::from(1000),
            trade_count: 5,
        };
        let b2 = KlineBar {
            open_time_ms: 7_200_000, // 1 missing 1h bar
            open: Decimal::from(105),
            high: Decimal::from(100), // invalid: high < open
            low: Decimal::from(95),
            close: Decimal::from(98),
            volume: Decimal::from(10),
            close_time_ms: 10_799_999,
            quote_volume: Decimal::from(1000),
            trade_count: 5,
        };
        let q = check_klines_quality(&[b1, b2], 3_600_000);
        assert_eq!(q.missing_bars, 1);
        assert_eq!(q.invalid_ohlc, 1);
        assert_eq!(q.duplicate_timestamps, 0);
    }
}
