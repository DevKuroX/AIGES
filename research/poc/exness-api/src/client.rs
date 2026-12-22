use std::time::Duration;

use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT as HDR_USER_AGENT};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::credentials::ExnessCredentials;
use crate::rate_limiter::{DynamicRateLimiter, DEFAULT_HEADROOM};
use crate::signing::{build_get_signed_headers, USER_AGENT};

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
        "REAL ACCOUNT REJECTED: PoC-05 is strictly restricted to DEMO accounts (is_demo=true)"
    )]
    RealAccountRejected,
    #[error("aborted due to repeated HTTP 429 rate-limit responses ({0} consecutive)")]
    RepeatedRateLimit(u32),
    #[error("missing expected field '{0}' in API response")]
    MissingField(&'static str),
    #[error("invalid access point URL returned by discovery")]
    InvalidAccessPoint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountSummary {
    pub account_id_masked: String,
    pub is_demo: bool,
    pub account_type: String,
    pub stream_id: String,
    pub create_date: String,
    pub currency: Option<String>,
    pub leverage: Option<serde_json::Value>,
    pub execution_mode: Option<String>,
    pub margin_call: Option<serde_json::Value>,
    pub stop_out: Option<serde_json::Value>,
    pub raw_settings_keys: Vec<String>,
}

pub struct ExnessReadOnlyClient {
    creds: ExnessCredentials,
    http: reqwest::Client,
    limiter: DynamicRateLimiter,
    access_point: Option<String>,
}

impl ExnessReadOnlyClient {
    pub fn new(creds: ExnessCredentials) -> Result<Self, ExnessClientError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            creds,
            http,
            limiter: DynamicRateLimiter::new(DEFAULT_HEADROOM),
            access_point: None,
        })
    }

    pub fn credentials(&self) -> &ExnessCredentials {
        &self.creds
    }

    pub fn access_point(&self) -> Option<&str> {
        self.access_point.as_deref()
    }

    /// Returns `(total_requests, total_429_responses)` observed by this client's limiter.
    pub async fn stats(&self) -> (u64, u64) {
        self.limiter.stats().await
    }

    /// Signed GET request (strictly read-only; no POST/PATCH/DELETE methods exist in this client).
    async fn signed_get_json(
        &self,
        base_url: &str,
        path_and_query: &str,
        operation_id: &str,
    ) -> Result<serde_json::Value, ExnessClientError> {
        let url = format!("{base_url}{path_and_query}");
        let max_attempts = 5u32;
        let mut auth_1001_retried = 0u32;

        for attempt in 0..max_attempts {
            self.limiter.acquire(operation_id).await;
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
                HeaderValue::from_str(&signed.api_key).expect("valid header"),
            );
            headers.insert(
                "EXN-IDEMPOTENCY-KEY",
                HeaderValue::from_str(&signed.idempotency_key).expect("valid header"),
            );
            headers.insert(
                "EXN-TIMESTAMP",
                HeaderValue::from_str(&signed.timestamp).expect("valid header"),
            );
            headers.insert(
                "EXN-SIGN-VERSION",
                HeaderValue::from_str(&signed.sign_version).expect("valid header"),
            );
            headers.insert(
                "EXN-DATA",
                HeaderValue::from_str(&signed.data).expect("valid header"),
            );
            headers.insert(
                "EXN-SIGN",
                HeaderValue::from_str(&signed.sign).expect("valid header"),
            );

            let resp = self.http.get(&url).headers(headers).send().await;
            match resp {
                Ok(r) => {
                    let status = r.status().as_u16();
                    if status == 429 {
                        eprintln!(
                            "[PoC-05] HTTP 429 on {operation_id} (attempt {})",
                            attempt + 1
                        );
                        let (cnt, abort) = self.limiter.record_429_and_should_abort().await;
                        if abort || attempt + 1 >= max_attempts {
                            return Err(ExnessClientError::RepeatedRateLimit(cnt));
                        }
                        tokio::time::sleep(DynamicRateLimiter::backoff_with_jitter(attempt + 1))
                            .await;
                        continue;
                    }
                    if matches!(status, 500 | 502 | 503 | 504) && attempt + 1 < max_attempts {
                        tokio::time::sleep(DynamicRateLimiter::backoff_with_jitter(attempt)).await;
                        continue;
                    }
                    let body_text = r.text().await?;
                    if status == 401 && auth_1001_retried < 1 {
                        let is_1001 = serde_json::from_str::<serde_json::Value>(&body_text)
                            .ok()
                            .and_then(|v| v.get("code").and_then(|c| c.as_i64()))
                            == Some(1001);
                        if is_1001 {
                            auth_1001_retried += 1;
                            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                            continue;
                        }
                    }
                    self.limiter.record_success().await;
                    if status != 200 {
                        let truncated: String = body_text.chars().take(300).collect();
                        return Err(ExnessClientError::Api {
                            status,
                            endpoint: operation_id.to_string(),
                            message: truncated,
                        });
                    }
                    let val: serde_json::Value =
                        serde_json::from_str(&body_text).map_err(|e| ExnessClientError::Api {
                            status,
                            endpoint: operation_id.to_string(),
                            message: format!("JSON decode error: {e}"),
                        })?;
                    return Ok(val);
                }
                Err(err) => {
                    if attempt + 1 >= max_attempts {
                        return Err(ExnessClientError::Http(err));
                    }
                    tokio::time::sleep(DynamicRateLimiter::backoff_with_jitter(attempt)).await;
                }
            }
        }
        Err(ExnessClientError::RepeatedRateLimit(max_attempts))
    }

    pub async fn discover_access_point(&mut self) -> Result<String, ExnessClientError> {
        let path = format!(
            "/v1/trading/access-point?account_id={}",
            self.creds.account_id()
        );
        let val = self
            .signed_get_json(self.creds.discovery_base_url(), &path, "getAccessPoint")
            .await?;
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

    /// Fetch account details and strictly reject non-demo accounts (fail-closed).
    pub async fn verify_demo_account(&self) -> Result<AccountSummary, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/account",
            self.creds.account_id()
        );
        let val = self.signed_get_json(ap, &path, "getAccountDetails").await?;
        account_summary_from_json(&val, self.creds.masked_account_id())
    }
}

