//! P0A-19 (A-11, AUD-P0-WORKER-30): local HTTPS mock server tests for the Exness demo-account
//! guard in the price recorder startup path (`connect_exness_demo_with` + `run_price_recorder_with`).
//!
//! - Generates an ephemeral TLS certificate for `127.0.0.1` at runtime via `rcgen` (no private
//!   key is ever committed to the repository).
//! - Uses `ExnessBlockingClient::new_with_extra_root_cert_pem` (enabled only via dev-dependencies
//!   feature `test-tls-extra-root`) without ever disabling certificate verification.
//! - Uses obviously fake credentials and never contacts Exness or reads user credential files.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aiges_data::providers::exness::{ExnessBlockingClient, ExnessCredentials};
use aiges_data::recorder::RecorderConfig;
use aiges_domain::{utc_from_text, FixedClock};
use aiges_storage::SqliteMarketStore;
use aiges_worker::instance_lock::{is_held, is_ready_held};
use aiges_worker::recorder_runner::{
    connect_exness_demo_with, run_price_recorder_with, RecorderRunParams, RecorderTiming,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::TlsAcceptor;

#[derive(Clone)]
struct MockReply {
    status: u16,
    reason: &'static str,
    body: String,
}

impl MockReply {
    fn ok_json(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            reason: "OK",
            body: body.into(),
        }
    }

    fn http_500(body: impl Into<String>) -> Self {
        Self {
            status: 500,
            reason: "Internal Server Error",
            body: body.into(),
        }
    }
}

