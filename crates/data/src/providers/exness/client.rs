//! Read-only blocking HTTP client for Exness Trader API (A-06, ADR-030).
//!
//! Strictly GET-only: discovery, account (with fail-closed demo guard), limits,
//! instruments, conditions, candles. No POST/PUT/PATCH/DELETE methods exist.

use std::time::Duration;

use chrono::Utc;
use reqwest::blocking::Client as BlockingHttpClient;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT as HDR_USER_AGENT};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::providers::exness::credentials::ExnessCredentials;
use crate::providers::exness::rate_limiter::{BlockingRateLimiter, DEFAULT_HEADROOM};
use crate::providers::exness::signing::{build_get_signed_headers, USER_AGENT};

#[derive(Debug, Error)]
pub enum ExnessClientError {
    #[error("HTTP transport error: {0}")]
    Http(#[from] reqwest::Error),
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

pub struct ExnessBlockingClient {
    creds: ExnessCredentials,
    http: BlockingHttpClient,
    limiter: BlockingRateLimiter,
    access_point: Option<String>,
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

    /// Strictly read-only signed GET returning both raw response bytes (for `RawArtifact`)
    /// and parsed JSON.
    fn signed_get_raw(
        &self,
        base_url: &str,
        path_and_query: &str,
        operation_id: &str,
    ) -> Result<(Vec<u8>, serde_json::Value), ExnessClientError> {
        let url = format!("{base_url}{path_and_query}");
        let max_attempts = 5u32;

        for attempt in 0..max_attempts {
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
                    if status == 429 {
                        let (cnt, abort) = self.limiter.record_429_and_should_abort();
                        if abort || attempt + 1 >= max_attempts {
                            return Err(ExnessClientError::RepeatedRateLimit(cnt));
                        }
                        std::thread::sleep(BlockingRateLimiter::backoff_with_jitter(attempt + 1));
                        continue;
                    }
                    if matches!(status, 500 | 502 | 503 | 504) && attempt + 1 < max_attempts {
                        std::thread::sleep(BlockingRateLimiter::backoff_with_jitter(attempt));
                        continue;
                    }
                    self.limiter.record_success();
                    let raw_bytes = resp.bytes()?.to_vec();
                    if status != 200 {
                        let truncated: String = String::from_utf8_lossy(&raw_bytes)
                            .chars()
                            .take(300)
                            .collect();
                        return Err(ExnessClientError::Api {
                            status,
                            endpoint: operation_id.to_string(),
                            message: truncated,
                        });
                    }
                    let val: serde_json::Value =
                        serde_json::from_slice(&raw_bytes).map_err(|e| ExnessClientError::Api {
                            status,
                            endpoint: operation_id.to_string(),
                            message: format!("JSON decode error: {e}"),
                        })?;
                    return Ok((raw_bytes, val));
                }
                Err(err) => {
                    if attempt + 1 >= max_attempts {
                        return Err(ExnessClientError::Http(err));
                    }
                    std::thread::sleep(BlockingRateLimiter::backoff_with_jitter(attempt));
                }
            }
        }
        Err(ExnessClientError::RepeatedRateLimit(max_attempts))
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
        let path = format!(
            "/v1/market-data/accounts/{}/candles?instrument={}&timeframe={}&from={}&count={}&price_type=both",
            self.creds.account_id(),
            instrument,
            timeframe,
            from_iso_z,
            count
        );
        let (req_before, r429_before) = self.limiter.stats();
        let (raw_bytes, json) = self.signed_get_raw(ap, &path, "getCandleHistory")?;
        let (req_after, r429_after) = self.limiter.stats();
        Ok(ExnessCandlePage {
            path_and_query: path,
            raw_bytes,
            json,
            requests_made: req_after.saturating_sub(req_before),
            rate_limit_429_count: r429_after.saturating_sub(r429_before),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
