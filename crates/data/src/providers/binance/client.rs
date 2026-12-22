//! Read-only blocking HTTP client for Binance Spot public data (A-07, P0A-03, K-9).
//!
//! - No API keys, no private/account/order endpoints; only public GET endpoints:
//!   `GET /api/v3/exchangeInfo`, `GET /api/v3/klines`, and `data.binance.vision`
//!   archive `.zip` + `.CHECKSUM`.
//! - Archive `.zip` bytes are verified against `.CHECKSUM` (SHA-256) before unzip/use;
//!   checksum mismatch fails closed and the file is never parsed.
//! - REST weight quota is loaded from `exchangeInfo.rateLimits` (`REQUEST_WEIGHT`/`MINUTE`)
//!   and enforced with headroom `<= 0.75` via [`BlockingWeightRateLimiter`].
//! - Transport/body-read errors and HTTP 5xx/429 are retried with bounded backoff (F-45
//!   pattern); HTTP 418 is treated like 429 (rate-limit ban warning).

use std::io::Cursor;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use reqwest::blocking::Client as BlockingHttpClient;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT as HDR_USER_AGENT};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::providers::binance::limiter::{BlockingWeightRateLimiter, DEFAULT_HEADROOM};
use crate::providers::binance::parser::{
    archive_timestamp_unit_for_date, parse_archive_kline_csv_line, parse_rest_kline_array, KlineBar,
};

pub const BINANCE_REST_BASE: &str = "https://api.binance.com";
pub const BINANCE_ARCHIVE_BASE: &str = "https://data.binance.vision";
pub const BINANCE_USER_AGENT: &str = "AIGES-A07-binance/0.1";
/// Weight of `GET /api/v3/klines` per Binance Spot docs (P0A-02 fact).
pub const REST_KLINES_WEIGHT: u32 = 2;
/// Weight of `GET /api/v3/exchangeInfo`.
pub const EXCHANGE_INFO_WEIGHT: u32 = 20;
const MAX_ATTEMPTS: u32 = 4;

#[derive(Debug, Error)]
pub enum BinanceClientError {
    #[error("HTTP transport error: {0}")]
    Http(String),
    #[error("HTTP {status} on {url}: {message}")]
    Api {
        status: u16,
        url: String,
        message: String,
    },
    #[error("archive checksum mismatch for {url}: expected {expected}, actual {actual}")]
    ChecksumMismatch {
        url: String,
        expected: String,
        actual: String,
    },
    #[error("invalid archive .CHECKSUM format for {url}: {detail}")]
    InvalidChecksumFormat { url: String, detail: String },
    #[error("archive unzip/read error for {url}: {detail}")]
    ArchiveRead { url: String, detail: String },
    #[error("parse error for {url}: {detail}")]
    Parse { url: String, detail: String },
    #[error("invalid request: {0}")]
    InvalidRequest(String),
}

impl BinanceClientError {
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Api { status: 404, .. })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BinanceRetryStats {
    pub transport_retries: u64,
    pub body_read_retries: u64,
    pub http_5xx_retries: u64,
    pub rate_limit_retries: u64,
}

#[derive(Debug, Default)]
struct AtomicRetryStats {
    transport_retries: AtomicU64,
    body_read_retries: AtomicU64,
    http_5xx_retries: AtomicU64,
    rate_limit_retries: AtomicU64,
}

impl AtomicRetryStats {
    fn snapshot(&self) -> BinanceRetryStats {
        BinanceRetryStats {
            transport_retries: self.transport_retries.load(Ordering::Relaxed),
            body_read_retries: self.body_read_retries.load(Ordering::Relaxed),
            http_5xx_retries: self.http_5xx_retries.load(Ordering::Relaxed),
            rate_limit_retries: self.rate_limit_retries.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinanceSourceKind {
    MonthlyArchive,
    DailyArchive,
    RestKlines,
}

impl BinanceSourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MonthlyArchive => "archive_monthly",
            Self::DailyArchive => "archive_daily",
            Self::RestKlines => "rest_klines",
        }
    }
}