struct LocalHttpsServer {
    base_url: String,
    cert_pem: Vec<u8>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl LocalHttpsServer {
    fn start(account_reply: MockReply, limits_reply: Option<MockReply>) -> Self {
        let certified = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()])
            .expect("ephemeral 127.0.0.1 certificate");
        let cert_pem = certified.cert.pem().into_bytes();
        let cert_der = CertificateDer::from(certified.cert.der().to_vec());
        let key_der =
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(certified.key_pair.serialize_der()));

        // Workspace TLS stack (`reqwest`/`tokio-tungstenite`) already uses `ring`; avoid adding
        // `aws-lc-sys` (C/CMake/NASM build toolchain) solely for a loopback test mock server.
        #[allow(deprecated)]
        let crypto_provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls_cfg = rustls::ServerConfig::builder_with_provider(crypto_provider)
            .with_safe_default_protocol_versions()
            .expect("valid default TLS protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert_der], key_der)
            .expect("valid ephemeral server TLS config");
        let acceptor = TlsAcceptor::from(Arc::new(tls_cfg));

        let std_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = std_listener.local_addr().unwrap();
        std_listener.set_nonblocking(true).unwrap();
        let base_url = format!("https://127.0.0.1:{}", addr.port());
        let base_url_for_ap = base_url.clone();
        let requests: Arc<Mutex<Vec<String>>> = Arc::default();
        let reqs_bg = requests.clone();

        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(std_listener).unwrap();
                loop {
                    let Ok((tcp, _)) = listener.accept().await else {
                        break;
                    };
                    let acceptor = acceptor.clone();
                    let reqs = reqs_bg.clone();
                    let ap = base_url_for_ap.clone();
                    let acct = account_reply.clone();
                    let lim = limits_reply.clone();
                    tokio::spawn(async move {
                        let Ok(mut tls) = acceptor.accept(tcp).await else {
                            return;
                        };
                        let mut buf = Vec::with_capacity(1024);
                        let mut tmp = [0u8; 512];
                        while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            match tls.read(&mut tmp).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => {
                                    buf.extend_from_slice(&tmp[..n]);
                                    if buf.len() > 16_384 {
                                        return;
                                    }
                                }
                            }
                        }
                        let req_text = String::from_utf8_lossy(&buf);
                        let path = req_text
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("")
                            .to_string();
                        reqs.lock().unwrap().push(path.clone());

                        let reply = if path.starts_with("/v1/trading/access-point") {
                            MockReply::ok_json(format!(r#"{{"access_point":"{ap}"}}"#))
                        } else if path.ends_with("/account") {
                            acct
                        } else if path.ends_with("/limits") {
                            lim.unwrap_or_else(|| {
                                MockReply::ok_json(
                                    r#"{"rest":{"global_account_rate":{"limit":15,"window_seconds":1},"methods":[]},"ws":{"strikes":{"threshold":3}}}"#,
                                )
                            })
                        } else {
                            MockReply {
                                status: 404,
                                reason: "Not Found",
                                body: r#"{"error":"unexpected endpoint"}"#.to_string(),
                            }
                        };
                        let resp = format!(
                            "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            reply.status,
                            reply.reason,
                            reply.body.len(),
                            reply.body
                        );
                        let _ = tls.write_all(resp.as_bytes()).await;
                        let _ = tls.shutdown().await;
                    });
                }
            });
        });

        Self {
            base_url,
            cert_pem,
            requests,
        }
    }

    fn paths(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn dummy_credentials(discovery_base_url: &str) -> ExnessCredentials {
    // Obviously fake identity matching recorder_loop.rs (zero secrets, passes secret-scan).
    let map = HashMap::from([
        ("EXN_APIKEY".to_string(), "exnsk-test-local".to_string()),
        ("EXN_PRIVATE_KEY".to_string(), "07".repeat(32)),
        ("EXN_DEMO_ACCOUNT_ID".to_string(), "1".to_string()),
        (
            "EXN_DISCOVERY_BASE_URL".to_string(),
            discovery_base_url.to_string(),
        ),
    ]);
    ExnessCredentials::from_map(&map).expect("valid fake credentials")
}

fn run_recorder_against(
    server: &LocalHttpsServer,
    trust_cert: bool,
) -> (
    Result<(), String>,
    tempfile::TempDir,
    tempfile::TempDir,
    std::path::PathBuf,
) {
    let data_dir = tempfile::tempdir().unwrap();
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("aiges.sqlite");
    let params = RecorderRunParams {
        data_dir: data_dir.path().to_path_buf(),
        db_file: db_path.to_string_lossy().to_string(),
        active_instruments: vec!["BTCUSD".to_string()],
        discovery_instruments: vec![],
        config: RecorderConfig::default(),
        duration_sec: 10,
        simulate_disconnects: 0,
        holidays_config: None,
        summary_out: None,
    };
    let clock = FixedClock::new(utc_from_text("2026-12-25T10:00:00Z").unwrap());
    let base_url = server.base_url.clone();
    let cert_pem = server.cert_pem.clone();
    let res = run_price_recorder_with(params, RecorderTiming::default(), &clock, || {
        connect_exness_demo_with(
            || Ok(dummy_credentials(&base_url)),
            |creds| {
                if trust_cert {
                    ExnessBlockingClient::new_with_extra_root_cert_pem(creds, &cert_pem)
                } else {
                    ExnessBlockingClient::new(creds)
                }
            },
        )
    })
    .map(|_| ());
    (res, data_dir, db_dir, db_path)
}

fn assert_no_provider_side_effects_and_locks_released(
    data_dir: &std::path::Path,
    db_dir: &std::path::Path,
    db_path: &std::path::Path,
) {
    assert!(
        !is_held(data_dir),
        "data_dir engine.lock must be released after rejection"
    );
    assert!(
        !is_held(db_dir),
        "db_dir engine.lock must be released after rejection"
    );
    assert!(
        !is_ready_held(data_dir),
        "data_dir engine.ready must be released after rejection"
    );
    let store = SqliteMarketStore::open(db_path).unwrap();
    let cals = store.load_venue_calendars().unwrap();
    assert!(
        cals.iter()
            .all(|c| !c.venue_id.as_str().starts_with("EXNESS")),
        "no Exness calendar may be persisted on rejection: {cals:?}"
    );
    let ticks_dir = data_dir.join("ticks");
    let tick_files = std::fs::read_dir(&ticks_dir)
        .map(|it| it.count())
        .unwrap_or(0);
    assert_eq!(
        tick_files, 0,
        "no tick segments may be created on rejection"
    );
    assert_eq!(
        store.load_tick_gap_events().unwrap().len(),
        0,
        "no tick gap events may be recorded on rejection"
    );
}

/// PoC row 1: without adding the ephemeral root certificate, the production client constructor
/// refuses the local HTTPS server with 0 requests reaching the server and releases all 3 locks.
#[test]
fn untrusted_local_https_certificate_is_rejected_with_zero_server_requests() {
    let server = LocalHttpsServer::start(MockReply::ok_json(r#"{"is_demo":true}"#), None);
    let (res, data_dir, db_dir, db_path) = run_recorder_against(&server, false);
    assert!(
        res.is_err(),
        "production client without extra cert must reject untrusted local cert"
    );
    assert!(
        server.paths().is_empty(),
        "0 HTTP requests may reach server when TLS verification fails: {:?}",
        server.paths()
    );
    assert_no_provider_side_effects_and_locks_released(data_dir.path(), db_dir.path(), &db_path);
}

/// PoC row 2 & M5: control case `is_demo=true` passes the demo guard and reaches `/limits` in
/// exact order: access point -> account -> limits.
#[test]
fn demo_account_true_passes_guard_and_calls_access_point_then_account_then_limits() {
    let server = LocalHttpsServer::start(
        MockReply::ok_json(
            r#"{"is_demo":true,"account_type":"Standard","stream_id":"s1","create_date":"2026-01-01"}"#,
        ),
        Some(MockReply::ok_json(
            r#"{"rest":{"global_account_rate":{"limit":15,"window_seconds":1},"methods":[]},"ws":{"strikes":{"threshold":3}}}"#,
        )),
    );
    let base_url = server.base_url.clone();
    let cert_pem = server.cert_pem.clone();
    let provider = connect_exness_demo_with(
        || Ok(dummy_credentials(&base_url)),
        |creds| ExnessBlockingClient::new_with_extra_root_cert_pem(creds, &cert_pem),
    )
    .expect("is_demo=true must pass connect_exness_demo_with");
    assert_eq!(provider.access_point, server.base_url);
    assert_eq!(provider.ws_strike_threshold, 3);

    let paths = server.paths();
    assert_eq!(paths.len(), 3, "expected 3 sequential requests: {paths:?}");
    assert!(
        paths[0].starts_with("/v1/trading/access-point"),
        "1st request must be access-point: {paths:?}"
    );
    assert!(
        paths[1].ends_with("/account"),
        "2nd request must be demo account check (M5): {paths:?}"
    );
    assert!(
        paths[2].ends_with("/limits"),
        "3rd request must be limits (M5): {paths:?}"
    );
}

/// Kriteria 1 & 2 (M1, M2, M3, M4, M5): every non-demo or malformed account response is rejected
/// after exactly 2 requests (access point + account), never calls `/limits` or conditions, writes
/// no calendars or ticks, and releases all three locks.
#[test]
fn non_demo_and_malformed_account_responses_are_rejected_without_further_requests_or_locks() {
    let cases: [(&str, &str); 6] = [
        ("is_demo_false", r#"{"is_demo":false}"#),
        ("is_demo_missing", r#"{"account_type":"Standard"}"#),
        ("is_demo_string_true", r#"{"is_demo":"true"}"#),
        ("is_demo_null", r#"{"is_demo":null}"#),
        ("empty_body", ""),
        ("truncated_json", r#"{"is_demo":tru"#),
    ];

    for (label, body) in cases {
        let server = LocalHttpsServer::start(MockReply::ok_json(body), None);
        let (res, data_dir, db_dir, db_path) = run_recorder_against(&server, true);
        let err = res
            .err()
            .unwrap_or_else(|| panic!("case '{label}' must be rejected (M1/M2/M3/M4)"));
        if label == "is_demo_false" {
            assert!(
                err.contains("REAL ACCOUNT REJECTED"),
                "case '{label}' unexpected error: {err}"
            );
        }

        let paths = server.paths();
        assert_eq!(
            paths.len(),
            2,
            "case '{label}' must stop after access-point + account with no further requests (M1/M2/M5): {paths:?}"
        );
        assert!(
            paths[0].starts_with("/v1/trading/access-point"),
            "{paths:?}"
        );
        assert!(paths[1].ends_with("/account"), "{paths:?}");
        assert!(
            paths.iter().all(|p| !p.contains("/limits")),
            "case '{label}' must never call /limits: {paths:?}"
        );

        assert_no_provider_side_effects_and_locks_released(
            data_dir.path(),
            db_dir.path(),
            &db_path,
        );
    }
}

/// Kriteria 1: HTTP 500 on `/account` is retried by the client only on `/account` until its retry
/// limit, then rejected without calling `/limits` or conditions, leaving no calendars/ticks and
/// releasing all three locks.
#[test]
fn account_http_500_is_rejected_without_other_endpoints_and_releases_all_locks() {
    let server = LocalHttpsServer::start(MockReply::http_500(r#"{"error":"upstream 500"}"#), None);
    let started = std::time::Instant::now();
    let (res, data_dir, db_dir, db_path) = run_recorder_against(&server, true);
    let elapsed = started.elapsed();
    let err = res.expect_err("HTTP 500 on /account must reject startup");
    assert!(err.contains("500"), "unexpected error: {err}");

    let paths = server.paths();
    assert!(
        paths.len() >= 2,
        "expected access-point plus retried /account requests: {paths:?}"
    );
    assert!(
        paths[0].starts_with("/v1/trading/access-point"),
        "{paths:?}"
    );
    assert!(
        paths[1..].iter().all(|p| p.ends_with("/account")),
        "retries must hit only /account, never another endpoint: {paths:?}"
    );
    assert!(
        elapsed < Duration::from_secs(60),
        "HTTP 500 retry loop took unexpectedly long: {elapsed:?}"
    );

    assert_no_provider_side_effects_and_locks_released(data_dir.path(), db_dir.path(), &db_path);
}
