//! Binance Spot kline parsing (A-07, P0A-03).
//!
//! Pure synchronous parsing into exact [`Decimal`] values; no network and no Tokio here.
//! Official column order (REST `/api/v3/klines` and `data.binance.vision` CSV):
//! `[0] open_time, [1] open, [2] high, [3] low, [4] close, [5] volume,
//!  [6] close_time, [7] quote_volume, [8] trade_count`.
//!
//! Timestamp units are NOT guessed from magnitude (P0A-02-F3 / K-9 decision 3):
//! REST klines are always milliseconds per Binance docs, while spot archives on
//! `data.binance.vision` switched to microseconds on 2025-01-01. The unit for an
//! archive file is selected from the archive period date via
//! [`archive_timestamp_unit_for_date`].

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Official date when `data.binance.vision` spot kline archives switched from
/// millisecond to microsecond timestamps (P0A-02-F3).
pub const ARCHIVE_MICROSECOND_SWITCH_DATE: (i32, u32, u32) = (2025, 1, 1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimestampUnit {
    Milliseconds,
    Microseconds,
}

/// Returns the archive timestamp unit for an archive period starting at `period_start`.
/// Before 2025-01-01: milliseconds; from 2025-01-01 inclusive: microseconds.
pub fn archive_timestamp_unit_for_date(period_start: NaiveDate) -> TimestampUnit {
    let (y, m, d) = ARCHIVE_MICROSECOND_SWITCH_DATE;
    let switch = NaiveDate::from_ymd_opt(y, m, d).expect("valid archive switch date");
    if period_start >= switch {
        TimestampUnit::Microseconds
    } else {
        TimestampUnit::Milliseconds
    }
}

/// Normalizes a raw timestamp to milliseconds using the explicitly known unit.
pub fn normalize_timestamp_to_ms(raw_ts: i64, unit: TimestampUnit) -> i64 {
    match unit {
        TimestampUnit::Milliseconds => raw_ts,
        TimestampUnit::Microseconds => raw_ts / 1_000,
    }
}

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

fn parse_dec(label: &str, raw: &str) -> Result<Decimal, String> {
    Decimal::from_str(raw.trim()).map_err(|e| format!("invalid decimal for {label} '{raw}': {e}"))
}

fn parse_raw_i64(label: &str, raw: &str) -> Result<i64, String> {
    raw.trim()
        .parse::<i64>()
        .map_err(|e| format!("invalid integer for {label} '{raw}': {e}"))
}

/// Parses one element from Binance Spot `GET /api/v3/klines` JSON array.
/// REST timestamps are always milliseconds per official Binance documentation.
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
        open_time_ms,
        open,
        high,
        low,
        close,
        volume,
        close_time_ms,
        quote_volume,
        trade_count,
    })
}

/// Parses one CSV line from a `data.binance.vision` Spot klines archive using the
/// explicit timestamp unit for that archive period.
pub fn parse_archive_kline_csv_line(line: &str, unit: TimestampUnit) -> Result<KlineBar, String> {
    let cols: Vec<&str> = line.trim().split(',').collect();
    if cols.len() < 9 {
        return Err(format!(
            "archive CSV line has {} columns, expected >= 9",
            cols.len()
        ));
    }
    let raw_open_time = parse_raw_i64("open_time", cols[0])?;
    let open = parse_dec("open", cols[1])?;
    let high = parse_dec("high", cols[2])?;
    let low = parse_dec("low", cols[3])?;
    let close = parse_dec("close", cols[4])?;
    let volume = parse_dec("volume", cols[5])?;
    let raw_close_time = parse_raw_i64("close_time", cols[6])?;
    let quote_volume = parse_dec("quote_volume", cols[7])?;
    let trade_count = cols[8]
        .trim()
        .parse::<u64>()
        .map_err(|e| format!("archive col[8] trade_count invalid: {e}"))?;

    Ok(KlineBar {
        open_time_ms: normalize_timestamp_to_ms(raw_open_time, unit),
        open,
        high,
        low,
        close,
        volume,
        close_time_ms: normalize_timestamp_to_ms(raw_close_time, unit),
        quote_volume,
        trade_count,
    })
}

/// True when OHLC invariants hold with strictly positive prices.
pub fn is_kline_ohlc_valid(bar: &KlineBar) -> bool {
    if bar.open <= Decimal::ZERO
        || bar.high <= Decimal::ZERO
        || bar.low <= Decimal::ZERO
        || bar.close <= Decimal::ZERO
    {
        return false;
    }
    let max_oc = bar.open.max(bar.close);
    let min_oc = bar.open.min(bar.close);
    bar.high >= max_oc && bar.low <= min_oc && bar.low <= bar.high
}