/// One raw kline page (archive zip or REST JSON) plus parsed bars.
#[derive(Debug, Clone)]
pub struct BinanceKlinePage {
    /// Exact URL/locator of the raw source (without query secrets; public endpoints only).
    pub source_locator: String,
    pub source_kind: BinanceSourceKind,
    /// Raw bytes used as immutable artifact: archive `.zip` bytes or REST JSON body.
    pub raw_bytes: Vec<u8>,
    pub bars: Vec<KlineBar>,
    pub requests_made: u64,
    pub rate_limit_429_count: u64,
}

/// Read-only kline source abstraction so the backfill job can be tested fully offline.
pub trait BinanceKlineSource {
    fn fetch_klines_page(
        &self,
        symbol: &str,
        interval: &str,
        start_time_ms: i64,
        limit: u32,
    ) -> Result<BinanceKlinePage, BinanceClientError>;

    fn retry_stats(&self) -> BinanceRetryStats {
        BinanceRetryStats::default()
    }

    /// Total HTTP 429/418 responses observed by this source (0 expected for public reads).
    fn rate_limit_429_count(&self) -> u64 {
        0
    }
}

fn parse_checksum_text(body: &str) -> Option<String> {
    let token = body.split_whitespace().next()?.to_ascii_lowercase();
    if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(token)
    } else {
        None
    }
}

/// Verifies the `.CHECKSUM` body against the downloaded archive bytes (SHA-256).
/// Mismatch or unparsable checksum fails closed before any archive content is used.
fn verify_archive_checksum(
    checksum_text: &str,
    zip_bytes: &[u8],
    url: &str,
) -> Result<(), BinanceClientError> {
    let checksum_url = format!("{url}.CHECKSUM");
    let expected = parse_checksum_text(checksum_text).ok_or_else(|| {
        BinanceClientError::InvalidChecksumFormat {
            url: checksum_url,
            detail: format!(
                "expected 64-hex SHA-256 token, got '{}'",
                checksum_text.chars().take(80).collect::<String>()
            ),
        }
    })?;
    let actual = hex::encode(Sha256::digest(zip_bytes));
    if actual != expected {
        return Err(BinanceClientError::ChecksumMismatch {
            url: url.to_string(),
            expected,
            actual,
        });
    }
    Ok(())
}

fn archive_urls(symbol: &str, interval: &str, year: i32, month: u32, day: Option<u32>) -> String {
    let sym = symbol.trim().to_ascii_uppercase();
    let tf = interval.trim().to_ascii_lowercase();
    match day {
        Some(d) => format!(
            "{BINANCE_ARCHIVE_BASE}/data/spot/daily/klines/{sym}/{tf}/{sym}-{tf}-{year:04}-{month:02}-{d:02}.zip"
        ),
        None => format!(
            "{BINANCE_ARCHIVE_BASE}/data/spot/monthly/klines/{sym}/{tf}/{sym}-{tf}-{year:04}-{month:02}.zip"
        ),
    }
}

fn unzip_csv_lines(zip_bytes: &[u8], url: &str) -> Result<Vec<String>, BinanceClientError> {
    let reader = Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| BinanceClientError::ArchiveRead {
            url: url.to_string(),
            detail: e.to_string(),
        })?;
    let mut csv_file = archive
        .by_index(0)
        .map_err(|e| BinanceClientError::ArchiveRead {
            url: url.to_string(),
            detail: e.to_string(),
        })?;
    let mut csv_text = String::new();
    csv_file
        .read_to_string(&mut csv_text)
        .map_err(|e| BinanceClientError::ArchiveRead {
            url: url.to_string(),
            detail: e.to_string(),
        })?;
    Ok(csv_text
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect())
}

fn parse_archive_bars(
    zip_bytes: &[u8],
    url: &str,
    period_start: NaiveDate,
    start_time_ms: i64,
    limit: u32,
) -> Result<Vec<KlineBar>, BinanceClientError> {
    let unit = archive_timestamp_unit_for_date(period_start);
    let lines = unzip_csv_lines(zip_bytes, url)?;
    let mut bars = Vec::new();
    for line in lines {
        let bar =
            parse_archive_kline_csv_line(&line, unit).map_err(|e| BinanceClientError::Parse {
                url: url.to_string(),
                detail: e,
            })?;
        if bar.open_time_ms >= start_time_ms {
            bars.push(bar);
        }
    }
    bars.sort_by_key(|b| b.open_time_ms);
    bars.truncate(limit.max(1) as usize);
    Ok(bars)
}

