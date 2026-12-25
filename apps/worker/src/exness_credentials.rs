//! Loader for Exness DEMO credentials.
//!
//! - Windows: Windows Credential Manager (`AIGES/exness-demo`, ADR-035).
//! - Linux: `~/.config/aiges/exness-demo.env`, a plain file outside the repository (K-33, demo
//!   only). Storage of real-account secrets on a server stays open (`TO-02`).
//!
//! Errors name the file, line, or missing field, never a value. The account itself is still
//! verified as demo against the provider before any use (`verify_demo_account`).

use aiges_data::providers::exness::ExnessCredentials;

pub const CREDENTIAL_TARGET: &str = "AIGES/exness-demo";
pub const CREDENTIAL_SERVICE: &str = "AIGES";
pub const CREDENTIAL_USER: &str = "exness-demo";

#[cfg(windows)]
pub fn load_exness_demo_credentials() -> Result<ExnessCredentials, String> {
    let entry =
        keyring::Entry::new_with_target(CREDENTIAL_TARGET, CREDENTIAL_SERVICE, CREDENTIAL_USER)
            .map_err(|e| {
                format!(
                    "failed to open Windows Credential Manager target '{CREDENTIAL_TARGET}': {e}"
                )
            })?;
    let raw = entry.get_password().map_err(|e| {
        format!("failed to read Windows Credential Manager target '{CREDENTIAL_TARGET}': {e}")
    })?;
    ExnessCredentials::from_encoded_payload(&raw)
        .map_err(|e| format!("invalid credential bundle in '{CREDENTIAL_TARGET}': {e}"))
}

#[cfg(unix)]
pub fn load_exness_demo_credentials() -> Result<ExnessCredentials, String> {
    let path = demo_file::path_from(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )?;
    demo_file::load(&path)
}

#[cfg(unix)]
mod demo_file {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use aiges_data::providers::exness::ExnessCredentials;

    /// `$XDG_CONFIG_HOME/aiges/exness-demo.env`, or the same under `$HOME/.config`. Relative
    /// values are ignored, as the XDG specification requires.
    pub(super) fn path_from(
        xdg: Option<OsString>,
        home: Option<OsString>,
    ) -> Result<PathBuf, String> {
        let absolute = |v: Option<OsString>| v.map(PathBuf::from).filter(|p| p.is_absolute());
        absolute(xdg)
            .or_else(|| absolute(home).map(|h| h.join(".config")))
            .map(|config| config.join("aiges").join("exness-demo.env"))
            .ok_or_else(|| "cannot locate Exness demo credentials: HOME is not set".to_string())
    }

    pub(super) fn load(path: &Path) -> Result<ExnessCredentials, String> {
        let shown = path.display();
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read Exness demo credentials '{shown}': {e}"))?;
        parse(&raw).map_err(|e| format!("invalid Exness demo credentials in '{shown}': {e}"))
    }

    /// Accepts `KEY=VALUE` lines, or the JSON / Base64 bundle stored in Credential Manager.
    pub(super) fn parse(raw: &str) -> Result<ExnessCredentials, String> {
        let raw = raw.trim_start_matches('\u{feff}').trim();
        if raw.is_empty() {
            return Err("the file is empty".to_string());
        }
        // A Base64 bundle is one word made of characters that exclude '_'.
        let is_bundle =
            raw.starts_with('{') || (!raw.contains('_') && !raw.contains(char::is_whitespace));
        if is_bundle {
            return ExnessCredentials::from_encoded_payload(raw).map_err(|e| e.to_string());
        }
        ExnessCredentials::from_map(&parse_env(raw)?).map_err(|e| e.to_string())
    }

    fn parse_env(raw: &str) -> Result<HashMap<String, String>, String> {
        let mut map = HashMap::new();
        let mut lines = raw.lines().zip(1usize..);
        while let Some((line, number)) = lines.next() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (key, value) = line
                .split_once('=')
                .map(|(k, v)| (k.trim(), v.trim()))
                .filter(|(k, _)| {
                    !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
                .ok_or_else(|| format!("line {number} is not KEY=VALUE"))?;
            let value = match value.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    // A quoted value may span lines (PEM private key).
                    let mut text = value[1..].to_string();
                    loop {
                        if let Some(end) = text.find(quote) {
                            let rest = text[end + 1..].trim();
                            if !rest.is_empty() && !rest.starts_with('#') {
                                return Err(format!(
                                    "unexpected text after the value of line {number}"
                                ));
                            }
                            text.truncate(end);
                            break text;
                        }
                        let (next, _) = lines.next().ok_or_else(|| {
                            format!("the quote opened on line {number} never closes")
                        })?;
                        text.push('\n');
                        text.push_str(next);
                    }
                }
                _ => value.split(" #").next().unwrap_or("").trim().to_string(),
            };
            if map.insert(key.to_string(), value).is_some() {
                return Err(format!("line {number} sets a key that is already set"));
            }
        }
        Ok(map)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const API: &str = "exnsk-test-local";

