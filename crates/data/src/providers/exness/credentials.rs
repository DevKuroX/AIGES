//! Exness API credentials container (secret-redacted `Debug`, injected from worker layer).
//!
//! OS secret storage (`keyring`) lives in `apps/worker` (ADR-035 desktop Windows); this
//! module only parses and validates already-loaded credential payloads without touching
//! the OS credential store or printing any secret material.

use std::collections::HashMap;
use std::fmt;

use base64::engine::general_purpose::{STANDARD as BASE64_STD, URL_SAFE_NO_PAD};
use base64::Engine;
use ed25519_dalek::pkcs8::DecodePrivateKey;
use ed25519_dalek::SigningKey;
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CredentialError {
    #[error("failed to decode credential payload (invalid Base64 or JSON)")]
    PayloadDecode,
    #[error("missing required credential field: {0}")]
    MissingField(&'static str),
    #[error("invalid account_id (must be non-empty unsigned integer)")]
    InvalidAccountId,
    #[error("invalid discovery_base_url (must be https:// or bare domain; http:// rejected)")]
    InvalidDiscoveryUrl,
    #[error("invalid Ed25519 private key: {0}")]
    InvalidPrivateKey(&'static str),
}

#[derive(Clone)]
pub struct ExnessCredentials {
    api_key: String,
    signing_key: SigningKey,
    key_format: &'static str,
    account_id: String,
    discovery_base_url: String,
}

impl fmt::Debug for ExnessCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExnessCredentials")
            .field("api_key", &"[REDACTED]")
            .field("signing_key", &"[REDACTED]")
            .field("key_format", &self.key_format)
            .field("account_id_masked", &self.masked_account_id())
            .field("discovery_base_url", &self.discovery_base_url)
            .finish()
    }
}

impl ExnessCredentials {
    pub fn from_encoded_payload(raw: &str) -> Result<Self, CredentialError> {
        let trimmed = raw.trim();
        let json_str = if trimmed.starts_with('{') {
            trimmed.to_string()
        } else {
            let decoded = BASE64_STD
                .decode(trimmed)
                .map_err(|_| CredentialError::PayloadDecode)?;
            String::from_utf8(decoded).map_err(|_| CredentialError::PayloadDecode)?
        };
        let map: HashMap<String, String> =
            serde_json::from_str(&json_str).map_err(|_| CredentialError::PayloadDecode)?;
        Self::from_map(&map)
    }

    pub fn from_map(map: &HashMap<String, String>) -> Result<Self, CredentialError> {
        let pick = |names: &[&str]| -> Option<String> {
            for &n in names {
                if let Some(v) = map.get(n) {
                    let s = v.trim();
                    if !s.is_empty() {
                        return Some(s.to_string());
                    }
                }
            }
            None
        };

        let api_key = pick(&["EXN_DEMO_API_KEY", "EXN_API_KEY", "EXN_APIKEY"])
            .ok_or(CredentialError::MissingField("EXN_APIKEY"))?;
        let raw_key = pick(&["EXN_DEMO_PRIVATE_KEY", "EXN_PRIVATE_KEY", "EXN_PUB_KEY"])
            .ok_or(CredentialError::MissingField("EXN_PRIVATE_KEY/EXN_PUB_KEY"))?;
        let account_id = pick(&["EXN_DEMO_ACCOUNT_ID", "EXN_ACCOUNT_ID"])
            .ok_or(CredentialError::MissingField("EXN_DEMO_ACCOUNT_ID"))?;
        let discovery_raw = pick(&["EXN_DISCOVERY_BASE_URL", "DISCOVERY_BASE_URL"])
            .ok_or(CredentialError::MissingField("EXN_DISCOVERY_BASE_URL"))?;

        if account_id.is_empty() || account_id.parse::<u64>().is_err() {
            return Err(CredentialError::InvalidAccountId);
        }

        let raw_url = discovery_raw.trim().trim_end_matches('/');
        if raw_url.is_empty()
            || raw_url.starts_with("http://")
            || raw_url.contains(char::is_whitespace)
        {
            return Err(CredentialError::InvalidDiscoveryUrl);
        }
        let discovery_base_url = if raw_url.starts_with("https://") {
            raw_url.to_string()
        } else if raw_url.contains('.') && !raw_url.contains("://") {
            format!("https://{raw_url}")
        } else {
            return Err(CredentialError::InvalidDiscoveryUrl);
        };

        let (signing_key, key_format) = parse_ed25519_key(&raw_key)?;
        Ok(Self {
            api_key,
            signing_key,
            key_format,
            account_id,
            discovery_base_url,
        })
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn signing_key(&self) -> &SigningKey {
        &self.signing_key
    }

    pub fn key_format(&self) -> &'static str {
        self.key_format
    }

    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    pub fn discovery_base_url(&self) -> &str {
        &self.discovery_base_url
    }

