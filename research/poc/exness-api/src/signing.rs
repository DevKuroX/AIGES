use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const USER_AGENT: &str = "AIGES-PoC05/0.1";
pub const SIGN_VERSION: &str = "1";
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

pub struct SignedHeaders {
    pub api_key: String,
    pub idempotency_key: String,
    pub timestamp: String,
    pub sign_version: String,
    pub data: String,
    pub sign: String,
}

pub fn sha256_b64url(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    URL_SAFE_NO_PAD.encode(digest)
}

/// Build the six `EXN-*` signing headers for a read-only GET or WebSocket handshake.
/// `path_and_query` must be exact as transmitted on the wire (starting with `/`).
pub fn build_get_signed_headers(
    api_key: &str,
    signing_key: &SigningKey,
    path_and_query: &str,
    timestamp_ms: i64,
) -> SignedHeaders {
    let body_hash = sha256_b64url(b"");
    debug_assert_eq!(body_hash, EMPTY_BODY_HASH);

    let payload = ExnDataPayload {
        api_key,
        idempotency_key: "",
        timestamp: timestamp_ms,
        sign_version: 1,
        method: "GET",
        path: path_and_query,
        body_hash: &body_hash,
    };
    let raw_json = serde_json::to_vec(&payload).expect("static payload serialization");
    let data_b64 = URL_SAFE_NO_PAD.encode(&raw_json);
    let sig = signing_key.sign(&raw_json);
    let sign_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());

    SignedHeaders {
        api_key: api_key.to_string(),
        idempotency_key: String::new(),
        timestamp: timestamp_ms.to_string(),
        sign_version: SIGN_VERSION.to_string(),
        data: data_b64,
        sign: sign_b64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier};

    #[test]
    fn empty_body_hash_matches_exness_spec() {
        assert_eq!(sha256_b64url(b""), EMPTY_BODY_HASH);
    }

    #[test]
    fn signature_verifies_against_decoded_exn_data_bytes() {
        let sk = SigningKey::from_bytes(&[42u8; 32]);
        let hdrs = build_get_signed_headers(
            "exnsk-test",
            &sk,
            "/v1/trading/access-point?account_id=123456",
            1_765_000_000_000,
        );
        let raw_data = URL_SAFE_NO_PAD.decode(&hdrs.data).expect("valid b64url");
        let sig_bytes = URL_SAFE_NO_PAD
            .decode(&hdrs.sign)
            .expect("valid sig b64url");
        let sig = Signature::from_slice(&sig_bytes).expect("64-byte sig");
        sk.verifying_key()
            .verify(&raw_data, &sig)
            .expect("Ed25519 signature must verify over raw JSON bytes");

        let parsed: serde_json::Value = serde_json::from_slice(&raw_data).expect("json");
        assert_eq!(parsed["method"], "GET");
        assert_eq!(parsed["idempotency_key"], "");
        assert_eq!(parsed["body_hash"], EMPTY_BODY_HASH);
        assert_eq!(parsed["sign_version"], 1);
    }
}
