//! Read-only blocking HTTP client for Exness Trader API (A-06, F-45, F-46, ADR-030).
//!
//! Strictly GET-only: discovery, account (with fail-closed demo guard), limits,
//! instruments, conditions, candles. No POST/PUT/PATCH/DELETE methods exist.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::blocking::Client as BlockingHttpClient;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT as HDR_USER_AGENT};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::providers::exness::credentials::ExnessCredentials;
use crate::providers::exness::rate_limiter::{BlockingRateLimiter, DEFAULT_HEADROOM};
use crate::providers::exness::signing::{build_get_signed_headers, USER_AGENT};

const MAX_ATTEMPTS: u32 = 5;
const MAX_AUTH_1001_RETRIES: u32 = 1;

#[derive(Debug, Error)]
pub enum ExnessClientError {
    /// Built only through `From`, which strips the URL: it carries the full account number.
    #[error("HTTP transport error: {0}")]
    Http(reqwest::Error),
    #[error("API error HTTP {status} on {endpoint}: {message}")]
    Api {
        status: u16,
        endpoint: String,
        message: String,
    },
    #[error(
        "REAL ACCOUNT REJECTED: P0-A Exness adapter is strictly restricted to DEMO accounts (is_demo=true)"
    )]
    RealAccountRejected,
    #[error("aborted due to repeated HTTP 429 rate-limit responses ({0} consecutive)")]
    RepeatedRateLimit(u32),
    #[error("invalid GET /limits response: {0}")]
    InvalidLimits(String),
    #[error("missing expected field '{0}' in API response")]
    MissingField(&'static str),
    #[error("invalid access point URL returned by discovery (must be https://)")]
    InvalidAccessPoint,
    #[error("invalid HTTP header value for request signing")]
    InvalidHeader,
}