    pub fn masked_account_id(&self) -> String {
        let len = self.account_id.len();
        if len <= 4 {
            "****".to_string()
        } else {
            format!("***{}", &self.account_id[len - 4..])
        }
    }
}

fn parse_ed25519_key(raw: &str) -> Result<(SigningKey, &'static str), CredentialError> {
    let trimmed = raw.trim().replace("\\n", "\n");
    if trimmed.contains("BEGIN PRIVATE KEY") {
        let b64_body: String = trimmed
            .lines()
            .filter(|l| !l.trim().starts_with("-----"))
            .map(str::trim)
            .collect();
        let der = BASE64_STD
            .decode(b64_body)
            .map_err(|_| CredentialError::InvalidPrivateKey("invalid PKCS#8 PEM base64"))?;
        let sk = SigningKey::from_pkcs8_der(&der)
            .map_err(|_| CredentialError::InvalidPrivateKey("invalid PKCS#8 PEM"))?;
        return Ok((sk, "pkcs8_pem"));
    }

    // Hex-encoded 32-byte seed or 64-byte (seed || pubkey)
    let compact = trimmed.trim_start_matches("0x");
    if compact.len() == 128 && compact.bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes =
            hex::decode(compact).map_err(|_| CredentialError::InvalidPrivateKey("hex decode"))?;
        let seed: [u8; 32] = bytes[0..32]
            .try_into()
            .map_err(|_| CredentialError::InvalidPrivateKey("seed slice"))?;
        return Ok((
            SigningKey::from_bytes(&seed),
            "exness_hex_128_seed_plus_pub",
        ));
    }
    if compact.len() == 64 && compact.bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes =
            hex::decode(compact).map_err(|_| CredentialError::InvalidPrivateKey("hex decode"))?;
        let seed: [u8; 32] = bytes
            .try_into()
            .map_err(|_| CredentialError::InvalidPrivateKey("seed slice"))?;
        return Ok((SigningKey::from_bytes(&seed), "raw_hex_64_seed"));
    }

    // Base64 (standard or URL-safe) PKCS#8 DER or raw 32/64 bytes
    let decoded = BASE64_STD
        .decode(&trimmed)
        .or_else(|_| URL_SAFE_NO_PAD.decode(&trimmed))
        .map_err(|_| CredentialError::InvalidPrivateKey("unrecognized key encoding"))?;
    if decoded.len() == 32 {
        let seed: [u8; 32] = decoded
            .try_into()
            .map_err(|_| CredentialError::InvalidPrivateKey("seed slice"))?;
        return Ok((SigningKey::from_bytes(&seed), "raw_base64_32"));
    }
    if decoded.len() == 64 {
        let seed: [u8; 32] = decoded[0..32]
            .try_into()
            .map_err(|_| CredentialError::InvalidPrivateKey("seed slice"))?;
        return Ok((SigningKey::from_bytes(&seed), "raw_base64_64"));
    }
    let sk = SigningKey::from_pkcs8_der(&decoded)
        .map_err(|_| CredentialError::InvalidPrivateKey("invalid PKCS#8 DER"))?;
    Ok((sk, "pkcs8_der_base64"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_secrets_and_rejects_http_discovery() {
        let seed = [7u8; 32];
        let sk = SigningKey::from_bytes(&seed);
        let mut combined = [0u8; 64];
        combined[..32].copy_from_slice(&seed);
        combined[32..].copy_from_slice(sk.verifying_key().as_bytes());
        let hex128 = hex::encode(combined);

        let mut map = HashMap::new();
        map.insert("EXN_APIKEY".into(), "exnsk-super-secret-value".into());
        map.insert("EXN_PUB_KEY".into(), hex128.clone());
        map.insert("EXN_DEMO_ACCOUNT_ID".into(), "123456789".into());
        map.insert(
            "EXN_DISCOVERY_BASE_URL".into(),
            "api.example.invalid".into(),
        );

        let creds = ExnessCredentials::from_map(&map).expect("valid creds");
        assert_eq!(creds.discovery_base_url(), "https://api.example.invalid");
        assert_eq!(creds.masked_account_id(), "***6789");

        let dbg = format!("{creds:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("exnsk-super-secret-value"));
        assert!(!dbg.contains(&hex128));
        assert!(!dbg.contains("123456789"));

        map.insert(
            "EXN_DISCOVERY_BASE_URL".into(),
            "http://api.example.invalid".into(),
        );
        assert_eq!(
            ExnessCredentials::from_map(&map).unwrap_err(),
            CredentialError::InvalidDiscoveryUrl
        );
    }
}
