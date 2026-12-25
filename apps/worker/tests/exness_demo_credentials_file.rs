//! The real `record-ticks` command on Linux: which credential file it reads and how it fails.
//! No network: the discovery address points at a closed local port.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;

/// Runs `record-ticks` with `home` as the only source of configuration; returns stderr.
fn record_ticks(home: &Path) -> String {
    let data = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aiges-worker"))
        .args(["record-ticks", "--active", "EURUSD", "--duration-sec", "1"])
        .arg("--data-dir")
        .arg(data.path())
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    assert!(!out.status.success(), "must exit non-zero");
    assert!(out.stdout.is_empty(), "no summary on failure");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn record_ticks_reads_the_demo_file_and_fails_closed_without_it() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".config/aiges");
    let file = dir.join("exness-demo.env");

    let err = record_ticks(home.path());
    assert!(err.contains(".config/aiges/exness-demo.env"), "{err}");

    // A port that was just released: connections are refused.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    std::fs::create_dir_all(&dir).unwrap();
    let seed = "07".repeat(32);
    std::fs::write(
        &file,
        format!(
            "EXN_APIKEY=exnsk-test-local\nEXN_PRIVATE_KEY={seed}\nEXN_DEMO_ACCOUNT_ID=123456789\nEXN_DISCOVERY_BASE_URL=https://127.0.0.1:{port}\n"
        ),
    )
    .unwrap();

    // Accepted: the run now gets as far as contacting the provider.
    let err = record_ticks(home.path());
    assert!(err.contains("HTTP transport error"), "{err}");
    for secret in ["exnsk-test-local", seed.as_str(), "123456789"] {
        assert!(!err.contains(secret), "secret in stderr: {err}");
    }
}