        /// Obviously fake key: 32 bytes of 0x07.
        fn seed() -> String {
            "07".repeat(32)
        }

        fn env() -> String {
            format!(
                "EXN_APIKEY={API}\nEXN_PRIVATE_KEY={}\nEXN_DEMO_ACCOUNT_ID=123456789\nEXN_DISCOVERY_BASE_URL=api.example.invalid\n",
                seed()
            )
        }

        fn check(creds: ExnessCredentials) {
            assert_eq!(creds.api_key(), API);
            assert_eq!(creds.signing_key().to_bytes(), [7u8; 32]);
            assert_eq!(creds.account_id(), "123456789");
            assert_eq!(creds.discovery_base_url(), "https://api.example.invalid");
        }

        #[test]
        fn path_prefers_an_absolute_xdg_config_home() {
            let os = |s: &str| Some(OsString::from(s));
            let expect = |p: &str| Ok(PathBuf::from(p));
            assert_eq!(
                path_from(os("/x"), os("/h")),
                expect("/x/aiges/exness-demo.env")
            );
            for xdg in [None, os(""), os("relative")] {
                assert_eq!(
                    path_from(xdg, os("/h")),
                    expect("/h/.config/aiges/exness-demo.env")
                );
            }
            assert!(path_from(None, None).is_err());
            assert!(path_from(None, os("")).is_err());
        }

        #[test]
        fn reads_env_lines_in_the_forms_people_write() {
            check(parse(&env()).unwrap());
            // Copied from Windows: BOM and CRLF.
            check(parse(&format!("\u{feff}{}", env().replace('\n', "\r\n"))).unwrap());
            let decorated = format!(
                "# demo\n\nexport EXN_APIKEY = \"{API}\"  # key\nEXN_PRIVATE_KEY='{}'\nEXN_DEMO_ACCOUNT_ID=123456789 # demo\nEXN_DISCOVERY_BASE_URL=https://api.example.invalid/\nOTHER=\n",
                seed()
            );
            check(parse(&decorated).unwrap());
        }

        #[test]
        fn reads_a_private_key_that_spans_lines() {
            use base64::Engine;
            // PKCS#8 header of an Ed25519 key, followed by the seed.
            let mut der = vec![
                0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
                0x04, 0x20,
            ];
            der.extend([7u8; 32]);
            let body = base64::engine::general_purpose::STANDARD.encode(der);
            let edge = |word: &str| format!("-----{word} PRIVATE {}-----", "KEY");
            let pem = format!("{}\n{body}\n{}", edge("BEGIN"), edge("END"));
            check(parse(&env().replace(&seed(), &format!("\"{pem}\""))).unwrap());
            check(
                parse(&env().replace(&seed(), &format!("\"{}\"", pem.replace('\n', "\\n"))))
                    .unwrap(),
            );
        }

        #[test]
        fn reads_the_credential_manager_bundle() {
            use base64::Engine;
            let json = serde_json::json!({
                "EXN_APIKEY": API,
                "EXN_PRIVATE_KEY": seed(),
                "EXN_DEMO_ACCOUNT_ID": "123456789",
                "EXN_DISCOVERY_BASE_URL": "api.example.invalid",
            })
            .to_string();
            check(parse(&json).unwrap());
            let encoded = base64::engine::general_purpose::STANDARD.encode(&json);
            check(parse(&format!("{encoded}\n")).unwrap());
        }

        #[test]
        fn bad_content_fails_without_showing_any_value() {
            let cases = [
                (String::new(), "empty"),
                ("  \r\n".to_string(), "empty"),
                (
                    env().replace("EXN_APIKEY=", "EXN_APIKEY:"),
                    "line 1 is not KEY=VALUE",
                ),
                (
                    env().replace(&format!("EXN_APIKEY={API}\n"), ""),
                    "EXN_APIKEY",
                ),
                (env().replace(&seed(), ""), "EXN_PRIVATE_KEY"),
                (env().replace(&seed(), "not-a-key!"), "private key"),
                (env().replace("123456789", "12x"), "account_id"),
                (
                    env().replace("api.example", "http://api.example"),
                    "discovery_base_url",
                ),
                (format!("{}EXN_APIKEY=second\n", env()), "line 5 sets a key"),
                (
                    env().replace(&seed(), &format!("\"{}", seed())),
                    "line 2 never closes",
                ),
                (
                    env().replace(&seed(), &format!("\"{}\" tail", seed())),
                    "after the value of line 2",
                ),
                ("{\"EXN_APIKEY\":".to_string(), "decode"),
            ];
            for (text, expected) in cases {
                let err = parse(&text).unwrap_err();
                assert!(err.contains(expected), "{expected:?} not in {err:?}");
                for secret in [API, &seed(), "123456789", "second", "not-a-key"] {
                    assert!(!err.contains(secret), "value shown in {err:?}");
                }
            }
        }
    }
}