/// True when the kline is complete (closed) at `now_ms`: `close_time < now`.
/// A bar whose `close_time` is at or after `now` is still running and must not be stored.
pub fn is_kline_closed(bar: &KlineBar, now_ms: i64) -> bool {
    bar.close_time_ms > 0 && bar.close_time_ms < now_ms
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn rest_and_archive_parsers_match_official_column_order() {
        // Official REST array: open_time, open, high, low, close, volume, close_time,
        // quote_volume, trade_count. Swapping open/close (M1) must fail this test.
        let row = json!([
            1514764800000_i64,
            "100.10",
            "105.20",
            "99.30",
            "104.40",
            "1234.5",
            1514768399999_i64,
            "128000.25",
            42
        ]);
        let rest = parse_rest_kline_array(&row).unwrap();
        assert_eq!(rest.open, dec!(100.10));
        assert_eq!(rest.high, dec!(105.20));
        assert_eq!(rest.low, dec!(99.30));
        assert_eq!(rest.close, dec!(104.40));
        assert_eq!(rest.volume, dec!(1234.5));
        assert_eq!(rest.quote_volume, dec!(128000.25));
        assert_eq!(rest.trade_count, 42);
        assert_eq!(rest.open_time_ms, 1_514_764_800_000);
        assert_eq!(rest.close_time_ms, 1_514_768_399_999);

        let csv = "1514764800000,100.10,105.20,99.30,104.40,1234.5,1514768399999,128000.25,42";
        let archive = parse_archive_kline_csv_line(csv, TimestampUnit::Milliseconds).unwrap();
        assert_eq!(archive, rest);
    }

    #[test]
    fn archive_timestamp_unit_is_date_based_2024_vs_2025() {
        // 2024 archive: milliseconds. 2025 archive: microseconds (P0A-02-F3).
        // Treating 2025 microseconds as milliseconds (M2) must fail this test.
        let unit_2024 = archive_timestamp_unit_for_date(date(2024, 12, 31));
        let unit_2025 = archive_timestamp_unit_for_date(date(2025, 1, 1));
        assert_eq!(unit_2024, TimestampUnit::Milliseconds);
        assert_eq!(unit_2025, TimestampUnit::Microseconds);

        let csv_2024 =
            "1735603200000,90000.00,91000.00,89000.00,90500.00,10.5,1735606799999,950000.0,100";
        let bar_2024 = parse_archive_kline_csv_line(csv_2024, unit_2024).unwrap();
        assert_eq!(bar_2024.open_time_ms, 1_735_603_200_000);
        assert_eq!(bar_2024.close_time_ms, 1_735_606_799_999);

        let csv_2025 = "1735689600000000,91000.00,92000.00,90000.00,91500.00,11.5,1735693199999000,1050000.0,120";
        let bar_2025 = parse_archive_kline_csv_line(csv_2025, unit_2025).unwrap();
        assert_eq!(bar_2025.open_time_ms, 1_735_689_600_000);
        assert_eq!(bar_2025.close_time_ms, 1_735_693_199_999);

        // Explicit unit normalization: a microsecond value must not stay 1.7e15 ms.
        assert_eq!(
            normalize_timestamp_to_ms(1_735_689_600_000_000, TimestampUnit::Microseconds),
            1_735_689_600_000
        );
        assert_eq!(
            normalize_timestamp_to_ms(1_735_689_600_000, TimestampUnit::Milliseconds),
            1_735_689_600_000
        );
    }

    #[test]
    fn running_bar_is_not_closed_and_invalid_ohlc_is_detected() {
        let csv = "1735689600000,100,105,99,104,10,1735693199999,1000,5";
        let bar = parse_archive_kline_csv_line(csv, TimestampUnit::Milliseconds).unwrap();
        assert!(!is_kline_closed(&bar, bar.close_time_ms));
        assert!(!is_kline_closed(&bar, bar.close_time_ms - 1));
        assert!(is_kline_closed(&bar, bar.close_time_ms + 1));
        assert!(is_kline_ohlc_valid(&bar));

        let bad = KlineBar {
            high: dec!(90),
            ..bar.clone()
        };
        assert!(!is_kline_ohlc_valid(&bad));
    }
}
