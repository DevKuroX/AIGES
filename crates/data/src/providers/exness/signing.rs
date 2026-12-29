//! Ed25519 request signing for Exness Trader API read and mutating endpoints.
//!
//! `sign_version` inside `EXN-DATA` JSON MUST be an integer (`1`), while the
//! `EXN-SIGN-VERSION` HTTP header carries `"1"`.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const USER_AGENT: &str = "AIGES-Data/0.1";
pub const SIGN_VERSION_HEADER: &str = "1";
pub const EMPTY_BODY_HASH: &str = "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU";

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

#[derive(Debug, Clone)]
pub struct SignedHeaders {
    pub api_key: String,
    pub idempotency_key: String,
    pub timestamp: String,
    pub sign_version: String,
    pub data: String,
    pub sign: String,
}

pub fn sha256_b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(bytes))
}

/// Builds the six `EXN-*` signing headers for any signed request.
///
/// `method` is uppercase (`GET`, `POST`, `PATCH`, `DELETE`); `path_and_query`
/// is the exact request target as transmitted; `body_hash` is the SHA-256 of
/// the exact request body bytes (empty body for GET/DELETE).
fn build_signed_headers_inner(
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
        sign_version: SIGN_VERSION_HEADER.to_string(),
        data: data_b64,
        sign: sign_b64,
    }
}

/// Builds the six `EXN-*` signing headers for a read-only GET request.
pub fn build_get_signed_headers(
    api_key: &str,
    signing_key: &SigningKey,
    path_and_query: &str,
    timestamp_ms: i64,
) -> SignedHeaders {
    let body_hash = sha256_b64url(b"");
    debug_assert_eq!(body_hash, EMPTY_BODY_HASH);
    build_signed_headers_inner(
        api_key,
        signing_key,
        "GET",
        path_and_query,
        b"",
        "",
        timestamp_ms,
    )
}

/// Builds the six `EXN-*` signing headers for a mutating request
/// (`POST`, `PATCH`, `DELETE`) with a caller-supplied idempotency key.
pub fn build_mutation_signed_headers(
    api_key: &str,
    signing_key: &SigningKey,
    method: &str,
    path_and_query: &str,
    body: &[u8],
    idempotency_key: &str,
    timestamp_ms: i64,
) -> SignedHeaders {
    build_signed_headers_inner(
        api_key,
        signing_key,
        method,
        path_and_query,
        body,
        idempotency_key,
        timestamp_ms,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier};

    #[test]
    fn ed25519_get_signature_uses_integer_sign_version_and_verifies() {
        let sk = SigningKey::from_bytes(&[11u8; 32]);
        let hdrs = build_get_signed_headers(
            "exnsk-test",
            &sk,
            "/v1/trading/access-point?account_id=1",
            1_766_000_000_000,
        );
        let raw = URL_SAFE_NO_PAD.decode(&hdrs.data).unwrap();
        let sig_bytes = URL_SAFE_NO_PAD.decode(&hdrs.sign).unwrap();
        let sig = Signature::from_slice(&sig_bytes).unwrap();
        sk.verifying_key().verify(&raw, &sig).unwrap();

        let parsed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(parsed["method"], "GET");
        assert_eq!(parsed["sign_version"], 1);
        assert_eq!(parsed["body_hash"], EMPTY_BODY_HASH);
    }

    #[test]
    fn mutation_signature_hashes_body_and_signs_exact_path_and_query() {
        let sk = SigningKey::from_bytes(&[12u8; 32]);
        let body = br#"{"instrument":"EURUSD","side":"buy","volume":"0.01"}"#;
        let hdrs = build_mutation_signed_headers(
            "exnsk-test",
            &sk,
            "POST",
            "/v1/trading/accounts/123456/positions?x=1",
            body,
            "order-key-0001",
            1_766_000_000_123,
        );
        let raw = URL_SAFE_NO_PAD.decode(&hdrs.data).unwrap();
        let sig_bytes = URL_SAFE_NO_PAD.decode(&hdrs.sign).unwrap();
        let sig = Signature::from_slice(&sig_bytes).unwrap();
        sk.verifying_key().verify(&raw, &sig).unwrap();

        let parsed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(parsed["method"], "POST");
        assert_eq!(parsed["idempotency_key"], "order-key-0001");
        assert_eq!(parsed["path"], "/v1/trading/accounts/123456/positions?x=1");
        assert_eq!(parsed["body_hash"], sha256_b64url(body));
        assert_eq!(hdrs.idempotency_key, "order-key-0001");
        assert_eq!(hdrs.timestamp, "1766000000123");
    }
}
