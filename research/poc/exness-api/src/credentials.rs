use std::collections::HashMap;
use std::fmt;

use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use ed25519_dalek::pkcs8::DecodePrivateKey;
use ed25519_dalek::SigningKey;
use keyring::Entry;
use thiserror::Error;

pub const CREDENTIAL_TARGET: &str = "AIGES/exness-demo";
pub const CREDENTIAL_SERVICE: &str = "AIGES";
pub const CREDENTIAL_USER: &str = "exness-demo";

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("failed to read Windows Credential Manager target '{CREDENTIAL_TARGET}': {0}")]
    Keyring(String),
    #[error("failed to decode credential payload (invalid Base64 or JSON)")]
    PayloadDecode,
    #[error("missing required credential field: {0}")]
    MissingField(&'static str),
    #[error("invalid account_id (must be non-empty uint64 decimal)")]
    InvalidAccountId,
    #[error("invalid discovery_base_url (must start with https://)")]
    InvalidDiscoveryUrl,
    #[error("invalid Ed25519 private key: {0}")]
    InvalidPrivateKey(&'static str),
}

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
    pub fn load_from_windows_credential_manager() -> Result<Self, CredentialError> {
        let entry = Entry::new_with_target(CREDENTIAL_TARGET, CREDENTIAL_SERVICE, CREDENTIAL_USER)
            .map_err(|e| CredentialError::Keyring(e.to_string()))?;
        let raw = entry
            .get_password()
            .map_err(|e| CredentialError::Keyring(e.to_string()))?;
        Self::from_encoded_payload(&raw)
    }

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
        let discovery_base_url = pick(&["EXN_DISCOVERY_BASE_URL", "DISCOVERY_BASE_URL"])
            .ok_or(CredentialError::MissingField("EXN_DISCOVERY_BASE_URL"))?;

        if account_id.is_empty() || account_id.parse::<u64>().is_err() {
            return Err(CredentialError::InvalidAccountId);
        }
        let raw_url = discovery_base_url.trim().trim_end_matches('/');
        if raw_url.is_empty()
            || raw_url.starts_with("http://")
            || raw_url.contains(char::is_whitespace)
        {
            return Err(CredentialError::InvalidDiscoveryUrl);
        }
        let discovery_base_url = if raw_url.starts_with("https://") {
            raw_url.to_string()
        } else if raw_url.contains('.') {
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

    pub fn masked_account_id(&self) -> String {
        let len = self.account_id.len();
        if len <= 4 {
            "***".to_string()
        } else {
            format!("***{}", &self.account_id[len - 4..])
        }
    }

    pub fn discovery_base_url(&self) -> &str {
        &self.discovery_base_url
    }
}

pub fn parse_ed25519_key(raw: &str) -> Result<(SigningKey, &'static str), CredentialError> {
    let trimmed = raw.trim();
    if trimmed.contains("BEGIN PRIVATE KEY") {
        let b64: String = trimmed
            .lines()
            .filter(|l| !l.trim().starts_with("-----"))
            .map(str::trim)
            .collect();
        let der = BASE64_STD
            .decode(b64)
            .map_err(|_| CredentialError::InvalidPrivateKey("invalid PKCS#8 PEM base64"))?;
        let key = SigningKey::from_pkcs8_der(&der)
            .map_err(|_| CredentialError::InvalidPrivateKey("invalid PKCS#8 DER"))?;
        return Ok((key, "pkcs8_pem"));
    }

    if trimmed.len() == 128 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes =
            hex::decode(trimmed).map_err(|_| CredentialError::InvalidPrivateKey("bad hex"))?;
        let seed: [u8; 32] = bytes[0..32]
            .try_into()
            .map_err(|_| CredentialError::InvalidPrivateKey("seed length"))?;
        let embedded_pub: [u8; 32] = bytes[32..64]
            .try_into()
            .map_err(|_| CredentialError::InvalidPrivateKey("pub length"))?;
        let key = SigningKey::from_bytes(&seed);
        if key.verifying_key().to_bytes() != embedded_pub {
            return Err(CredentialError::InvalidPrivateKey(
                "derived public key does not match embedded 32-byte public suffix",
            ));
        }
        return Ok((key, "exness_hex_128_seed_plus_pub"));
    }

    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes =
            hex::decode(trimmed).map_err(|_| CredentialError::InvalidPrivateKey("bad hex"))?;
        let seed: [u8; 32] = bytes[0..32]
            .try_into()
            .map_err(|_| CredentialError::InvalidPrivateKey("seed length"))?;
        return Ok((SigningKey::from_bytes(&seed), "raw_hex_64_seed"));
    }

    Err(CredentialError::InvalidPrivateKey(
        "unrecognized key format (expected 128-char hex, 64-char hex, or PKCS#8 PEM)",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_128_char_hex_and_verifies_pubkey() {
        let seed = [7u8; 32];
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let mut combined = Vec::with_capacity(64);
        combined.extend_from_slice(&seed);
        combined.extend_from_slice(&pk);
        let hex_key = hex::encode(combined);

        let (parsed, fmt) = parse_ed25519_key(&hex_key).expect("should parse");
        assert_eq!(fmt, "exness_hex_128_seed_plus_pub");
        assert_eq!(parsed.verifying_key().to_bytes(), pk);
    }

    #[test]
    fn rejects_mismatched_pubkey_suffix() {
        let seed = [7u8; 32];
        let wrong_pk = [0u8; 32];
        let mut combined = Vec::with_capacity(64);
        combined.extend_from_slice(&seed);
        combined.extend_from_slice(&wrong_pk);
        let hex_key = hex::encode(combined);

        assert!(parse_ed25519_key(&hex_key).is_err());
    }

    #[test]
    fn debug_redacts_all_secrets() {
        let seed = [9u8; 32];
        let sk = SigningKey::from_bytes(&seed);
        let mut combined = Vec::with_capacity(64);
        combined.extend_from_slice(&seed);
        combined.extend_from_slice(&sk.verifying_key().to_bytes());
        let mut map = HashMap::new();
        map.insert("EXN_APIKEY".into(), "exnsk-super-secret-value".into());
        map.insert("EXN_PUB_KEY".into(), hex::encode(combined));
        map.insert("EXN_DEMO_ACCOUNT_ID".into(), "1234567890".into());
        map.insert(
            "EXN_DISCOVERY_BASE_URL".into(),
            "https://api.example.test".into(),
        );
        let creds = ExnessCredentials::from_map(&map).expect("valid");
        let dbg = format!("{creds:?}");
        assert!(!dbg.contains("exnsk-super-secret-value"));
        assert!(!dbg.contains("1234567890"));
        assert!(dbg.contains("[REDACTED]"));
        assert!(dbg.contains("***7890"));
    }
}