impl From<reqwest::Error> for ExnessClientError {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(err.without_url())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryStats {
    pub body_read_retries: u64,
    pub http_5xx_retries: u64,
    pub auth_1001_retries: u64,
    pub transport_retries: u64,
}

#[derive(Default)]
struct AtomicRetryStats {
    body_read_retries: AtomicU64,
    http_5xx_retries: AtomicU64,
    auth_1001_retries: AtomicU64,
    transport_retries: AtomicU64,
}

impl AtomicRetryStats {
    fn snapshot(&self) -> RetryStats {
        RetryStats {
            body_read_retries: self.body_read_retries.load(Ordering::Relaxed),
            http_5xx_retries: self.http_5xx_retries.load(Ordering::Relaxed),
            auth_1001_retries: self.auth_1001_retries.load(Ordering::Relaxed),
            transport_retries: self.transport_retries.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AccountSummary {
    pub account_id_masked: String,
    pub is_demo: bool,
    pub account_type: String,
    pub stream_id: String,
    pub create_date: String,
    pub currency: Option<String>,
    pub leverage: Option<serde_json::Value>,
    pub execution_mode: Option<String>,
}

/// Raw candle page returned by Exness (or an offline synthetic test fixture).
#[derive(Debug, Clone)]
pub struct ExnessCandlePage {
    /// Request locator with the account number masked; stored as artifact provenance.
    pub path_and_query: String,
    pub raw_bytes: Vec<u8>,
    pub json: serde_json::Value,
    pub requests_made: u64,
    pub rate_limit_429_count: u64,
}

/// Read-only candle source abstraction so backfill orchestration and tests can run
/// completely offline against synthetic JSON fixtures without network or credentials.
pub trait ExnessCandleSource {
    fn fetch_candles_page(
        &self,
        instrument: &str,
        timeframe: &str,
        from_iso_z: &str,
        count: u32,
    ) -> Result<ExnessCandlePage, ExnessClientError>;

    fn retry_stats(&self) -> RetryStats {
        RetryStats::default()
    }
}

/// Fail-closed demo account guard (pure function covered by unit tests and mutations).
pub fn enforce_demo_flag(account_json: &serde_json::Value) -> Result<(), ExnessClientError> {
    match account_json.get("is_demo").and_then(|v| v.as_bool()) {
        Some(true) => Ok(()),
        Some(false) => Err(ExnessClientError::RealAccountRejected),
        None => Err(ExnessClientError::MissingField("is_demo")),
    }
}

/// Pure conversion of `getAccountDetails` JSON into [`AccountSummary`].
/// Enforces [`enforce_demo_flag`] before reading any field.
pub fn account_summary_from_json(
    val: &serde_json::Value,
    account_id_masked: String,
) -> Result<AccountSummary, ExnessClientError> {
    enforce_demo_flag(val)?;
    let settings = val.get("settings");
    Ok(AccountSummary {
        account_id_masked,
        is_demo: true,
        account_type: val
            .get("account_type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        stream_id: val
            .get("stream_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        create_date: val
            .get("create_date")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        currency: settings
            .and_then(|s| s.get("currency"))
            .and_then(|v| v.as_str())
            .map(str::to_string),
        leverage: settings.and_then(|s| s.get("leverage")).cloned(),
        execution_mode: settings
            .and_then(|s| s.get("execution_mode"))
            .and_then(|v| v.as_str())
            .map(str::to_string),
    })
}

/// Parses the `getAvailableInstrumentList` response: `{"instruments":["EURUSD", ...]}`.
///
/// Fail-closed: a response without a non-empty `instruments` array of non-empty strings
/// is an error, never an empty symbol list.
pub fn parse_available_instruments_json(
    response: &serde_json::Value,
) -> Result<Vec<String>, String> {
    let arr = response
        .get("instruments")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "response has no 'instruments' array".to_string())?;
    if arr.is_empty() {
        return Err("response 'instruments' array is empty".to_string());
    }
    let mut out = Vec::with_capacity(arr.len());
    for (i, v) in arr.iter().enumerate() {
        let s = v
            .as_str()
            .ok_or_else(|| format!("instruments[{i}] is not a string"))?;
        if s.trim().is_empty() {
            return Err(format!("instruments[{i}] is empty"));
        }
        out.push(s.to_string());
    }
    Ok(out)
}

/// Returns true ONLY for Exness HTTP 401 `code=1001` (timestamp window / signature expiry, F-46).
/// Exness documents `code` as a number, so only the numeric form is recognised.
fn is_auth_1001_timestamp_error(raw_bytes: &[u8]) -> bool {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(raw_bytes) else {
        return false;
    };
    val.get("code").and_then(|c| c.as_i64()) == Some(1001)
}

/// Computes local-minus-server clock skew in milliseconds from HTTP `Date` header (RFC 2822),
/// without ever auto-correcting the local clock (F-46, owner decision 2.2).
fn format_clock_skew_from_headers(headers: &HeaderMap, local_now: DateTime<Utc>) -> Option<String> {
    let date_hdr = headers.get("date").and_then(|v| v.to_str().ok())?;
    let server_dt = DateTime::parse_from_rfc2822(date_hdr)
        .ok()?
        .with_timezone(&Utc);
    let skew_ms = local_now.timestamp_millis() - server_dt.timestamp_millis();
    Some(format!(
        "clock_skew_ms={skew_ms} (local_utc={}, server_date='{date_hdr}')",
        local_now.to_rfc3339()
    ))
}

pub struct ExnessBlockingClient {
    creds: ExnessCredentials,
    http: BlockingHttpClient,
    limiter: BlockingRateLimiter,
    access_point: Option<String>,
    retries: AtomicRetryStats,
    #[cfg(test)]
    fast_backoff_for_tests: bool,
}

impl ExnessBlockingClient {
    pub fn new(creds: ExnessCredentials) -> Result<Self, ExnessClientError> {
        let http = BlockingHttpClient::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            creds,
            http,
            limiter: BlockingRateLimiter::new(DEFAULT_HEADROOM),
            access_point: None,
            retries: AtomicRetryStats::default(),
            #[cfg(test)]
            fast_backoff_for_tests: false,
        })
    }

    /// Test-only constructor behind the non-default `test-tls-extra-root` feature (`P0A-19`).
    /// Trusts one additional root certificate while keeping full TLS verification enabled.
    #[cfg(feature = "test-tls-extra-root")]
    pub fn new_with_extra_root_cert_pem(
        creds: ExnessCredentials,
        root_cert_pem: &[u8],
    ) -> Result<Self, ExnessClientError> {
        let cert = reqwest::Certificate::from_pem(root_cert_pem)?;
        let http = BlockingHttpClient::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(10))
            .add_root_certificate(cert)
            .build()?;
        Ok(Self {
            creds,
            http,
            limiter: BlockingRateLimiter::new(DEFAULT_HEADROOM),
            access_point: None,
            retries: AtomicRetryStats::default(),
            #[cfg(test)]
            fast_backoff_for_tests: false,
        })
    }

    pub fn credentials(&self) -> &ExnessCredentials {
        &self.creds
    }

    pub fn access_point(&self) -> Option<&str> {
        self.access_point.as_deref()
    }

    pub fn stats(&self) -> (u64, u64) {
        self.limiter.stats()
    }

    pub fn retry_stats(&self) -> RetryStats {
        self.retries.snapshot()
    }

    /// Provider error bodies may echo the account number; never let it reach logs or the DB.
    fn redacted_excerpt(&self, raw_bytes: &[u8]) -> String {
        String::from_utf8_lossy(raw_bytes)
            .replace(self.creds.account_id(), &self.creds.masked_account_id())
            .chars()
            .take(300)
            .collect()
    }

    fn backoff_duration(&self, attempt: u32) -> Duration {
        #[cfg(test)]
        if self.fast_backoff_for_tests {
            return Duration::from_millis(5);
        }
        BlockingRateLimiter::backoff_with_jitter(attempt)
    }

    /// Strictly read-only signed GET returning both raw response bytes (for `RawArtifact`)
    /// and parsed JSON.
    ///
    /// - Body-read transport errors (`resp.bytes()`) are retried with the same backoff/limit
    ///   as send errors, and `limiter.record_success()` is called ONLY after the full body is
    ///   read cleanly (F-45).
    /// - HTTP 401 is retried at most once ONLY for `code=1001` with a freshly regenerated
    ///   signature; all other 401 codes fail immediately without retry (F-46, F-33).
    /// - HTTP 429 strike counter behavior is unchanged.
    fn signed_get_raw(
        &self,
        base_url: &str,
        path_and_query: &str,
        operation_id: &str,
    ) -> Result<(Vec<u8>, serde_json::Value), ExnessClientError> {
        let url = format!("{base_url}{path_and_query}");
        let mut auth_1001_retried = 0u32;

        for attempt in 0..MAX_ATTEMPTS {
            self.limiter.acquire_blocking(operation_id);
            let ts_ms = Utc::now().timestamp_millis();
            let signed = build_get_signed_headers(
                self.creds.api_key(),
                self.creds.signing_key(),
                path_and_query,
                ts_ms,
            );

            let mut headers = HeaderMap::new();
            headers.insert(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT));
            headers.insert(
                "EXN-API-KEY",
                HeaderValue::from_str(&signed.api_key)
                    .map_err(|_| ExnessClientError::InvalidHeader)?,
            );
            headers.insert(
                "EXN-IDEMPOTENCY-KEY",
                HeaderValue::from_str(&signed.idempotency_key)
                    .map_err(|_| ExnessClientError::InvalidHeader)?,
            );
            headers.insert(
                "EXN-TIMESTAMP",
                HeaderValue::from_str(&signed.timestamp)
                    .map_err(|_| ExnessClientError::InvalidHeader)?,
            );
            headers.insert(
                "EXN-SIGN-VERSION",
                HeaderValue::from_str(&signed.sign_version)
                    .map_err(|_| ExnessClientError::InvalidHeader)?,
            );
            headers.insert(
                "EXN-DATA",
                HeaderValue::from_str(&signed.data)
                    .map_err(|_| ExnessClientError::InvalidHeader)?,
            );
            headers.insert(
                "EXN-SIGN",
                HeaderValue::from_str(&signed.sign)
                    .map_err(|_| ExnessClientError::InvalidHeader)?,
            );

            match self.http.get(&url).headers(headers).send() {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let resp_headers = resp.headers().clone();

                    if status == 429 {
                        let (cnt, abort) = self.limiter.record_429_and_should_abort();
                        if abort || attempt + 1 >= MAX_ATTEMPTS {
                            return Err(ExnessClientError::RepeatedRateLimit(cnt));
                        }
                        std::thread::sleep(self.backoff_duration(attempt + 1));
                        continue;
                    }
                    if matches!(status, 500 | 502 | 503 | 504) && attempt + 1 < MAX_ATTEMPTS {
                        self.retries
                            .http_5xx_retries
                            .fetch_add(1, Ordering::Relaxed);
                        std::thread::sleep(self.backoff_duration(attempt));
                        continue;
                    }

                    // F-45: read full response body BEFORE calling limiter.record_success(),
                    // and retry transient body-read errors with the same backoff & attempt limit.
                    let raw_bytes = match resp.bytes() {
                        Ok(bytes) => bytes.to_vec(),
                        Err(err) => {
                            if attempt + 1 >= MAX_ATTEMPTS {
                                return Err(err.into());
                            }
                            self.retries
                                .body_read_retries
                                .fetch_add(1, Ordering::Relaxed);
                            std::thread::sleep(self.backoff_duration(attempt));
                            continue;
                        }
                    };

                    // F-46: retry HTTP 401 ONLY for code=1001, at most once, with regenerated signature.
                    if status == 401 {
                        if is_auth_1001_timestamp_error(&raw_bytes)
                            && auth_1001_retried < MAX_AUTH_1001_RETRIES
                            && attempt + 1 < MAX_ATTEMPTS
                        {
                            auth_1001_retried += 1;
                            self.retries
                                .auth_1001_retries
                                .fetch_add(1, Ordering::Relaxed);
                            std::thread::sleep(Duration::from_millis(10));
                            continue;
                        }
                        let truncated = self.redacted_excerpt(&raw_bytes);
                        let skew_note = format_clock_skew_from_headers(&resp_headers, Utc::now())
                            .map(|s| format!(" [{s}]"))
                            .unwrap_or_default();
                        // Bab 4 butir 6: the failure message carries retry count and 429 count
                        // so the counts are not lost when the job report is written.
                        let (_, total_429) = self.limiter.stats();
                        let retry_note = format!(
                            " [auth_1001_retries={auth_1001_retried}, rate_limit_429_count={total_429}]"
                        );
                        return Err(ExnessClientError::Api {
                            status,
                            endpoint: operation_id.to_string(),
                            message: format!("{truncated}{skew_note}{retry_note}"),
                        });
                    }

                    if status != 200 {
                        let truncated = self.redacted_excerpt(&raw_bytes);
                        return Err(ExnessClientError::Api {
                            status,
                            endpoint: operation_id.to_string(),
                            message: truncated,
                        });
                    }

                    self.limiter.record_success();
                    let val: serde_json::Value =
                        serde_json::from_slice(&raw_bytes).map_err(|e| ExnessClientError::Api {
                            status,
                            endpoint: operation_id.to_string(),
                            message: format!("JSON decode error: {e}"),
                        })?;
                    return Ok((raw_bytes, val));
                }
                Err(err) => {
                    if attempt + 1 >= MAX_ATTEMPTS {
                        return Err(err.into());
                    }
                    self.retries
                        .transport_retries
                        .fetch_add(1, Ordering::Relaxed);
                    std::thread::sleep(self.backoff_duration(attempt));
                }
            }
        }
        Err(ExnessClientError::RepeatedRateLimit(MAX_ATTEMPTS))
    }