/// Pure, unit-tested conversion of `getAccountDetails` JSON into an [`AccountSummary`].
/// Fails closed through [`enforce_demo_flag`] before any field is read, so the
/// real-account guard on the actual call path is covered by tests.
pub fn account_summary_from_json(
    val: &serde_json::Value,
    account_id_masked: String,
) -> Result<AccountSummary, ExnessClientError> {
    enforce_demo_flag(val)?;
    let is_demo = true;
    let settings = val.get("settings");
    let raw_settings_keys = settings
        .and_then(|s| s.as_object())
        .map(|o| {
            let mut ks: Vec<String> = o.keys().cloned().collect();
            ks.sort();
            ks
        })
        .unwrap_or_default();

    Ok(AccountSummary {
        account_id_masked,
        is_demo,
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
            .map(|s| s.to_string()),
        leverage: settings.and_then(|s| s.get("leverage")).cloned(),
        execution_mode: settings
            .and_then(|s| s.get("execution_mode"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        margin_call: settings.and_then(|s| s.get("margin_call")).cloned(),
        stop_out: settings
            .and_then(|s| s.get("stop_out").or_else(|| s.get("stopout")))
            .cloned(),
        raw_settings_keys,
    })
}

impl ExnessReadOnlyClient {
    pub async fn get_and_apply_limits(&self) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/limits",
            self.creds.account_id()
        );
        let val = self.signed_get_json(ap, &path, "getLimits").await?;
        self.limiter.configure_from_limits_json(&val).await;
        Ok(val)
    }

    pub async fn get_available_instruments(&self) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/instruments",
            self.creds.account_id()
        );
        self.signed_get_json(ap, &path, "getAvailableInstrumentList")
            .await
    }

    pub async fn get_instrument_condition(
        &self,
        instrument: &str,
    ) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/configuration/accounts/{}/instruments/{}/conditions",
            self.creds.account_id(),
            instrument
        );
        self.signed_get_json(ap, &path, "getInstrumentCondition")
            .await
    }

    pub async fn get_snapshot(&self) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!("/v1/trading/accounts/{}/snapshot", self.creds.account_id());
        self.signed_get_json(ap, &path, "getTradingStateSnapshot")
            .await
    }

    pub async fn get_candles_from_count(
        &self,
        instrument: &str,
        timeframe: &str,
        from_iso_z: &str,
        count: i64,
        price_type: &str,
    ) -> Result<serde_json::Value, ExnessClientError> {
        let ap = self.require_ap()?;
        let path = format!(
            "/v1/market-data/accounts/{}/candles?instrument={}&timeframe={}&from={}&count={}&price_type={}",
            self.creds.account_id(),
            instrument,
            timeframe,
            from_iso_z,
            count,
            price_type
        );
        self.signed_get_json(ap, &path, "getCandleHistory").await
    }
}

/// Pure helper used by unit tests to ensure real accounts are rejected.
pub fn enforce_demo_flag(account_json: &serde_json::Value) -> Result<(), ExnessClientError> {
    match account_json.get("is_demo").and_then(|v| v.as_bool()) {
        Some(true) => Ok(()),
        Some(false) => Err(ExnessClientError::RealAccountRejected),
        None => Err(ExnessClientError::MissingField("is_demo")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_real_or_missing_demo_flag() {
        assert!(enforce_demo_flag(&json!({"is_demo": true})).is_ok());
        assert!(matches!(
            enforce_demo_flag(&json!({"is_demo": false})),
            Err(ExnessClientError::RealAccountRejected)
        ));
        assert!(matches!(
            enforce_demo_flag(&json!({"account_type": "Standard"})),
            Err(ExnessClientError::MissingField("is_demo"))
        ));
    }

    #[test]
    fn account_summary_path_rejects_real_or_missing_demo_flag() {
        let real =
            json!({"is_demo": false, "account_type": "Standard", "settings": {"currency": "USD"}});
        assert!(matches!(
            account_summary_from_json(&real, "***0000".into()),
            Err(ExnessClientError::RealAccountRejected)
        ));
        let missing = json!({"account_type": "Standard"});
        assert!(matches!(
            account_summary_from_json(&missing, "***0000".into()),
            Err(ExnessClientError::MissingField("is_demo"))
        ));
        let demo = json!({"is_demo": true, "account_type": "Standard", "settings": {"currency": "IDR", "leverage": 2000}});
        let summary = account_summary_from_json(&demo, "***0000".into()).expect("demo accepted");
        assert!(summary.is_demo);
        assert_eq!(summary.account_id_masked, "***0000");
        assert_eq!(summary.currency.as_deref(), Some("IDR"));
    }
}
