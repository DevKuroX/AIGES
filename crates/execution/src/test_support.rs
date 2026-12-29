//! Local HTTPS mock server and helpers for `P21-01` unit tests.
//! Uses an ephemeral `127.0.0.1` certificate; no real credentials, account, or network.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aiges_data::providers::exness::ExnessCredentials;

use crate::mutation::ExnessMutationClient;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signature, SigningKey, Verifier, VerifyingKey};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

#[derive(Clone, Debug)]
pub struct RecordedRequest {
    pub connection_id: u64,
    pub method: String,
    pub target: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl RecordedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

pub enum MockAction {
    Respond {
        status: u16,
        reason: &'static str,
        body: Vec<u8>,
        delay: Option<Duration>,
        extra_headers: Vec<(String, String)>,
        close: bool,
    },
    Drop,
    Raw(Vec<u8>),
}

fn reason_for(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

impl MockAction {
    pub fn json(status: u16, body: impl Into<String>) -> Self {
        Self::Respond {
            status,
            reason: reason_for(status),
            body: body.into().into_bytes(),
            delay: None,
            extra_headers: Vec::new(),
            close: false,
        }
    }

    pub fn empty(status: u16) -> Self {
        Self::Respond {
            status,
            reason: reason_for(status),
            body: Vec::new(),
            delay: None,
            extra_headers: Vec::new(),
            close: false,
        }
    }

    pub fn delayed_json(status: u16, body: impl Into<String>, delay: Duration) -> Self {
        Self::Respond {
            status,
            reason: reason_for(status),
            body: body.into().into_bytes(),
            delay: Some(delay),
            extra_headers: Vec::new(),
            close: false,
        }
    }

    pub fn drop_after_body() -> Self {
        Self::Drop
    }

    pub fn redirect(location: &str) -> Self {
        Self::Respond {
            status: 302,
            reason: reason_for(302),
            body: Vec::new(),
            delay: None,
            extra_headers: vec![("Location".to_string(), location.to_string())],
            close: false,
        }
    }

    /// Sends a response declaring `declared_len` body bytes but only `body` bytes, then closes.
    pub fn truncated_body(status: u16, declared_len: usize, body: &str) -> Self {
        let raw = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {declared_len}\r\nConnection: close\r\n\r\n{body}",
            status,
            reason_for(status)
        );
        Self::Raw(raw.into_bytes())
    }
}

pub struct MockServer {
    pub base_url: String,
    pub cert_pem: Vec<u8>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl MockServer {
    pub fn start<F>(handler: F) -> Self
    where
        F: Fn(&RecordedRequest, &str) -> MockAction + Send + Sync + 'static,
    {
        let certified = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()])
            .expect("ephemeral 127.0.0.1 certificate");
        let cert_pem = certified.cert.pem().into_bytes();
        let cert_der = CertificateDer::from(certified.cert.der().to_vec());
        let key_der =
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(certified.key_pair.serialize_der()));

        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls_cfg = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("valid default TLS protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert_der], key_der)
            .expect("valid ephemeral server TLS config");
        let config = Arc::new(tls_cfg);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("https://127.0.0.1:{port}");
        let requests: Arc<Mutex<Vec<RecordedRequest>>> = Arc::default();
        let reqs_bg = Arc::clone(&requests);
        let handler = Arc::new(handler);
        let base_for_thread = base_url.clone();
        let next_connection_id = Arc::new(std::sync::atomic::AtomicU64::new(1));

        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(tcp) = stream else { break };
                let connection_id =
                    next_connection_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let config = Arc::clone(&config);
                let reqs = Arc::clone(&reqs_bg);
                let handler = Arc::clone(&handler);
                let base = base_for_thread.clone();
                std::thread::spawn(move || {
                    let _ = tcp.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = tcp.set_write_timeout(Some(Duration::from_secs(2)));
                    let Ok(conn) = ServerConnection::new(config) else {
                        return;
                    };
                    let mut tls = StreamOwned::new(conn, tcp);
                    while let Some(req) = read_request(&mut tls, connection_id) {
                        reqs.lock().unwrap().push(req.clone());
                        match handler(&req, &base) {
                            MockAction::Drop => break,
                            MockAction::Raw(bytes) => {
                                let _ = tls.write_all(&bytes);
                                let _ = tls.flush();
                                break;
                            }
                            MockAction::Respond {
                                status,
                                reason,
                                body,
                                delay,
                                extra_headers,
                                close,
                            } => {
                                if let Some(d) = delay {
                                    std::thread::sleep(d);
                                }
                                let mut head = format!(
                                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: {}\r\n",
                                    body.len(),
                                    if close { "close" } else { "keep-alive" }
                                );
                                for (name, value) in extra_headers {
                                    head.push_str(&format!("{name}: {value}\r\n"));
                                }
                                head.push_str("\r\n");
                                if tls.write_all(head.as_bytes()).is_err() {
                                    break;
                                }
                                if tls.write_all(&body).is_err() {
                                    break;
                                }
                                let _ = tls.flush();
                                if close {
                                    break;
                                }
                            }
                        }
                    }
                });
            }
        });

        Self {
            base_url,
            cert_pem,
            requests,
        }
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub fn clear_requests(&self) {
        self.requests.lock().unwrap().clear();
    }

    pub fn mutation_requests(&self) -> Vec<RecordedRequest> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| matches!(r.method.as_str(), "POST" | "PATCH" | "DELETE"))
            .cloned()
            .collect()
    }

    pub fn mutation_count(&self) -> usize {
        self.mutation_requests().len()
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn read_request(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    connection_id: u64,
) -> Option<RecordedRequest> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    let head_end = loop {
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            break pos + 4;
        }
        match tls.read(&mut tmp) {
            Ok(0) | Err(_) => return None,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.len() > 64 * 1024 {
                    return None;
                }
            }
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let content_length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end..].to_vec();
    while body.len() < content_length {
        match tls.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                body.extend_from_slice(&tmp[..n]);
                if body.len() > 16 * 1024 * 1024 {
                    break;
                }
            }
        }
    }
    body.truncate(content_length);
    Some(RecordedRequest {
        connection_id,
        method,
        target,
        headers,
        body,
    })
}

