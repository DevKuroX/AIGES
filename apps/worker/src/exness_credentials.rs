//! OS secret loader for Exness demo credentials (ADR-035 desktop Windows ACCEPTED).
//!
//! Reads the credential bundle from Windows Credential Manager (`AIGES/exness-demo`)
//! without ever logging or returning plaintext secret values in errors. Linux/headless
//! secret storage remains tracked under `TO-02`.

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

#[cfg(not(windows))]
pub fn load_exness_demo_credentials() -> Result<ExnessCredentials, String> {
    Err(
        "Exness credential loading is only implemented for Windows Credential Manager (ADR-035 desktop Windows); headless Linux/macOS secret store is tracked under TO-02"
            .to_string(),
    )
}
