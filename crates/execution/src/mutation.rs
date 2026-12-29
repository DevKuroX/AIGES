//! Private single-attempt signed mutation transport for Exness Trader API (`P21-01`, `FR-BOT-22`).
//!
//! Every call to [`ExnessMutationClient::send_signed_mutation_once`] performs **at most one**
//! network request. It never retries on timeout, disconnect, HTTP 5xx, HTTP 429, response body
//! read failure, or any other failure; those cases return [`MutationOutcome::Unknown`] so the
//! caller reconciles instead of placing the order again (`ARCHITECTURE` 12.2 "Tidak ada retry
//! order"). A clear 4xx response (including HTTP 429 with a valid `code`/`error_message` body)
//! returns [`MutationOutcome::Rejected`]; HTTP 429 without a clear error body returns `Unknown`.
//!
//! The transport type and this module are private to `aiges-execution` (`pub(crate)`); only
//! [`MutationOutcome`] and [`MutationRequestError`] are re-exported. No Cargo feature gates this
//! visibility (`P21-01-A1`).

use std::time::Duration;

use aiges_data::providers::exness::ExnessCredentials;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use ed25519_dalek::{Signer, SigningKey};
use reqwest::blocking::Client as BlockingHttpClient;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE, USER_AGENT as HDR_USER_AGENT};
use reqwest::redirect::Policy;
use reqwest::Method;
use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;

pub(crate) const MUTATION_USER_AGENT: &str = "AIGES-Execution/0.1";
pub(crate) const DEFAULT_MUTATION_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const MIN_IDEMPOTENCY_KEY_LEN: usize = 5;
pub(crate) const MAX_IDEMPOTENCY_KEY_LEN: usize = 128;
#[cfg(test)]
pub(crate) const EMPTY_BODY_HASH: &str = "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU";

#[derive(Serialize)]
struct ExnDataPayload<'a> {
    api_key: &'a str,
    idempotency_key: &'a str,
    timestamp: i64,
    sign_version: u8,
    method: &'a str,
    path: &'a str,
    body_hash: &'a str,
}

struct SignedHeaders {
    api_key: String,
    idempotency_key: String,
    timestamp: String,
    sign_version: String,
    data: String,
    sign: String,
}

pub(crate) fn sha256_b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(bytes))
}

fn build_mutation_signed_headers(
    api_key: &str,
    signing_key: &SigningKey,
    method: &str,
    path_and_query: &str,
    body: &[u8],
    idempotency_key: &str,
    timestamp_ms: i64,
) -> SignedHeaders {
    let body_hash = sha256_b64url(body);
    let payload = ExnDataPayload {
        api_key,
        idempotency_key,
        timestamp: timestamp_ms,
        sign_version: 1u8,
        method,
        path: path_and_query,
        body_hash: &body_hash,
    };
    let raw_json = serde_json::to_vec(&payload).expect("static payload serialization");
    let data_b64 = URL_SAFE_NO_PAD.encode(&raw_json);
    let sig = signing_key.sign(&raw_json);
    let sign_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
    SignedHeaders {
        api_key: api_key.to_string(),
        idempotency_key: idempotency_key.to_string(),
        timestamp: timestamp_ms.to_string(),
        sign_version: "1".to_string(),
        data: data_b64,
        sign: sign_b64,
    }
}

/// Errors detected before any network request is attempted.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MutationRequestError {
    #[error("invalid idempotency key: must be 5..=128 characters from A-Z a-z 0-9 . _ - ~")]
    InvalidIdempotencyKey,
    #[error("invalid HTTP method for signed mutation (only POST, PATCH, DELETE are supported)")]
    InvalidMethod,
    #[error("invalid mutation path (must start with '/' and contain no whitespace or fragment)")]
    InvalidPath,
    #[error("invalid base URL for signed mutation (must start with https://)")]
    InvalidBaseUrl,
    #[error("invalid HTTP header value for signed mutation")]
    InvalidHeader,
    #[error("failed to build HTTP client for signed mutation")]
    HttpClientBuild,
}

/// Result of one mutation attempt. `Unknown` is never treated as failure by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutationOutcome {
    Accepted {
        operation_id: String,
        client_request_id: String,
    },
    Rejected {
        code: i32,
        message: String,
    },
    Unknown {
        reason: String,
    },
}