pub struct BinanceBlockingClient {
    http: BlockingHttpClient,
    limiter: Mutex<BlockingWeightRateLimiter>,
    retries: AtomicRetryStats,
    rate_limit_429_count: AtomicU64,
}

impl BinanceBlockingClient {
    pub fn new() -> Result<Self, BinanceClientError> {
        let http = BlockingHttpClient::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| BinanceClientError::Http(e.to_string()))?;
        // Bootstrap limiter at the documented public default (6000/min) until exchangeInfo
        // is fetched; configure_from_exchange_info replaces it with the live official value.
        let limiter = BlockingWeightRateLimiter::new(6000, DEFAULT_HEADROOM)
            .map_err(BinanceClientError::InvalidRequest)?;
        Ok(Self {
            http,
            limiter: Mutex::new(limiter),
            retries: AtomicRetryStats::default(),
            rate_limit_429_count: AtomicU64::new(0),
        })
    }

    pub fn retry_stats(&self) -> BinanceRetryStats {
        self.retries.snapshot()
    }

    pub fn effective_weight_limit(&self) -> u32 {
        self.limiter
            .lock()
            .expect("limiter mutex")
            .effective_limit()
    }

    pub fn raw_weight_limit(&self) -> u32 {
        self.limiter.lock().expect("limiter mutex").raw_limit()
    }

    fn backoff(attempt: u32) -> Duration {
        let base_ms = 300u64.saturating_mul(1u64 << attempt.min(5));
        Duration::from_millis(base_ms.min(10_000))
    }

    /// GET with bounded retries for transport/body-read errors, 5xx, and 429/418.
    fn get_bytes(
        &self,
        url: &str,
        rest_weight: Option<u32>,
        operation: &str,
    ) -> Result<(Vec<u8>, u16), BinanceClientError> {
        for attempt in 0..MAX_ATTEMPTS {
            if let Some(weight) = rest_weight {
                self.limiter.lock().expect("limiter mutex").acquire(weight);
            }
            let resp = match self
                .http
                .get(url)
                .header(HDR_USER_AGENT, HeaderValue::from_static(BINANCE_USER_AGENT))
                .send()
            {
                Ok(r) => r,
                Err(e) => {
                    if attempt + 1 >= MAX_ATTEMPTS {
                        return Err(BinanceClientError::Http(format!("{operation}: {e}")));
                    }
                    self.retries
                        .transport_retries
                        .fetch_add(1, Ordering::Relaxed);
                    std::thread::sleep(Self::backoff(attempt));
                    continue;
                }
            };
            let status = resp.status().as_u16();
            let headers: HeaderMap = resp.headers().clone();
            if let Some(used) = headers
                .get("x-mbx-used-weight-1m")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u32>().ok())
            {
                self.limiter
                    .lock()
                    .expect("limiter mutex")
                    .observe_server_weight(used);
            }
            let body = match resp.bytes() {
                Ok(b) => b.to_vec(),
                Err(e) => {
                    if attempt + 1 >= MAX_ATTEMPTS {
                        return Err(BinanceClientError::Http(format!(
                            "{operation}: body read failed: {e}"
                        )));
                    }
                    self.retries
                        .body_read_retries
                        .fetch_add(1, Ordering::Relaxed);
                    std::thread::sleep(Self::backoff(attempt));
                    continue;
                }
            };
            if status == 429 || status == 418 {
                self.rate_limit_429_count.fetch_add(1, Ordering::Relaxed);
                if attempt + 1 >= MAX_ATTEMPTS {
                    return Err(BinanceClientError::Api {
                        status,
                        url: url.to_string(),
                        message: String::from_utf8_lossy(&body).chars().take(200).collect(),
                    });
                }
                self.retries
                    .rate_limit_retries
                    .fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Self::backoff(attempt + 1));
                continue;
            }
            if matches!(status, 500 | 502 | 503 | 504) && attempt + 1 < MAX_ATTEMPTS {
                self.retries
                    .http_5xx_retries
                    .fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Self::backoff(attempt));
                continue;
            }
            if status != 200 {
                return Err(BinanceClientError::Api {
                    status,
                    url: url.to_string(),
                    message: String::from_utf8_lossy(&body).chars().take(300).collect(),
                });
            }
            return Ok((body, status));
        }
        Err(BinanceClientError::Http(format!(
            "{operation}: exhausted retries"
        )))
    }

    /// Fetches `GET /api/v3/exchangeInfo` and configures the weight limiter from the
    /// official `REQUEST_WEIGHT`/`MINUTE` quota. Fails closed on a missing/invalid entry.
    pub fn configure_from_exchange_info(&self) -> Result<serde_json::Value, BinanceClientError> {
        let url = format!("{BINANCE_REST_BASE}/api/v3/exchangeInfo");
        let (body, _) = self.get_bytes(&url, Some(EXCHANGE_INFO_WEIGHT), "exchangeInfo")?;
        let val: serde_json::Value =
            serde_json::from_slice(&body).map_err(|e| BinanceClientError::Parse {
                url: url.clone(),
                detail: e.to_string(),
            })?;
        let new_limiter = BlockingWeightRateLimiter::from_exchange_info(&val, DEFAULT_HEADROOM)
            .map_err(BinanceClientError::InvalidRequest)?;
        *self.limiter.lock().expect("limiter mutex") = new_limiter;
        Ok(val)
    }

    fn fetch_archive_zip(&self, url: &str) -> Result<Vec<u8>, BinanceClientError> {
        let checksum_url = format!("{url}.CHECKSUM");
        let (checksum_body, _) = self.get_bytes(&checksum_url, None, "archiveChecksum")?;
        let checksum_text = String::from_utf8_lossy(&checksum_body);
        let (zip_bytes, _) = self.get_bytes(url, None, "archiveZip")?;
        verify_archive_checksum(&checksum_text, &zip_bytes, url)?;
        Ok(zip_bytes)
    }
}