    pub fn discover_access_point(&mut self) -> Result<String, ExnessClientError> {
        let path = format!(
            "/v1/trading/access-point?account_id={}",
            self.creds.account_id()
        );
        let (_, val) =
            self.signed_get_raw(self.creds.discovery_base_url(), &path, "getAccessPoint")?;
        let ap = val
            .get("access_point")
            .and_then(|v| v.as_str())
            .ok_or(ExnessClientError::MissingField("access_point"))?
            .trim_end_matches('/')
            .to_string();
        if !ap.starts_with("https://") {
            return Err(ExnessClientError::InvalidAccessPoint);
        }
        self.access_point = Some(ap.clone());
        Ok(ap)
    }

    fn require_ap(&self) -> Result<&str, ExnessClientError> {
        self.access_point
            .as_deref()
            .ok_or(ExnessClientError::InvalidAccessPoint)
    }

    pub fn verify_demo_account(&self) -> Result<AccountSummary, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/account",
            self.creds.account_id()
        );
        let (_, val) = self.signed_get_raw(ap, &path, "getAccountDetails")?;
        account_summary_from_json(&val, self.creds.masked_account_id())
    }

    pub fn get_and_apply_limits(&self) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/limits",
            self.creds.account_id()
        );
        let (_, val) = self.signed_get_raw(ap, &path, "getLimits")?;
        self.limiter
            .configure_from_limits_json(&val)
            .map_err(ExnessClientError::InvalidLimits)?;
        Ok(val)
    }

    pub fn get_available_instruments(&self) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/instruments",
            self.creds.account_id()
        );
        let (_, val) = self.signed_get_raw(ap, &path, "getAvailableInstrumentList")?;
        Ok(val)
    }

    pub fn get_instrument_condition(
        &self,
        instrument: &str,
    ) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/instruments/{}/conditions",
            self.creds.account_id(),
            instrument
        );
        let (_, val) = self.signed_get_raw(ap, &path, "getInstrumentCondition")?;
        Ok(val)
    }

    pub fn get_trading_snapshot(&self) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!("/v1/trading/accounts/{}/snapshot", self.creds.account_id());
        let (_, val) = self.signed_get_raw(ap, &path, "getTradingStateSnapshot")?;
        Ok(val)
    }

    pub fn get_operation_status(
        &self,
        operation_id: &str,
    ) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/trading/accounts/{}/operations/{}",
            self.creds.account_id(),
            operation_id
        );
        let (_, val) = self.signed_get_raw(ap, &path, "getOperationStatus")?;
        Ok(val)
    }
}