/// Validates an idempotency key against the Exness specification: 5..=128 characters
/// from `A-Z a-z 0-9 . _ - ~`. The caller supplies the key; the adapter never generates one.
pub(crate) fn validate_idempotency_key(key: &str) -> Result<(), MutationRequestError> {
    let len = key.len();
    if !(MIN_IDEMPOTENCY_KEY_LEN..=MAX_IDEMPOTENCY_KEY_LEN).contains(&len) {
        return Err(MutationRequestError::InvalidIdempotencyKey);
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'~'))
    {
        return Err(MutationRequestError::InvalidIdempotencyKey);
    }
    Ok(())
}

/// Validates an unsigned decimal integer identifier (spec `UInt64String`).
pub(crate) fn is_uint64_string(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 20 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    raw.parse::<u64>().is_ok()
}

/// Blocking HTTPS client that sends exactly one signed mutation per call.
pub(crate) struct ExnessMutationClient {
    creds: ExnessCredentials,
    http: BlockingHttpClient,
}

impl ExnessMutationClient {
    /// Production constructor. Uses the default mutation timeout and keeps no idle connections.
    pub(crate) fn new(creds: ExnessCredentials) -> Result<Self, MutationRequestError> {
        Self::build(creds, DEFAULT_MUTATION_TIMEOUT, None)
    }

    /// Test-only constructor with explicit timeout and extra root certificate.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn new_with_extra_root_cert_pem_and_timeout(
        creds: ExnessCredentials,
        root_cert_pem: &[u8],
        timeout: Duration,
    ) -> Result<Self, MutationRequestError> {
        Self::build(creds, timeout, Some(root_cert_pem))
    }

    fn build(
        creds: ExnessCredentials,
        timeout: Duration,
        extra_root_pem: Option<&[u8]>,
    ) -> Result<Self, MutationRequestError> {
        let mut builder = BlockingHttpClient::builder()
            .timeout(timeout)
            .connect_timeout(timeout.min(Duration::from_secs(10)))
            // One call = at most one network request. Disable redirect following and connection
            // reuse so reqwest/hyper cannot transparently resend on a stale pooled connection.
            .redirect(Policy::none())
            .pool_max_idle_per_host(0);
        if let Some(pem) = extra_root_pem {
            let cert = reqwest::Certificate::from_pem(pem)
                .map_err(|_| MutationRequestError::HttpClientBuild)?;
            builder = builder.add_root_certificate(cert);
        }
        let http = builder
            .build()
            .map_err(|_| MutationRequestError::HttpClientBuild)?;
        Ok(Self { creds, http })
    }

    /// Sends one signed mutation request to `base_url` + `path_and_query`.
    ///
    /// Validation errors return `Err` before any network call. Any transport failure,
    /// timeout, disconnect after send, 5xx response, broken body, or unexpected status
    /// returns `Ok(MutationOutcome::Unknown { .. })` without retrying.
    pub(crate) fn send_signed_mutation_once(
        &self,
        base_url: &str,
        method: &str,
        path_and_query: &str,
        body: &[u8],
        idempotency_key: &str,
    ) -> Result<MutationOutcome, MutationRequestError> {
        validate_idempotency_key(idempotency_key)?;
        let method_upper = match method {
            "POST" => "POST",
            "PATCH" => "PATCH",
            "DELETE" => "DELETE",
            _ => return Err(MutationRequestError::InvalidMethod),
        };
        if !path_and_query.starts_with('/')
            || path_and_query.contains('#')
            || path_and_query.bytes().any(|b| b <= 0x20 || b == 0x7f)
        {
            return Err(MutationRequestError::InvalidPath);
        }
        if !base_url.starts_with("https://") {
            return Err(MutationRequestError::InvalidBaseUrl);
        }

        let ts_ms = Utc::now().timestamp_millis();
        let signed = build_mutation_signed_headers(
            self.creds.api_key(),
            self.creds.signing_key(),
            method_upper,
            path_and_query,
            body,
            idempotency_key,
            ts_ms,
        );

        let mut headers = HeaderMap::new();
        headers.insert(
            HDR_USER_AGENT,
            HeaderValue::from_static(MUTATION_USER_AGENT),
        );
        for (name, value) in [
            ("EXN-API-KEY", signed.api_key.as_str()),
            ("EXN-IDEMPOTENCY-KEY", signed.idempotency_key.as_str()),
            ("EXN-TIMESTAMP", signed.timestamp.as_str()),
            ("EXN-SIGN-VERSION", signed.sign_version.as_str()),
            ("EXN-DATA", signed.data.as_str()),
            ("EXN-SIGN", signed.sign.as_str()),
        ] {
            let header_value =
                HeaderValue::from_str(value).map_err(|_| MutationRequestError::InvalidHeader)?;
            headers.insert(name, header_value);
        }
        if !body.is_empty() {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }

        let url = format!("{base_url}{path_and_query}");
        let method = match method_upper {
            "POST" => Method::POST,
            "PATCH" => Method::PATCH,
            "DELETE" => Method::DELETE,
            _ => unreachable!("validated above"),
        };
        let request = self
            .http
            .request(method, &url)
            .headers(headers)
            .body(body.to_vec());

        let response = match request.send() {
            Ok(resp) => resp,
            Err(err) => {
                return Ok(MutationOutcome::Unknown {
                    reason: transport_reason(&err).to_string(),
                })
            }
        };

        let status = response.status().as_u16();
        if status == 202 {
            let bytes = match response.bytes() {
                Ok(bytes) => bytes,
                Err(_) => {
                    return Ok(MutationOutcome::Unknown {
                        reason: "response body read failed".to_string(),
                    })
                }
            };
            return Ok(parse_ack(&bytes, idempotency_key));
        }
        if (400..500).contains(&status) {
            let bytes = match response.bytes() {
                Ok(bytes) => bytes,
                Err(_) => {
                    return Ok(MutationOutcome::Unknown {
                        reason: "response body read failed".to_string(),
                    })
                }
            };
            return Ok(parse_rejection(&bytes, &self.creds));
        }
        if status >= 500 {
            return Ok(MutationOutcome::Unknown {
                reason: format!("http {status}"),
            });
        }
        Ok(MutationOutcome::Unknown {
            reason: format!("unexpected http status {status}"),
        })
    }
}