impl BinanceKlineSource for BinanceBlockingClient {
    fn fetch_klines_page(
        &self,
        symbol: &str,
        interval: &str,
        start_time_ms: i64,
        limit: u32,
    ) -> Result<BinanceKlinePage, BinanceClientError> {
        let sym = symbol.trim().to_ascii_uppercase();
        let tf = interval.trim().to_ascii_lowercase();
        if sym.is_empty() || !sym.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(BinanceClientError::InvalidRequest(format!(
                "invalid Binance symbol '{symbol}'"
            )));
        }
        let start_dt = DateTime::<Utc>::from_timestamp_millis(start_time_ms).ok_or_else(|| {
            BinanceClientError::InvalidRequest(format!("invalid start_time_ms {start_time_ms}"))
        })?;
        let date = start_dt.date_naive();
        let year = date.year();
        let month = date.month();
        let day = date.day();
        let limit = limit.clamp(1, 1000);
        let mut requests_made = 0u64;

        // 1. Monthly archive for cursor's month.
        let monthly_url = archive_urls(&sym, &tf, year, month, None);
        match self.fetch_archive_zip(&monthly_url) {
            Ok(zip_bytes) => {
                requests_made += 2;
                let period_start =
                    NaiveDate::from_ymd_opt(year, month, 1).expect("valid month start");
                let bars = parse_archive_bars(
                    &zip_bytes,
                    &monthly_url,
                    period_start,
                    start_time_ms,
                    limit,
                )?;
                return Ok(BinanceKlinePage {
                    source_locator: monthly_url,
                    source_kind: BinanceSourceKind::MonthlyArchive,
                    raw_bytes: zip_bytes,
                    bars,
                    requests_made,
                    rate_limit_429_count: self.rate_limit_429_count(),
                });
            }
            Err(e) if e.is_not_found() => {
                requests_made += 1;
            }
            Err(e) => return Err(e),
        }