impl ExnessCandleSource for ExnessBlockingClient {
    fn fetch_candles_page(
        &self,
        instrument: &str,
        timeframe: &str,
        from_iso_z: &str,
        count: u32,
    ) -> Result<ExnessCandlePage, ExnessClientError> {
        let ap = self.require_ap()?;
        let path_for = |account: &str| {
            format!(
                "/v1/market-data/accounts/{account}/candles?instrument={instrument}&timeframe={timeframe}&from={from_iso_z}&count={count}&price_type=both"
            )
        };
        let path = path_for(self.creds.account_id());
        let (req_before, r429_before) = self.limiter.stats();
        let (raw_bytes, json) = self.signed_get_raw(ap, &path, "getCandleHistory")?;
        let (req_after, r429_after) = self.limiter.stats();
        Ok(ExnessCandlePage {
            path_and_query: path_for(&self.creds.masked_account_id()),
            raw_bytes,
            json,
            requests_made: req_after.saturating_sub(req_before),
            rate_limit_429_count: r429_after.saturating_sub(r429_before),
        })
    }

    fn retry_stats(&self) -> RetryStats {
        ExnessBlockingClient::retry_stats(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use serde_json::json;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn test_client() -> ExnessBlockingClient {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pk = sk.verifying_key();
        let mut combined = [0u8; 64];
        combined[..32].copy_from_slice(&sk.to_bytes());
        combined[32..].copy_from_slice(pk.as_bytes());
        let mut map = HashMap::new();
        map.insert("EXN_APIKEY".to_string(), "exnsk-test-local".to_string());
        map.insert("EXN_PUB_KEY".to_string(), hex::encode(combined));
        map.insert("EXN_DEMO_ACCOUNT_ID".to_string(), "31000000001".to_string());
        map.insert(
            "EXN_DISCOVERY_BASE_URL".to_string(),
            "https://example.invalid".to_string(),
        );
        let creds = ExnessCredentials::from_map(&map).unwrap();
        let mut c = ExnessBlockingClient::new(creds).unwrap();
        c.fast_backoff_for_tests = true;
        c
    }

    /// Spawns a local `TcpListener` serving a scripted sequence of raw HTTP responses and
    /// capturing the raw request text received on each connection.
    fn spawn_scripted_server(
        responses: Vec<Vec<u8>>,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let cap_clone = Arc::clone(&captured);
        let handle = thread::spawn(move || {
            for resp_bytes in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                cap_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).to_string());
                let _ = stream.write_all(&resp_bytes);
                let _ = stream.flush();
                drop(stream);
            }
        });
        (format!("http://127.0.0.1:{port}"), captured, handle)
    }

    fn extract_header(raw_req: &str, name: &str) -> Option<String> {
        let lower = name.to_ascii_lowercase();
        for line in raw_req.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().to_ascii_lowercase() == lower {
                    return Some(v.trim().to_string());
                }
            }
        }
        None
    }

    #[test]
    fn demo_guard_rejects_real_and_missing_flag_fail_closed() {
        let real = json!({
            "is_demo": false,
            "account_type": "Standard",
            "settings": { "currency": "USD" }
        });
        assert!(matches!(
            account_summary_from_json(&real, "***0001".to_string()),
            Err(ExnessClientError::RealAccountRejected)
        ));

        let missing = json!({ "account_type": "Standard" });
        assert!(matches!(
            account_summary_from_json(&missing, "***0001".to_string()),
            Err(ExnessClientError::MissingField("is_demo"))
        ));

        let demo = json!({
            "is_demo": true,
            "account_type": "Standard",
            "stream_id": "s1",
            "create_date": "2026-01-01T00:00:00Z",
            "settings": { "currency": "IDR", "leverage": 2000 }
        });
        let summary = account_summary_from_json(&demo, "***8261".to_string()).unwrap();
        assert!(summary.is_demo);
        assert_eq!(summary.account_id_masked, "***8261");
        assert_eq!(summary.currency.as_deref(), Some("IDR"));
    }

    /// (a) Truncated body (Content-Length > actual bytes) retries and succeeds on attempt 2.
    #[test]
    fn f45_a_truncated_body_retries_and_succeeds_on_second_attempt() {
        let truncated =
            b"HTTP/1.1 200 OK\r\nContent-Length: 200\r\nConnection: close\r\n\r\n{\"partial\":"
                .to_vec();
        let ok_body = r#"{"ok":true}"#;
        let ok_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            ok_body.len(),
            ok_body
        )
        .into_bytes();

        let (base, captured, handle) = spawn_scripted_server(vec![truncated, ok_resp]);
        let client = test_client();
        let (_, val) = client.signed_get_raw(&base, "/v1/test", "getTest").unwrap();
        handle.join().unwrap();

        assert_eq!(val["ok"], true);
        assert_eq!(captured.lock().unwrap().len(), 2);
        assert_eq!(client.retry_stats().body_read_retries, 1);
    }

    /// (a2) Verifies `record_success()` is NOT called before full body read:
    /// pre-seed 3 consecutive 429 strikes -> truncated body (must NOT reset streak!) ->
    /// 429 (strike 4) -> 429 (strike 5 -> abort RepeatedRateLimit(5)).
    #[test]
    fn f45_truncated_body_does_not_reset_429_strike_counter() {
        let r429 =
            b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                .to_vec();
        let truncated =
            b"HTTP/1.1 200 OK\r\nContent-Length: 200\r\nConnection: close\r\n\r\n{\"cut\":"
                .to_vec();

        let (base, captured, handle) = spawn_scripted_server(vec![truncated, r429.clone(), r429]);
        let client = test_client();
        for _ in 0..3 {
            let (_, abort) = client.limiter.record_429_and_should_abort();
            assert!(!abort);
        }
        let err = client
            .signed_get_raw(&base, "/v1/test", "getTest")
            .unwrap_err();
        handle.join().unwrap();

        assert!(
            matches!(err, ExnessClientError::RepeatedRateLimit(5)),
            "expected RepeatedRateLimit(5) without strike reset on truncated body, got {err:?}"
        );
        assert_eq!(captured.lock().unwrap().len(), 3);
    }

    /// (b) Truncated body on every attempt exhausts MAX_ATTEMPTS and returns Http error.
    #[test]
    fn f45_b_truncated_body_exhausts_all_attempts_and_errors() {
        let truncated =
            b"HTTP/1.1 200 OK\r\nContent-Length: 200\r\nConnection: close\r\n\r\n{\"cut\":"
                .to_vec();
        let responses = vec![truncated; MAX_ATTEMPTS as usize];
        let (base, captured, handle) = spawn_scripted_server(responses);
        let client = test_client();
        let err = client
            .signed_get_raw(&base, "/v1/test", "getTest")
            .unwrap_err();
        handle.join().unwrap();

        assert!(matches!(err, ExnessClientError::Http(_)));
        assert_eq!(captured.lock().unwrap().len(), MAX_ATTEMPTS as usize);
        assert_eq!(
            client.retry_stats().body_read_retries,
            u64::from(MAX_ATTEMPTS - 1)
        );
    }

    /// (c) HTTP 401 code=1001 retries once with a newly regenerated signature and succeeds.
    #[test]
    fn f46_c_http_401_code_1001_retries_once_with_new_signature() {
        let err_body = r#"{"code":1001,"error_message":"AUTH_INVALID_SIGNATURE","description":"timestamp outside allowed window"}"#;
        let r401 = format!(
            "HTTP/1.1 401 Unauthorized\r\nDate: Sun, 20 Dec 2026 10:40:00 GMT\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            err_body.len(),
            err_body
        )
        .into_bytes();
        let ok_body = r#"{"ok":true}"#;
        let r200 = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            ok_body.len(),
            ok_body
        )
        .into_bytes();

        let (base, captured, handle) = spawn_scripted_server(vec![r401, r200]);
        let client = test_client();
        let (_, val) = client.signed_get_raw(&base, "/v1/test", "getTest").unwrap();
        handle.join().unwrap();

        assert_eq!(val["ok"], true);
        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        let sig1 = extract_header(&reqs[0], "EXN-SIGN").expect("sig1");
        let sig2 = extract_header(&reqs[1], "EXN-SIGN").expect("sig2");
        assert_ne!(
            sig1, sig2,
            "401 code=1001 retry must regenerate signature with fresh timestamp"
        );
        assert_eq!(client.retry_stats().auth_1001_retries, 1);
    }

    /// (c2) A second consecutive 401 code=1001 is NOT retried again (max 1 retry, F-46).
    #[test]
    fn f46_c2_second_401_code_1001_fails_after_single_retry() {
        let err_body = r#"{"code":1001,"error_message":"AUTH_INVALID_SIGNATURE","description":"timestamp outside allowed window"}"#;
        let r401 = format!(
            "HTTP/1.1 401 Unauthorized\r\nDate: Sun, 20 Dec 2026 10:40:00 GMT\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            err_body.len(),
            err_body
        )
        .into_bytes();
        let ok_body = r#"{"ok":true}"#;
        let r200 = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            ok_body.len(),
            ok_body
        )
        .into_bytes();

        let (base, captured, _handle) = spawn_scripted_server(vec![r401.clone(), r401, r200]);
        let client = test_client();
        let err = client
            .signed_get_raw(&base, "/v1/test", "getTest")
            .unwrap_err();

        assert!(matches!(err, ExnessClientError::Api { status: 401, .. }));
        assert_eq!(captured.lock().unwrap().len(), 2);
        assert_eq!(client.retry_stats().auth_1001_retries, 1);
    }

    /// (d) HTTP 401 with any code other than 1001 fails immediately without retry and logs clock skew.
    #[test]
    fn f46_d_http_401_other_code_fails_without_retry_and_logs_skew() {
        let err_body = r#"{"code":1000,"error_message":"AUTH_INVALID_API_KEY"}"#;
        let r401 = format!(
            "HTTP/1.1 401 Unauthorized\r\nDate: Sun, 20 Dec 2026 10:40:00 GMT\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            err_body.len(),
            err_body
        )
        .into_bytes();

        let (base, captured, _handle) = spawn_scripted_server(vec![r401]);
        let client = test_client();
        let err = client
            .signed_get_raw(&base, "/v1/test", "getTest")
            .unwrap_err();

        let msg = err.to_string();
        assert!(matches!(err, ExnessClientError::Api { status: 401, .. }));
        assert!(
            msg.contains("clock_skew_ms="),
            "401 error must report clock skew from Date header: {msg}"
        );
        assert_eq!(captured.lock().unwrap().len(), 1);
        assert_eq!(client.retry_stats().auth_1001_retries, 0);
    }

    /// (e) Consecutive HTTP 429 responses still abort at strike counter threshold (5).
    #[test]
    fn f45_e_consecutive_429_aborts_at_strike_counter() {
        let r429 =
            b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                .to_vec();
        let (base, captured, handle) = spawn_scripted_server(vec![r429; 5]);
        let client = test_client();
        let err = client
            .signed_get_raw(&base, "/v1/test", "getTest")
            .unwrap_err();
        handle.join().unwrap();

        assert!(matches!(err, ExnessClientError::RepeatedRateLimit(5)));
        assert_eq!(captured.lock().unwrap().len(), 5);
    }

    fn http_response(status_line: &str, body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    /// AUD-P0-DATA-07 / AUD-P0-WORKER-12: the stored locator is masked while the request
    /// itself still addresses the real account.
    #[test]
    fn candle_page_locator_masks_account_number() {
        let (base, captured, handle) =
            spawn_scripted_server(vec![http_response("200 OK", r#"{"candles":[]}"#)]);
        let mut client = test_client();
        client.access_point = Some(base);
        let page = client
            .fetch_candles_page("EURUSD", "H1", "2026-12-14T00:00:00Z", 10)
            .unwrap();
        handle.join().unwrap();
        let real_path = format!("/accounts/{}/candles", client.creds.account_id());
        assert!(captured.lock().unwrap()[0].contains(&real_path));
        assert_eq!(
            page.path_and_query,
            "/v1/market-data/accounts/***0001/candles?instrument=EURUSD&timeframe=H1&from=2026-12-14T00:00:00Z&count=10&price_type=both"
        );
    }

    /// AUD-P0-DATA-07 / AUD-P0-WORKER-13: send errors, discovery errors, and echoed error
    /// bodies never carry the full account number (Display and Debug).
    #[test]
    fn client_errors_never_contain_account_number() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let mut client = test_client();
        client.access_point = Some(format!("http://127.0.0.1:{port}"));
        let send_err = client
            .fetch_candles_page("EURUSD", "H1", "2026-12-14T00:00:00Z", 10)
            .unwrap_err();
        assert!(matches!(send_err, ExnessClientError::Http(_)));
        let query_err = client
            .signed_get_raw(
                &format!("http://127.0.0.1:{port}"),
                &format!(
                    "/v1/trading/access-point?account_id={}",
                    client.creds.account_id()
                ),
                "getAccessPoint",
            )
            .unwrap_err();

        let echo = format!(
            r#"{{"code":404,"description":"account {} not found"}}"#,
            client.creds.account_id()
        );
        let (base, _captured, handle) = spawn_scripted_server(vec![
            http_response("404 Not Found", &echo),
            http_response("401 Unauthorized", &echo),
        ]);
        let not_found = client.signed_get_raw(&base, "/x", "getTest").unwrap_err();
        let unauthorized = client.signed_get_raw(&base, "/x", "getTest").unwrap_err();
        handle.join().unwrap();
        assert!(not_found.to_string().contains("***0001"));

        for err in [send_err, query_err, not_found, unauthorized] {
            let text = format!("{err} {err:?}");
            assert!(!text.contains("31000000001"), "leaked account: {text}");
        }
    }

    #[test]
    fn transient_5xx_is_retried_and_counted() {
        let (base, captured, handle) = spawn_scripted_server(vec![
            http_response("503 Service Unavailable", "{}"),
            http_response("200 OK", r#"{"ok":true}"#),
        ]);
        let client = test_client();
        let (_, val) = client.signed_get_raw(&base, "/v1/test", "getTest").unwrap();
        handle.join().unwrap();
        assert_eq!(val["ok"], true);
        assert_eq!(captured.lock().unwrap().len(), 2);
        assert_eq!(client.retry_stats().http_5xx_retries, 1);
    }

    /// Bab 4 butir 6 / M4: failure message on the second 401 code=1001 must carry
    /// retry count, clock skew, and the number of HTTP 429 responses, so the counts
    /// are not lost when the job report is written.
    ///
    /// Script: one 429 (total_429 becomes 1), then two consecutive 401 code=1001
    /// (first retries once, second fails). `Date` must be a valid RFC 2822 weekday
    /// for 25 Dec 2026 (Friday) or chrono rejects the header and no skew is reported.
    #[test]
    fn f46_m4_failure_message_includes_retry_count_clock_skew_and_429_count() {
        let err_body = r#"{"code":1001,"error_message":"AUTH_INVALID_SIGNATURE","description":"timestamp outside allowed window"}"#;
        let r429 =
            b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                .to_vec();
        let r401 = format!(
            "HTTP/1.1 401 Unauthorized\r\nDate: Fri, 25 Dec 2026 10:40:00 GMT\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            err_body.len(),
            err_body
        )
        .into_bytes();
        // 429 -> 401(1001) retry -> 401(1001) fails.
        let (base, captured, _handle) = spawn_scripted_server(vec![r429, r401.clone(), r401]);
        let client = test_client();
        let err = client
            .signed_get_raw(&base, "/v1/test", "getTest")
            .unwrap_err();

        let msg = err.to_string();
        assert!(matches!(err, ExnessClientError::Api { status: 401, .. }));
        assert_eq!(captured.lock().unwrap().len(), 3);
        assert_eq!(client.retry_stats().auth_1001_retries, 1);
        assert_eq!(client.stats().1, 1, "one 429 was served before the 401s");
        assert!(
            msg.contains("auth_1001_retries=1"),
            "failure message must contain retry count: {msg}"
        );
        assert!(
            msg.contains("clock_skew_ms="),
            "failure message must contain clock skew (valid Date header): {msg}"
        );
        assert!(
            msg.contains("rate_limit_429_count=1"),
            "failure message must contain the number of 429 responses: {msg}"
        );
    }

    /// The documented `getAvailableInstrumentList` response is
    /// `{"instruments":["EURUSD", ...]}`, not an array of objects with "symbol".
    #[test]
    fn parses_available_instruments_array_of_strings() {
        let resp = json!({ "instruments": ["EURUSD", "GBPUSD", "BTCUSD"] });
        let syms = parse_available_instruments_json(&resp).expect("documented shape must parse");
        assert_eq!(syms, vec!["EURUSD", "GBPUSD", "BTCUSD"]);
    }

    /// Fail-closed: malformed or empty shapes are errors, never an empty success.
    #[test]
    fn rejects_malformed_available_instruments_response() {
        assert!(parse_available_instruments_json(&json!({})).is_err());
        assert!(parse_available_instruments_json(&json!({ "instruments": [] })).is_err());
        assert!(parse_available_instruments_json(
            &json!({ "instruments": [{ "symbol": "EURUSD" }] })
        )
        .is_err());
        assert!(
            parse_available_instruments_json(&json!({ "instruments": ["EURUSD", ""] })).is_err()
        );
        assert!(parse_available_instruments_json(&json!([{ "symbol": "EURUSD" }])).is_err());
    }
}