fn transport_reason(err: &reqwest::Error) -> &'static str {
    if err.is_timeout() {
        "timeout"
    } else if err.is_connect() {
        "connection failed"
    } else if err.is_body() {
        "response body error"
    } else if err.is_request() {
        "request failed"
    } else {
        "transport error"
    }
}

fn parse_ack(bytes: &[u8], expected_key: &str) -> MutationOutcome {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return MutationOutcome::Unknown {
            reason: "invalid ACK body".to_string(),
        };
    };
    let Some(obj) = value.as_object() else {
        return MutationOutcome::Unknown {
            reason: "invalid ACK body".to_string(),
        };
    };
    if obj.get("status").and_then(|v| v.as_str()) != Some("accepted") {
        return MutationOutcome::Unknown {
            reason: "unexpected ACK status".to_string(),
        };
    }
    let Some(operation_id) = obj.get("operation_id").and_then(|v| v.as_str()) else {
        return MutationOutcome::Unknown {
            reason: "ACK missing operation_id".to_string(),
        };
    };
    if !is_uint64_string(operation_id) {
        return MutationOutcome::Unknown {
            reason: "ACK invalid operation_id".to_string(),
        };
    }
    let Some(client_request_id) = obj.get("client_request_id").and_then(|v| v.as_str()) else {
        return MutationOutcome::Unknown {
            reason: "ACK missing client_request_id".to_string(),
        };
    };
    if client_request_id != expected_key {
        return MutationOutcome::Unknown {
            reason: "ACK client_request_id mismatch".to_string(),
        };
    }
    MutationOutcome::Accepted {
        operation_id: operation_id.to_string(),
        client_request_id: client_request_id.to_string(),
    }
}