        // 2. Daily archive for cursor's date.
        let daily_url = archive_urls(&sym, &tf, year, month, Some(day));
        match self.fetch_archive_zip(&daily_url) {
            Ok(zip_bytes) => {
                requests_made += 2;
                let bars = parse_archive_bars(&zip_bytes, &daily_url, date, start_time_ms, limit)?;
                return Ok(BinanceKlinePage {
                    source_locator: daily_url,
                    source_kind: BinanceSourceKind::DailyArchive,
                    raw_bytes: zip_bytes,
                    bars,
                    requests_made,
                    rate_limit_429_count: self.rate_limit_429_count(),
                });
            }
            Err(e) if e.is_not_found() => {
                requests_made += 1;
            }
            Err(e) => return Err(e),
        }

        // 3. REST klines fallback (current/partial periods).
        let rest_url = format!(
            "{BINANCE_REST_BASE}/api/v3/klines?symbol={sym}&interval={tf}&startTime={start_time_ms}&limit={limit}"
        );
        let (body, _) = self.get_bytes(&rest_url, Some(REST_KLINES_WEIGHT), "klines")?;
        requests_made += 1;
        let val: serde_json::Value =
            serde_json::from_slice(&body).map_err(|e| BinanceClientError::Parse {
                url: rest_url.clone(),
                detail: e.to_string(),
            })?;
        let arr = val.as_array().ok_or_else(|| BinanceClientError::Parse {
            url: rest_url.clone(),
            detail: "klines response is not a JSON array".to_string(),
        })?;
        let mut bars = Vec::with_capacity(arr.len());
        for row in arr {
            let bar = parse_rest_kline_array(row).map_err(|e| BinanceClientError::Parse {
                url: rest_url.clone(),
                detail: e,
            })?;
            if bar.open_time_ms >= start_time_ms {
                bars.push(bar);
            }
        }
        bars.sort_by_key(|b| b.open_time_ms);
        bars.truncate(limit as usize);
        Ok(BinanceKlinePage {
            source_locator: rest_url,
            source_kind: BinanceSourceKind::RestKlines,
            raw_bytes: body,
            bars,
            requests_made,
            rate_limit_429_count: self.rate_limit_429_count(),
        })
    }

    fn retry_stats(&self) -> BinanceRetryStats {
        self.retries.snapshot()
    }

    fn rate_limit_429_count(&self) -> u64 {
        self.rate_limit_429_count.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_text_parser_accepts_sha256_token_and_rejects_garbage() {
        let h = "a".repeat(64);
        assert_eq!(
            parse_checksum_text(&format!("{h}  BTCUSDT-1h-2024-11.zip\n")),
            Some(h)
        );
        assert_eq!(parse_checksum_text("not-a-hash"), None);
        assert_eq!(parse_checksum_text(""), None);
    }

    #[test]
    fn archive_checksum_mismatch_rejects_file_and_match_accepts() {
        let payload = b"fake-zip-bytes-for-checksum-test";
        let good = hex::encode(Sha256::digest(payload));
        let url = "https://data.binance.vision/data/spot/monthly/klines/BTCUSDT/1h/BTCUSDT-1h-2024-11.zip";
        assert!(verify_archive_checksum(
            &format!("{good}  BTCUSDT-1h-2024-11.zip\n"),
            payload,
            url
        )
        .is_ok());
        let bad = "0".repeat(64);
        match verify_archive_checksum(&format!("{bad}  BTCUSDT-1h-2024-11.zip\n"), payload, url) {
            Err(BinanceClientError::ChecksumMismatch {
                expected, actual, ..
            }) => {
                assert_eq!(expected, bad);
                assert_eq!(actual, good);
            }
            other => panic!("expected ChecksumMismatch, got {other:?}"),
        }
        assert!(matches!(
            verify_archive_checksum("garbage", payload, url),
            Err(BinanceClientError::InvalidChecksumFormat { .. })
        ));
    }

    #[test]
    fn archive_url_builder_uses_official_spot_paths() {
        assert_eq!(
            archive_urls("btcusdt", "1H", 2024, 11, None),
            "https://data.binance.vision/data/spot/monthly/klines/BTCUSDT/1h/BTCUSDT-1h-2024-11.zip"
        );
        assert_eq!(
            archive_urls("ETHUSDT", "1d", 2025, 1, Some(1)),
            "https://data.binance.vision/data/spot/daily/klines/ETHUSDT/1d/ETHUSDT-1d-2025-01-01.zip"
        );
    }
}