pub const TEST_API_KEY: &str = "exnsk-test-local";
pub const TEST_ACCOUNT_ID: &str = "123456";
pub const TEST_SEED_BYTE: u8 = 7;

pub fn test_signing_key() -> SigningKey {
    SigningKey::from_bytes(&[TEST_SEED_BYTE; 32])
}

pub fn test_verifying_key() -> VerifyingKey {
    test_signing_key().verifying_key()
}

pub fn test_credentials(discovery_base_url: &str) -> ExnessCredentials {
    let map = HashMap::from([
        ("EXN_APIKEY".to_string(), TEST_API_KEY.to_string()),
        ("EXN_PRIVATE_KEY".to_string(), "07".repeat(32)),
        (
            "EXN_DEMO_ACCOUNT_ID".to_string(),
            TEST_ACCOUNT_ID.to_string(),
        ),
        (
            "EXN_DISCOVERY_BASE_URL".to_string(),
            discovery_base_url.to_string(),
        ),
    ]);
    ExnessCredentials::from_map(&map).expect("valid fake test credentials")
}

pub fn test_mutation_client(server: &MockServer, timeout: Duration) -> ExnessMutationClient {
    ExnessMutationClient::new_with_extra_root_cert_pem_and_timeout(
        test_credentials(&server.base_url),
        &server.cert_pem,
        timeout,
    )
    .expect("mock mutation client")
}

pub fn access_point_json(base_url: &str) -> String {
    format!(r#"{{"access_point":"{base_url}","account_id":"{TEST_ACCOUNT_ID}"}}"#)
}

pub fn account_json(is_demo: Option<bool>) -> String {
    match is_demo {
        Some(value) => format!(
            r#"{{"account_id":"{TEST_ACCOUNT_ID}","stream_id":"s1","account_type":"Standard","create_date":"2026-01-01T00:00:00+00:00","is_demo":{value}}}"#
        ),
        None => format!(
            r#"{{"account_id":"{TEST_ACCOUNT_ID}","stream_id":"s1","account_type":"Standard","create_date":"2026-01-01T00:00:00+00:00"}}"#
        ),
    }
}

/// Verifies all six `EXN-*` headers and the Ed25519 signature of the decoded `EXN-DATA`
/// payload for one recorded request. Returns the decoded payload JSON for further assertions.
pub fn verify_signed_request(req: &RecordedRequest) -> serde_json::Value {
    let api_key = req.header("exn-api-key").expect("EXN-API-KEY header");
    let idem = req
        .header("exn-idempotency-key")
        .expect("EXN-IDEMPOTENCY-KEY header");
    let ts = req.header("exn-timestamp").expect("EXN-TIMESTAMP header");
    let sign_version = req
        .header("exn-sign-version")
        .expect("EXN-SIGN-VERSION header");
    let data_b64 = req.header("exn-data").expect("EXN-DATA header");
    let sign_b64 = req.header("exn-sign").expect("EXN-SIGN header");
    assert_eq!(sign_version, "1");
    assert_eq!(api_key, TEST_API_KEY);

    let raw = URL_SAFE_NO_PAD
        .decode(data_b64)
        .expect("EXN-DATA base64url");
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sign_b64)
        .expect("EXN-SIGN base64url");
    let sig = Signature::from_slice(&sig_bytes).expect("64-byte signature");
    test_verifying_key()
        .verify(&raw, &sig)
        .expect("Ed25519 signature must verify with test public key");

    let payload: serde_json::Value = serde_json::from_slice(&raw).expect("EXN-DATA JSON");
    assert_eq!(payload["api_key"], api_key);
    assert_eq!(payload["idempotency_key"], idem);
    assert_eq!(payload["timestamp"].to_string(), ts);
    assert_eq!(payload["sign_version"], 1);
    assert_eq!(payload["method"], req.method);
    assert_eq!(payload["path"], req.target);
    let body_hash = URL_SAFE_NO_PAD.encode(<sha2::Sha256 as sha2::Digest>::digest(&req.body));
    assert_eq!(payload["body_hash"], body_hash);
    payload
}