fn parse_rejection(bytes: &[u8], creds: &ExnessCredentials) -> MutationOutcome {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return MutationOutcome::Unknown {
            reason: "invalid error body".to_string(),
        };
    };
    let Some(obj) = value.as_object() else {
        return MutationOutcome::Unknown {
            reason: "invalid error body".to_string(),
        };
    };
    let Some(code) = obj
        .get("code")
        .and_then(|v| v.as_i64())
        .and_then(|c| i32::try_from(c).ok())
    else {
        return MutationOutcome::Unknown {
            reason: "error body missing code".to_string(),
        };
    };
    let Some(message) = obj.get("error_message").and_then(|v| v.as_str()) else {
        return MutationOutcome::Unknown {
            reason: "error body missing error_message".to_string(),
        };
    };
    if message.is_empty() {
        return MutationOutcome::Unknown {
            reason: "error body has empty error_message".to_string(),
        };
    }
    let mut redacted = message.replace(creds.account_id(), &creds.masked_account_id());
    if !creds.api_key().is_empty() {
        redacted = redacted.replace(creds.api_key(), "[REDACTED]");
    }
    let redacted: String = redacted.chars().take(300).collect();
    MutationOutcome::Rejected {
        code,
        message: redacted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn creds() -> ExnessCredentials {
        let mut map = HashMap::new();
        map.insert("EXN_APIKEY".to_string(), "exnsk-test-local".to_string());
        map.insert("EXN_PRIVATE_KEY".to_string(), "07".repeat(32));
        map.insert("EXN_DEMO_ACCOUNT_ID".to_string(), "123456".to_string());
        map.insert(
            "EXN_DISCOVERY_BASE_URL".to_string(),
            "https://example.invalid".to_string(),
        );
        ExnessCredentials::from_map(&map).unwrap()
    }

    #[test]
    fn idempotency_key_length_and_charset_are_validated() {
        assert!(validate_idempotency_key("abcde").is_ok());
        assert!(validate_idempotency_key(&"a".repeat(128)).is_ok());
        assert!(validate_idempotency_key("a.b_c-d~0").is_ok());
        for bad in [
            "abcd",
            &"a".repeat(129),
            "abc de",
            "abc/de",
            "abc:de",
            "abcdeé",
        ] {
            assert_eq!(
                validate_idempotency_key(bad),
                Err(MutationRequestError::InvalidIdempotencyKey),
                "key must be rejected: {bad:?}"
            );
        }
    }

    #[test]
    fn empty_body_hash_constant_matches_sha256_of_empty_bytes() {
        assert_eq!(sha256_b64url(b""), EMPTY_BODY_HASH);
    }

    #[test]
    fn ack_parser_requires_status_operation_id_and_echoed_key() {
        let ok =
            br#"{"status":"accepted","operation_id":"789","client_request_id":"order-key-0001"}"#;
        assert_eq!(
            parse_ack(ok, "order-key-0001"),
            MutationOutcome::Accepted {
                operation_id: "789".to_string(),
                client_request_id: "order-key-0001".to_string(),
            }
        );
        for bad in [
            &b"not json"[..],
            br#"{"status":"pending","operation_id":"1","client_request_id":"order-key-0001"}"#,
            br#"{"status":"accepted","client_request_id":"order-key-0001"}"#,
            br#"{"status":"accepted","operation_id":"x","client_request_id":"order-key-0001"}"#,
            br#"{"status":"accepted","operation_id":"789"}"#,
            br#"{"status":"accepted","operation_id":"789","client_request_id":"other-key"}"#,
        ] {
            assert!(matches!(
                parse_ack(bad, "order-key-0001"),
                MutationOutcome::Unknown { .. }
            ));
        }
    }

    #[test]
    fn rejection_parser_redacts_account_and_api_key() {
        let c = creds();
        let body = br#"{"code":3000,"error_message":"REQUEST_INVALID account 123456 key exnsk-test-local"}"#;
        let outcome = parse_rejection(body, &c);
        match outcome {
            MutationOutcome::Rejected { code, message } => {
                assert_eq!(code, 3000);
                assert!(!message.contains("123456"));
                assert!(!message.contains("exnsk-test-local"));
                assert!(message.contains("***3456"));
            }
            other => panic!("expected Rejected, got {other:?}"),
        }
        assert!(matches!(
            parse_rejection(b"{", &c),
            MutationOutcome::Unknown { .. }
        ));
        assert!(matches!(
            parse_rejection(br#"{"code":3000}"#, &c),
            MutationOutcome::Unknown { .. }
        ));
    }

    #[test]
    fn request_validation_rejects_bad_method_path_base_url_and_key_before_network() {
        let client = ExnessMutationClient::new(creds()).unwrap();
        let err = client
            .send_signed_mutation_once(
                "http://127.0.0.1:1",
                "POST",
                "/v1/x",
                b"{}",
                "order-key-0001",
            )
            .unwrap_err();
        assert_eq!(err, MutationRequestError::InvalidBaseUrl);
        let err = client
            .send_signed_mutation_once("https://127.0.0.1:1", "GET", "/v1/x", b"", "order-key-0001")
            .unwrap_err();
        assert_eq!(err, MutationRequestError::InvalidMethod);
        let err = client
            .send_signed_mutation_once(
                "https://127.0.0.1:1",
                "POST",
                "v1/x",
                b"{}",
                "order-key-0001",
            )
            .unwrap_err();
        assert_eq!(err, MutationRequestError::InvalidPath);
        let err = client
            .send_signed_mutation_once(
                "https://127.0.0.1:1",
                "POST",
                "/v1/x?y=1#frag",
                b"{}",
                "order-key-0001",
            )
            .unwrap_err();
        assert_eq!(err, MutationRequestError::InvalidPath);
        let err = client
            .send_signed_mutation_once("https://127.0.0.1:1", "POST", "/v1/x", b"{}", "bad key")
            .unwrap_err();
        assert_eq!(err, MutationRequestError::InvalidIdempotencyKey);
    }
}
