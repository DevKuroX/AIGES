//! P14-10 integration tests: authenticated Engine API + kill switch over API.
//!
//! Acceptance criteria (PROMPT-P14-10):
//!   1. PoC: 0 cross-origin commands succeed (repeatable test).
//!   2. Each command guard in C rejects alone and leaves DB unchanged.
//!   3. Device token never appears in DB (incl. WAL), logs, responses, Debug, errors.
//!   4. Revoked device, idle session, absolute expiry, server restart, logout reject.
//!   5. API activation revokes unused order tokens and is readable by CLI, and vice versa.
//!   6. Read failure = active (HTTP 200, fail-closed marker); locked DB = 503 unchanged.
//!   7. Actor is always `user:<device_id>`, never from request body.
//!   8. P14-07 read endpoints remain sessionless (full suite in p14_07 test file).

use std::io::{Read, Write};
use std::net::TcpListener as StdTcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use aiges_domain::{AuthorizationOrigin, IssueAuthorizationTokenRequest, OrderDirection};
use aiges_storage::{
    add_api_device, authenticate_api_device_token, hash_api_device_token, list_api_command_events,
    list_api_devices, SqliteMarketStore,
};
use aiges_worker::clock::SystemClock;
use rusqlite::params;
use rust_decimal_macros::dec;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn free_port() -> u16 {
    let l = StdTcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn setup_db(dir: &Path) -> PathBuf {
    let db = dir.join("aiges.sqlite");
    drop(SqliteMarketStore::open(&db).unwrap());
    db
}

fn add_device_cli(db: &Path, label: &str) -> (String, String) {
    let out = Command::new(bin())
        .args([
            "api-device",
            "add",
            "--db",
            db.to_str().unwrap(),
            "--label",
            label,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "api-device add failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let device_id = value["device_id"].as_str().unwrap().to_string();
    let token = value["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 64, "token must be >= 256 bits (64 hex chars)");
    assert!(
        token.bytes().all(|b| b.is_ascii_hexdigit()),
        "token must be hex"
    );
    (device_id, token)
}

fn revoke_device_cli(db: &Path, device_id: &str) -> String {
    let out = Command::new(bin())
        .args([
            "api-device",
            "revoke",
            "--db",
            db.to_str().unwrap(),
            "--device-id",
            device_id,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "api-device revoke failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn start_server(db: &Path, port: u16, extra: &[&str]) -> Child {
    let mut cmd = Command::new(bin());
    cmd.args([
        "serve-api",
        "--db",
        db.to_str().unwrap(),
        "--port",
        &port.to_string(),
    ]);
    cmd.args(extra);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let child = cmd.spawn().unwrap();
    wait_port(port);
    child
}

fn wait_port(port: u16) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if std::net::TcpStream::connect(format!("127.0.0.1:{port}")).is_ok() {
            return;
        }
        assert!(Instant::now() < deadline, "server did not start on :{port}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn stop_server(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
    raw: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("body is not JSON ({e}): {}", self.body))
    }
}

#[allow(clippy::too_many_arguments)]
fn send_req(
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Resp {
    let mut s = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() || !matches!(method, "GET" | "HEAD") {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    // Header dan body dalam satu kiriman: server boleh menolak sebelum membaca body lalu
    // menutup sambungan; body yang datang terpisah sesudahnya dibalas RST (P14-10-T2).
    let mut wire = req.into_bytes();
    wire.extend_from_slice(body);
    s.write_all(&wire).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let raw = String::from_utf8_lossy(&raw).to_string();
    let status = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .map(|(h, b)| (h, b.to_string()))
        .unwrap_or((raw.as_str(), String::new()));
    let headers = head
        .split("\r\n")
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    Resp {
        status,
        headers,
        body,
        raw,
    }
}

fn get(port: u16, path: &str) -> Resp {
    send_req(port, "GET", path, &format!("127.0.0.1:{port}"), &[], &[])
}

struct Session {
    cookie: String,
    csrf: String,
}

fn login(port: u16, token: &str) -> Resp {
    let body = serde_json::to_vec(&serde_json::json!({ "device_token": token })).unwrap();
    let headers = vec![
        ("Origin".to_string(), format!("http://127.0.0.1:{port}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    send_req(
        port,
        "POST",
        "/v1/session",
        &format!("127.0.0.1:{port}"),
        &headers,
        &body,
    )
}

fn login_ok(port: u16, token: &str) -> Session {
    let resp = login(port, token);
    assert_eq!(resp.status, 200, "login failed: {}", resp.body);
    let set_cookie = resp.header("set-cookie").expect("Set-Cookie missing");
    assert!(set_cookie.contains("HttpOnly"), "cookie must be HttpOnly");
    assert!(
        set_cookie.contains("SameSite=Strict"),
        "cookie must be SameSite=Strict"
    );
    assert!(set_cookie.contains("Path=/"), "cookie must have Path=/");
    let cookie = set_cookie.split(';').next().unwrap().to_string();
    assert!(cookie.starts_with("aiges_session="));
    let value = resp.json();
    let csrf = value["csrf_token"].as_str().unwrap().to_string();
    assert_eq!(value["api_version"], "v1");
    assert!(value["idle_timeout_seconds"].is_u64());
    assert!(value["absolute_timeout_seconds"].is_u64());
    Session { cookie, csrf }
}

fn session_headers(port: u16, session: &Session) -> Vec<(String, String)> {
    vec![
        ("Origin".to_string(), format!("http://127.0.0.1:{port}")),
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Cookie".to_string(), session.cookie.clone()),
        ("X-CSRF-Token".to_string(), session.csrf.clone()),
    ]
}

fn authed(port: u16, session: &Session, method: &str, path: &str, body: &[u8]) -> Resp {
    send_req(
        port,
        method,
        path,
        &format!("127.0.0.1:{port}"),
        &session_headers(port, session),
        body,
    )
}

fn db_conn(db: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(db).unwrap()
}

fn kill_switch_event_count(db: &Path) -> i64 {
    db_conn(db)
        .query_row("SELECT COUNT(*) FROM kill_switch_events", [], |r| r.get(0))
        .unwrap()
}

fn audit_event_count(db: &Path) -> i64 {
    db_conn(db)
        .query_row("SELECT COUNT(*) FROM api_command_events", [], |r| r.get(0))
        .unwrap()
}

fn audit_reason_count(db: &Path, reason: &str) -> i64 {
    db_conn(db)
        .query_row(
            "SELECT COUNT(*) FROM api_command_events WHERE reason = ?1",
            params![reason],
            |r| r.get(0),
        )
        .unwrap()
}

fn last_kill_switch_actor(db: &Path) -> Option<String> {
    db_conn(db)
        .query_row(
            "SELECT actor FROM kill_switch_events ORDER BY event_seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok()
}

fn token_revoked_count(db: &Path, token_id: &str) -> i64 {
    db_conn(db)
        .query_row(
            "SELECT COUNT(*) FROM authorization_token_events
             WHERE token_id = ?1 AND event_kind = 'REVOKED'",
            params![token_id],
            |r| r.get(0),
        )
        .unwrap()
}

fn issue_unused_token(db: &Path, token_id: &str, account_id: &str) {
    let clock = SystemClock;
    let mut store = SqliteMarketStore::open(db).unwrap();
    store
        .seed_ready_entry_safety_for_test(account_id, &clock)
        .unwrap();
    let req = IssueAuthorizationTokenRequest {
        token_id: token_id.to_string(),
        request_hash_sha256: "1".repeat(64),
        account_id: account_id.to_string(),
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        max_volume: dec!(0.50),
        worst_price: dec!(1.1050),
        stop_loss: dec!(1.0950),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: "2".repeat(64),
        warnings_hash_sha256: "3".repeat(64),
        actor: "owner-manual".to_string(),
        ttl_seconds: 300,
    };
    store.issue_authorization_token(&req, &clock).unwrap();
}

fn activate_body(scope: &str, reason: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "scope": scope, "reason": reason })).unwrap()
}

fn deactivate_body(scope: &str, reason: &str, confirm: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "scope": scope,
        "reason": reason,
        "confirm": confirm,
    }))
    .unwrap()
}

// ── Criterion 1: cross-origin commands never succeed ───────────────────────

#[test]
fn k1_cross_origin_attempts_never_toggle_kill_switch() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);
    let activate = activate_body("global", "poc-cross-origin");
    let deactivate = deactivate_body("global", "poc-cross-origin", "BUKA KILL SWITCH");

    // Other origins in the same browser (same-site different port and localhost).
    for attacker_origin in ["http://127.0.0.1:18811", "http://localhost:18812"] {
        // fetch with credentials + JSON
        let headers = vec![
            ("Origin".to_string(), attacker_origin.to_string()),
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Cookie".to_string(), session.cookie.clone()),
            ("X-CSRF-Token".to_string(), session.csrf.clone()),
        ];
        let r = send_req(
            port,
            "POST",
            "/v1/kill-switch/activate",
            &format!("127.0.0.1:{port}"),
            &headers,
            &activate,
        );
        assert_eq!(
            r.status, 403,
            "fetch credentials JSON must reject: {}",
            r.body
        );
        assert_eq!(r.json()["error"], "origin_mismatch");

        let r = send_req(
            port,
            "POST",
            "/v1/kill-switch/deactivate",
            &format!("127.0.0.1:{port}"),
            &headers,
            &deactivate,
        );
        assert_eq!(r.status, 403);
        assert_eq!(r.json()["error"], "origin_mismatch");

        // fetch no-cors / sendBeacon with text/plain (simple request)
        let plain_headers = vec![
            ("Origin".to_string(), attacker_origin.to_string()),
            ("Content-Type".to_string(), "text/plain".to_string()),
            ("Cookie".to_string(), session.cookie.clone()),
        ];
        let r = send_req(
            port,
            "POST",
            "/v1/kill-switch/activate",
            &format!("127.0.0.1:{port}"),
            &plain_headers,
            &activate,
        );
        assert_eq!(r.status, 403);
        assert_eq!(r.json()["error"], "origin_mismatch");

        // normal HTML form (application/x-www-form-urlencoded)
        let form_headers = vec![
            ("Origin".to_string(), attacker_origin.to_string()),
            (
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ),
            ("Cookie".to_string(), session.cookie.clone()),
        ];
        let r = send_req(
            port,
            "POST",
            "/v1/kill-switch/deactivate",
            &format!("127.0.0.1:{port}"),
            &form_headers,
            b"scope=global&reason=form&confirm=BUKA+KILL+SWITCH",
        );
        assert_eq!(r.status, 403);
        assert_eq!(r.json()["error"], "origin_mismatch");

        // iframe GET navigation to a command path is not a command and changes nothing
        let r = send_req(
            port,
            "GET",
            "/v1/kill-switch/activate",
            &format!("127.0.0.1:{port}"),
            &[("Origin".to_string(), attacker_origin.to_string())],
            &[],
        );
        assert_eq!(r.status, 404, "iframe GET must not execute command");
    }

    assert_eq!(
        kill_switch_event_count(&db),
        0,
        "0 new kill switch events after all cross-origin attempts"
    );
    assert!(
        audit_event_count(&db) > 0,
        "rejected commands must be audited"
    );
    assert_eq!(last_kill_switch_actor(&db), None);
    let _ = device_id;
    stop_server(srv);
}

// ── Criterion 2: every command guard rejects alone ─────────────────────────

#[test]
fn k2_each_command_guard_rejects_alone_and_leaves_db_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://127.0.0.1:{port}");
    let body = activate_body("global", "guard test");

    let mut headers = session_headers(port, &session);
    let check = |name: &str, r: &Resp, status: u16, error: &str| {
        assert_eq!(r.status, status, "{name}: body={}", r.body);
        assert_eq!(r.json()["error"], error, "{name}: body={}", r.body);
        assert_eq!(
            kill_switch_event_count(&db),
            0,
            "{name}: DB must be unchanged"
        );
    };

    // Host invalid (old rule).
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        "evil.example:80",
        &headers,
        &body,
    );
    assert_eq!(r.status, 403, "host_invalid must reject");
    assert_eq!(kill_switch_event_count(&db), 0);

    // Origin missing.
    headers.retain(|(k, _)| k != "Origin");
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("origin_missing", &r, 403, "origin_missing");

    // Origin mismatch.
    headers.push(("Origin".to_string(), "http://127.0.0.1:1".to_string()));
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("origin_mismatch", &r, 403, "origin_mismatch");

    // Content-Type text/plain.
    headers = session_headers(port, &session);
    headers.retain(|(k, _)| k != "Content-Type");
    headers.push(("Content-Type".to_string(), "text/plain".to_string()));
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("content_type_text_plain", &r, 415, "content_type_not_json");

    // Content-Type missing.
    headers.retain(|(k, _)| k != "Content-Type");
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("content_type_missing", &r, 415, "content_type_not_json");

    // Body > 16 KiB.
    headers = session_headers(port, &session);
    let big = activate_body("global", &"x".repeat(17_000));
    assert!(big.len() > 16 * 1024);
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &big,
    );
    check("body_too_large", &r, 413, "body_too_large");

    // Unknown field.
    let with_extra = serde_json::to_vec(&serde_json::json!({
        "scope": "global",
        "reason": "guard test",
        "extra": "x",
    }))
    .unwrap();
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &with_extra,
    );
    check("unknown_field", &r, 400, "unknown_field");

    // Missing session.
    headers = session_headers(port, &session);
    headers.retain(|(k, _)| k != "Cookie");
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("session_missing", &r, 401, "session_invalid");

    // Invalid session.
    headers = session_headers(port, &session);
    headers.retain(|(k, _)| k != "Cookie");
    headers.push((
        "Cookie".to_string(),
        "aiges_session=not-a-session".to_string(),
    ));
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("session_invalid", &r, 401, "session_invalid");

    // CSRF missing.
    headers = session_headers(port, &session);
    headers.retain(|(k, _)| k != "X-CSRF-Token");
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("csrf_missing", &r, 403, "csrf_invalid");

    // CSRF wrong.
    headers = session_headers(port, &session);
    headers.retain(|(k, _)| k != "X-CSRF-Token");
    headers.push(("X-CSRF-Token".to_string(), "0".repeat(64)));
    let r = send_req(
        port,
        "POST",
        "/v1/kill-switch/activate",
        &host,
        &headers,
        &body,
    );
    check("csrf_wrong", &r, 403, "csrf_invalid");

    // Login unknown field.
    let login_extra = serde_json::to_vec(&serde_json::json!({
        "device_token": token,
        "extra": true,
    }))
    .unwrap();
    let r = send_req(
        port,
        "POST",
        "/v1/session",
        &host,
        &[
            ("Origin".to_string(), origin.clone()),
            ("Content-Type".to_string(), "application/json".to_string()),
        ],
        &login_extra,
    );
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], "unknown_field");

    // Logout unknown field.
    let logout_extra = serde_json::to_vec(&serde_json::json!({ "extra": 1 })).unwrap();
    let r = authed(port, &session, "DELETE", "/v1/session", &logout_extra);
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], "unknown_field");

    // Deactivate confirm not exact.
    let bad_confirm = deactivate_body("global", "guard test", "buka kill switch");
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &bad_confirm,
    );
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], "confirm_invalid");

    // Invalid scope and empty reason.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("account:global", "guard test"),
    );
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], "invalid_scope");
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "   "),
    );
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], "invalid_reason");

    assert_eq!(kill_switch_event_count(&db), 0);

    // Same session still works after rejected commands; valid activation succeeds.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "guard test ok"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let json = r.json();
    assert_eq!(json["status_changed"], true);
    assert_eq!(json["actor"], format!("user:{device_id}"));
    assert_eq!(json["status"]["effective_active"], true);
    assert_eq!(kill_switch_event_count(&db), 1);

    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &deactivate_body("global", "guard test off", "BUKA KILL SWITCH"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["status"]["effective_active"], false);
    assert_eq!(kill_switch_event_count(&db), 2);
    stop_server(srv);
}

// ── Criterion 3: token secrecy ─────────────────────────────────────────────

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

fn assert_no_token_in_dir(dir: &Path, token: &str) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !contains_bytes(&bytes, token.as_bytes()),
                "raw token leaked into file {}",
                path.display()
            );
        }
    }
}

#[test]
fn k3_token_never_leaks_db_logs_responses_debug_or_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (device_id, token) = add_device_cli(&db, "owner");

    // CLI list output must not contain the token.
    let list = Command::new(bin())
        .args(["api-device", "list", "--db", db.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(list.status.success());
    let list_out = String::from_utf8_lossy(&list.stdout);
    assert!(!list_out.contains(&token), "api-device list leaked token");
    assert!(list_out.contains(&device_id));

    // DB files (incl. WAL/SHM) must contain the hash, never the token.
    let store = SqliteMarketStore::open_existing_read_only(&db).unwrap();
    let stored_hash: String = db_conn(&db)
        .query_row(
            "SELECT token_hash_sha256 FROM api_device_events WHERE device_id = ?1",
            params![device_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored_hash, hash_api_device_token(&token));
    assert_ne!(stored_hash, token);
    let devices = list_api_devices(&store).unwrap();
    assert!(
        !format!("{devices:?}").contains(&token),
        "Debug leaked token"
    );
    let record = authenticate_api_device_token(&store, &token)
        .unwrap()
        .expect("token authenticates");
    assert!(
        !format!("{record:?}").contains(&token),
        "Debug leaked token"
    );
    drop(store);
    assert_no_token_in_dir(tmp.path(), &token);

    // Start server with stdout/stderr captured to files.
    let port = free_port();
    let out_path = tmp.path().join("server.out");
    let err_path = tmp.path().join("server.err");
    let mut cmd = Command::new(bin());
    cmd.args([
        "serve-api",
        "--db",
        db.to_str().unwrap(),
        "--port",
        &port.to_string(),
    ]);
    cmd.stdout(Stdio::from(std::fs::File::create(&out_path).unwrap()));
    cmd.stderr(Stdio::from(std::fs::File::create(&err_path).unwrap()));
    let srv = cmd.spawn().unwrap();
    wait_port(port);

    let mut raw_responses = Vec::new();

    // Unknown token login: uniform 401, no token echoed.
    let wrong_token = "0".repeat(64);
    let r = login(port, &wrong_token);
    assert_eq!(r.status, 401);
    assert_eq!(r.json()["error"], "login_failed");
    raw_responses.push(r.raw);

    // Malformed body containing the real token: error must not echo it.
    let malformed = format!("{{\"device_token\":\"{token}\"");
    let r = send_req(
        port,
        "POST",
        "/v1/session",
        &format!("127.0.0.1:{port}"),
        &[
            ("Origin".to_string(), format!("http://127.0.0.1:{port}")),
            ("Content-Type".to_string(), "application/json".to_string()),
        ],
        malformed.as_bytes(),
    );
    assert_eq!(r.status, 400);
    raw_responses.push(r.raw);

    // Unknown field with the real token: error must not echo it.
    let with_extra = serde_json::to_vec(&serde_json::json!({
        "device_token": token,
        "extra": 1,
    }))
    .unwrap();
    let r = send_req(
        port,
        "POST",
        "/v1/session",
        &format!("127.0.0.1:{port}"),
        &[
            ("Origin".to_string(), format!("http://127.0.0.1:{port}")),
            ("Content-Type".to_string(), "application/json".to_string()),
        ],
        &with_extra,
    );
    assert_eq!(r.status, 400);
    raw_responses.push(r.raw);

    // Successful login + commands: responses never contain the device token.
    let session = login_ok(port, &token);
    raw_responses.push(format!(
        "set-cookie={} csrf={}",
        session.cookie, session.csrf
    ));
    raw_responses.push(get(port, "/v1/status").raw);
    raw_responses.push(get(port, "/v1/kill-switch").raw);
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "secrecy"),
    );
    assert_eq!(r.status, 200);
    raw_responses.push(r.raw);
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &deactivate_body("global", "secrecy off", "BUKA KILL SWITCH"),
    );
    assert_eq!(r.status, 200);
    raw_responses.push(r.raw);
    let r = authed(port, &session, "DELETE", "/v1/session", b"{}");
    assert_eq!(r.status, 200);
    raw_responses.push(r.raw);

    for (idx, raw) in raw_responses.iter().enumerate() {
        assert!(!raw.contains(&token), "response #{idx} leaked token: {raw}");
    }

    // Audit rows in DB and Debug do not contain the token.
    let store = SqliteMarketStore::open_existing_read_only(&db).unwrap();
    let events = list_api_command_events(&store).unwrap();
    assert!(!events.is_empty());
    assert!(
        !format!("{events:?}").contains(&token),
        "Debug leaked token"
    );
    drop(store);

    stop_server(srv);
    assert_no_token_in_dir(tmp.path(), &token);

    // Revoke output must not contain the token either.
    let revoke_out = revoke_device_cli(&db, &device_id);
    assert!(
        !revoke_out.contains(&token),
        "api-device revoke leaked token"
    );
    assert_no_token_in_dir(tmp.path(), &token);
}

#[test]
fn k_login_failed_is_rate_limited_globally_and_uniform() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, token) = add_device_cli(&db, "owner");
    let (_revoked_id, revoked_token) = add_device_cli(&db, "revoked");
    let revoked_id = _revoked_id.clone();
    revoke_device_cli(&db, &revoked_id);
    let port = free_port();
    let srv = start_server(&db, port, &[]);

    let wrong = "f".repeat(64);
    let t0 = Instant::now();
    let r1 = login(port, &wrong);
    let d1 = t0.elapsed();
    assert_eq!(r1.status, 401);
    assert_eq!(r1.json()["error"], "login_failed");
    assert!(
        d1 >= Duration::from_millis(80),
        "first failure delay {d1:?}"
    );

    let t0 = Instant::now();
    let r2 = login(port, &wrong);
    let d2 = t0.elapsed();
    assert_eq!(r2.status, 401);
    assert_eq!(r2.json()["error"], "login_failed");
    assert_eq!(r1.body, r2.body, "failure responses must not differ");
    assert!(
        d2 >= Duration::from_millis(150),
        "second failure delay {d2:?}"
    );

    // Successful login resets the global limiter.
    let session = login_ok(port, &token);
    assert_eq!(session.csrf.len(), 64);

    // Revoked device and unknown device yield the same response (no reason leak).
    let t0 = Instant::now();
    let r3 = login(port, &revoked_token);
    let d3 = t0.elapsed();
    assert_eq!(r3.status, 401);
    assert_eq!(
        r3.body, r1.body,
        "revoked vs unknown must be indistinguishable"
    );
    assert!(d3 >= Duration::from_millis(80), "post-reset delay {d3:?}");
    stop_server(srv);
}

// ── Criterion 4: revoked, idle, absolute, restart, logout ──────────────────

#[test]
fn k4_revoked_device_session_rejected_next_request() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);

    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "before revoke"),
    );
    assert_eq!(r.status, 200);
    assert_eq!(kill_switch_event_count(&db), 1);

    let revoke_out = revoke_device_cli(&db, &device_id);
    assert!(revoke_out.contains("revoked"));
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &deactivate_body("global", "after revoke", "BUKA KILL SWITCH"),
    );
    assert_eq!(r.status, 401);
    assert_eq!(r.json()["error"], "session_invalid");
    assert_eq!(kill_switch_event_count(&db), 1, "revoked must not write");

    let r = login(port, &token);
    assert_eq!(r.status, 401, "revoked token cannot login");
    assert_eq!(r.json()["error"], "login_failed");
    stop_server(srv);
}

#[test]
fn k4_idle_session_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(
        &db,
        port,
        &[
            "--session-idle-seconds",
            "1",
            "--session-absolute-seconds",
            "60",
        ],
    );
    let session = login_ok(port, &token);
    std::thread::sleep(Duration::from_millis(1300));
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "idle"),
    );
    assert_eq!(r.status, 401);
    assert_eq!(r.json()["error"], "session_invalid");
    assert_eq!(kill_switch_event_count(&db), 0);
    stop_server(srv);
}

#[test]
fn k4_absolute_expiry_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(
        &db,
        port,
        &[
            "--session-idle-seconds",
            "60",
            "--session-absolute-seconds",
            "1",
        ],
    );
    let session = login_ok(port, &token);
    std::thread::sleep(Duration::from_millis(1300));
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "absolute"),
    );
    assert_eq!(r.status, 401);
    assert_eq!(r.json()["error"], "session_invalid");
    assert_eq!(kill_switch_event_count(&db), 0);
    stop_server(srv);
}

#[test]
fn k4_server_restart_loses_all_sessions() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);
    stop_server(srv);

    let srv = start_server(&db, port, &[]);
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "after restart"),
    );
    assert_eq!(r.status, 401);
    assert_eq!(r.json()["error"], "session_invalid");
    assert_eq!(kill_switch_event_count(&db), 0);
    stop_server(srv);
}

#[test]
fn k4_logout_invalidates_session() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);

    let r = authed(port, &session, "DELETE", "/v1/session", b"{}");
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["logged_out"], true);
    let set_cookie = r.header("set-cookie").expect("clear cookie header");
    assert!(set_cookie.contains("Max-Age=0"));

    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "after logout"),
    );
    assert_eq!(r.status, 401);
    assert_eq!(r.json()["error"], "session_invalid");
    assert_eq!(kill_switch_event_count(&db), 0);
    stop_server(srv);
}

// ── Criterion 5: cross-process API <-> CLI kill switch + token revocation ──

#[test]
fn k5_api_and_cli_kill_switch_and_token_revocation_cross_process() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (device_id, token) = add_device_cli(&db, "owner");
    issue_unused_token(&db, "tok-api-1", "acc-1");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);
    let actor = format!("user:{device_id}");

    // API activation revokes unused order tokens and is readable by CLI.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "api activation"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let json = r.json();
    assert_eq!(json["status_changed"], true);
    assert_eq!(json["actor"], actor);
    assert_eq!(json["status"]["effective_active"], true);
    assert_eq!(json["status"]["last_event"]["actor"], actor);
    assert_eq!(token_revoked_count(&db, "tok-api-1"), 1);
    assert_eq!(last_kill_switch_actor(&db).as_deref(), Some(actor.as_str()));

    let cli_status = Command::new(bin())
        .args([
            "kill-switch",
            "status",
            "--db",
            db.to_str().unwrap(),
            "--scope",
            "global",
        ])
        .output()
        .unwrap();
    assert!(cli_status.status.success());
    let status_json: serde_json::Value = serde_json::from_slice(&cli_status.stdout).unwrap();
    assert_eq!(status_json["effective_active"], true);
    assert_eq!(status_json["last_event"]["actor"], actor);
    assert_eq!(
        status_json["last_event"]["reason_code"],
        "manual_activation"
    );

    // Activating twice still succeeds.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "api activation twice"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["status"]["effective_active"], true);
    assert_eq!(kill_switch_event_count(&db), 2);

    // API deactivate is visible to CLI.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &deactivate_body("global", "api deactivation", "BUKA KILL SWITCH"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["status"]["effective_active"], false);
    let cli_status = Command::new(bin())
        .args([
            "kill-switch",
            "status",
            "--db",
            db.to_str().unwrap(),
            "--scope",
            "global",
        ])
        .output()
        .unwrap();
    assert!(cli_status.status.success());
    let status_json: serde_json::Value = serde_json::from_slice(&cli_status.stdout).unwrap();
    assert_eq!(status_json["effective_active"], false);

    // Vice versa: CLI activation revokes unused tokens and API read sees it.
    issue_unused_token(&db, "tok-cli-1", "acc-2");
    let cli_on = Command::new(bin())
        .args([
            "kill-switch",
            "on",
            "--db",
            db.to_str().unwrap(),
            "--scope",
            "global",
            "--reason",
            "cli activation",
            "--actor",
            "cli:owner",
        ])
        .output()
        .unwrap();
    assert!(
        cli_on.status.success(),
        "{}",
        String::from_utf8_lossy(&cli_on.stderr)
    );
    assert_eq!(token_revoked_count(&db, "tok-cli-1"), 1);

    let r = get(port, "/v1/kill-switch");
    assert_eq!(r.status, 200, "{}", r.body);
    let json = r.json();
    assert_eq!(json["api_version"], "v1");
    assert_eq!(json["read_failed"], false);
    assert_eq!(json["global"]["effective_active"], true);
    assert_eq!(json["global"]["state_source"], "event_log");
    assert_eq!(json["global"]["last_event"]["actor"], "cli:owner");

    // Account scope status is returned by GET /v1/kill-switch.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("account:acc-2", "account activation"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let json = r.json();
    assert_eq!(json["status"]["active"], true);
    assert_eq!(json["status"]["scope"]["account_id"], "acc-2");
    assert_eq!(json["status"]["last_event"]["actor"], actor);

    let r = get(port, "/v1/kill-switch");
    assert_eq!(r.status, 200, "{}", r.body);
    let json = r.json();
    let accounts = json["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0]["scope"]["account_id"], "acc-2");
    assert_eq!(accounts[0]["effective_active"], true);
    assert_eq!(accounts[0]["state_source"], "event_log");
    assert_eq!(accounts[0]["last_event"]["actor"], actor);

    let r = get(port, "/v1/kill-switch?account_id=acc-2");
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["accounts"][0]["scope"]["account_id"], "acc-2");

    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &deactivate_body("account:acc-2", "account deactivation", "BUKA KILL SWITCH"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    // Global kill switch is still active from CLI (above), so effective_active stays true.
    // The scope-level `active` for account:acc-2 must be false after deactivation.
    assert_eq!(r.json()["status"]["active"], false);
    assert_eq!(r.json()["status"]["effective_active"], true);
    stop_server(srv);
}

// ── Criterion 6: read failure fail-closed; locked DB 503 unchanged ─────────

#[test]
fn k6_read_failure_reports_active_with_marker_http_200() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, _token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);

    let r = get(port, "/v1/kill-switch");
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["read_failed"], false);

    std::fs::remove_file(&db).unwrap();
    let r = get(port, "/v1/kill-switch");
    assert_eq!(r.status, 200, "read failure must still be HTTP 200");
    let json = r.json();
    assert_eq!(json["read_failed"], true);
    assert_eq!(json["global"]["active"], true);
    assert_eq!(json["global"]["effective_active"], true);
    assert_eq!(json["global"]["state_source"], "fail_closed_unreadable");
    assert!(json["global"]["fail_closed_reason"].is_string());
    stop_server(srv);
}

#[test]
fn k6_locked_db_returns_503_and_status_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);
    assert_eq!(kill_switch_event_count(&db), 0);

    let lock = rusqlite::Connection::open(&db).unwrap();
    lock.busy_timeout(Duration::from_secs(5)).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE;").unwrap();

    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "locked"),
    );
    assert_eq!(r.status, 503, "locked DB must be 503: {}", r.body);
    let json = r.json();
    assert_eq!(json["error"], "database_unavailable");
    assert_eq!(json["status_changed"], false);
    assert_eq!(json["message"], "status tidak berubah");

    lock.execute_batch("ROLLBACK;").unwrap();
    drop(lock);
    assert_eq!(
        kill_switch_event_count(&db),
        0,
        "status must not change when DB is locked"
    );

    // After the lock is released the same command succeeds.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "unlocked"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(kill_switch_event_count(&db), 1);
    stop_server(srv);
}

// ── Criterion 7: actor always logged-in device, never from body ────────────

#[test]
fn k7_actor_always_logged_in_device_never_from_body() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (device_id, token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);
    let session = login_ok(port, &token);
    let expected_actor = format!("user:{device_id}");

    // Body tries to set actor: unknown field is rejected and DB unchanged.
    let with_actor = serde_json::to_vec(&serde_json::json!({
        "scope": "global",
        "reason": "actor test",
        "actor": "attacker",
    }))
    .unwrap();
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &with_actor,
    );
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], "unknown_field");
    assert_eq!(kill_switch_event_count(&db), 0);

    // Valid activation records the logged-in device as actor.
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &activate_body("global", "actor test valid"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let json = r.json();
    assert_eq!(json["actor"], expected_actor);
    assert_eq!(json["status"]["last_event"]["actor"], expected_actor);
    assert_eq!(
        last_kill_switch_actor(&db).as_deref(),
        Some(expected_actor.as_str())
    );

    // Deactivate body also tries actor: rejected, status remains active.
    let with_actor = serde_json::to_vec(&serde_json::json!({
        "scope": "global",
        "reason": "actor test off",
        "confirm": "BUKA KILL SWITCH",
        "actor": "attacker",
    }))
    .unwrap();
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &with_actor,
    );
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], "unknown_field");
    assert_eq!(kill_switch_event_count(&db), 1);

    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/deactivate",
        &deactivate_body("global", "actor test off valid", "BUKA KILL SWITCH"),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let json = r.json();
    assert_eq!(json["actor"], expected_actor);
    assert_eq!(json["status"]["last_event"]["actor"], expected_actor);
    assert_eq!(
        last_kill_switch_actor(&db).as_deref(),
        Some(expected_actor.as_str())
    );
    stop_server(srv);
}

// ── Criterion 8: old read endpoints remain sessionless ─────────────────────

#[test]
fn k8_read_endpoints_remain_sessionless() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_device_id, _token) = add_device_cli(&db, "owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);

    assert_eq!(get(port, "/v1/status").status, 200);
    assert_eq!(get(port, "/v1/kill-switch").status, 200);

    // Foreign Host still rejected on read endpoints (old rule).
    let r = send_req(port, "GET", "/v1/status", "evil.example", &[], &[]);
    assert_eq!(r.status, 403);
    stop_server(srv);
}

// ── Kriteria A1: security headers ada di SEMUA respons ───────────────────

/// A1: Content-Security-Policy (dengan frame-ancestors 'none') dan
/// X-Frame-Options: DENY harus ada di setiap respons — 200, 404, 403, 405, 401.
#[test]
fn k_fix_a1_security_headers_on_all_responses() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_, token) = add_device_cli(&db, "a1-owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);

    let check_headers = |resp: &Resp, label: &str| {
        let csp = resp
            .header("content-security-policy")
            .unwrap_or_else(|| panic!("{label}: CSP header missing"));
        assert!(
            csp.contains("frame-ancestors 'none'"),
            "{label}: CSP must contain frame-ancestors 'none', got: {csp}"
        );
        let xfo = resp
            .header("x-frame-options")
            .unwrap_or_else(|| panic!("{label}: X-Frame-Options header missing"));
        assert_eq!(
            xfo.to_uppercase(),
            "DENY",
            "{label}: X-Frame-Options must be DENY"
        );
    };

    // 200 GET read endpoint
    let r = get(port, "/v1/status");
    assert_eq!(r.status, 200, "200 status");
    check_headers(&r, "200 /v1/status");

    // 404 fallback
    let r = get(port, "/no/such/path");
    assert_eq!(r.status, 404, "404");
    check_headers(&r, "404");

    // 403 — Host invalid
    let r = send_req(port, "GET", "/v1/status", "evil.example", &[], &[]);
    assert_eq!(r.status, 403, "403 host");
    check_headers(&r, "403 host invalid");

    // 405 — POST ke read-only path
    let r = send_req(
        port,
        "PATCH",
        "/v1/kill-switch/activate",
        &format!("127.0.0.1:{port}"),
        &[("Origin".to_string(), format!("http://127.0.0.1:{port}"))],
        &[],
    );
    assert_eq!(r.status, 405, "405 PATCH");
    check_headers(&r, "405 PATCH");

    // 401 — login token salah
    let body = serde_json::to_vec(&serde_json::json!({ "device_token": "0".repeat(64) })).unwrap();
    let r = send_req(
        port,
        "POST",
        "/v1/session",
        &format!("127.0.0.1:{port}"),
        &[
            ("Origin".to_string(), format!("http://127.0.0.1:{port}")),
            ("Content-Type".to_string(), "application/json".to_string()),
        ],
        &body,
    );
    assert_eq!(r.status, 401, "401 bad token");
    check_headers(&r, "401 bad token");

    // 400 — field asing setelah login
    let session = login_ok(port, &token);
    let bad_body =
        serde_json::to_vec(&serde_json::json!({"scope":"global","reason":"ok","actor":"injected"}))
            .unwrap();
    let r = authed(
        port,
        &session,
        "POST",
        "/v1/kill-switch/activate",
        &bad_body,
    );
    assert_eq!(r.status, 400, "400 unknown field");
    check_headers(&r, "400 unknown field");

    stop_server(srv);
    let _ = token;
}

// ── Kriteria A1: header keamanan juga pada 200 berkas statis (--web-dir) ──

#[test]
fn k_fix_a1_static_200_has_frame_headers() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let web_dir = tmp.path().join("web");
    std::fs::create_dir_all(&web_dir).unwrap();
    std::fs::write(web_dir.join("index.html"), "<!doctype html><p>ok</p>").unwrap();
    let port = free_port();
    let srv = start_server(&db, port, &["--web-dir", web_dir.to_str().unwrap()]);

    let r = get(port, "/");
    assert_eq!(r.status, 200, "static index must be served: {}", r.raw);
    let csp = r
        .header("content-security-policy")
        .expect("static 200 must include CSP");
    assert!(
        csp.contains("frame-ancestors 'none'"),
        "static 200 CSP must contain frame-ancestors 'none', got: {csp}"
    );
    assert_eq!(
        r.header("x-frame-options")
            .map(|v| v.to_uppercase())
            .as_deref(),
        Some("DENY"),
        "static 200 must include X-Frame-Options: DENY"
    );
    assert!(r.body.contains("ok"), "static body must be served");

    stop_server(srv);
}

// ── Kriteria A2: audit UNKNOWN_DEVICE dibatasi ≤ 30 baris/60 s per alasan ─

/// A2a: 300 permintaan dengan Origin asing menambah ≤ 30 baris di DB,
/// bukan 300. Penolakannya sendiri tetap terjadi (tidak ada perubahan pada
/// kode HTTP yang dikembalikan).
#[test]
fn k_fix_a2_unknown_device_audit_capped_at_30_per_reason() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let port = free_port();
    let srv = start_server(&db, port, &[]);

    let before = audit_event_count(&db);

    // 300 permintaan dengan Origin asing (Host sah → alasan "origin_mismatch")
    for _ in 0..300 {
        let r = send_req(
            port,
            "POST",
            "/v1/kill-switch/activate",
            &format!("127.0.0.1:{port}"),
            &[
                ("Origin".to_string(), "http://evil.example".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            b"{}",
        );
        // Setiap permintaan tetap ditolak (403)
        assert_eq!(r.status, 403, "must still reject");
    }

    let after = audit_event_count(&db);
    let added = after - before;
    assert!(
        added <= 30,
        "unknown-device audit rows must be ≤ 30, got {added}"
    );
    assert!(added > 0, "at least one audit row must be written");

    stop_server(srv);
}

/// A2c: sesudah banjir 300 penolakan Origin asing (alasan origin_mismatch),
/// satu login gagal menambah tepat 1 baris `login_failed` dan satu login sah
/// menambah tepat 1 baris `login_succeeded`.
#[test]
fn k_fix_a2_login_failed_and_succeeded_audited_after_origin_flood() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_, token) = add_device_cli(&db, "a2c-owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);

    for _ in 0..300 {
        let r = send_req(
            port,
            "POST",
            "/v1/kill-switch/activate",
            &format!("127.0.0.1:{port}"),
            &[
                ("Origin".to_string(), "http://evil.example".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            b"{}",
        );
        assert_eq!(r.status, 403, "must still reject");
    }

    let failed_before = audit_reason_count(&db, "login_failed");
    let r = login(port, &"0".repeat(64));
    assert_eq!(r.status, 401, "bad token must fail login");
    assert_eq!(
        audit_reason_count(&db, "login_failed") - failed_before,
        1,
        "one failed login must add exactly one login_failed row after flood"
    );

    let succeeded_before = audit_reason_count(&db, "login_succeeded");
    let _session = login_ok(port, &token);
    assert_eq!(
        audit_reason_count(&db, "login_succeeded") - succeeded_before,
        1,
        "one valid login must add exactly one login_succeeded row"
    );

    stop_server(srv);
}

/// A2b: perangkat yang sudah dikenal — CSRF salah — SELALU dicatat (40 penolakan = 40 baris).
#[test]
fn k_fix_a2_known_device_csrf_rejections_always_audited() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let (_, token) = add_device_cli(&db, "a2b-owner");
    let port = free_port();
    let srv = start_server(&db, port, &[]);

    let session = login_ok(port, &token);
    let before = audit_event_count(&db);

    // 40 permintaan dengan CSRF salah dari perangkat yang sudah masuk
    let body =
        serde_json::to_vec(&serde_json::json!({"scope":"global","reason":"csrf test"})).unwrap();
    for _ in 0..40 {
        let headers = vec![
            ("Origin".to_string(), format!("http://127.0.0.1:{port}")),
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Cookie".to_string(), session.cookie.clone()),
            ("X-CSRF-Token".to_string(), "0".repeat(64)),
        ];
        let r = send_req(
            port,
            "POST",
            "/v1/kill-switch/activate",
            &format!("127.0.0.1:{port}"),
            &headers,
            &body,
        );
        assert_eq!(r.status, 403, "csrf_invalid must still return 403");
    }

    let after = audit_event_count(&db);
    assert_eq!(
        after - before,
        40,
        "known-device CSRF rejections must ALL be audited (40 expected)"
    );

    stop_server(srv);
    let _ = token;
}

// ── Kriteria 1: DB v18→v19 dan v17→v19: data lama tidak berubah ──────────

/// Simulasi upgrade DB versi 18 → 19: hapus entri migrasi v19 dari
/// schema_migrations, buka ulang dengan SqliteMarketStore, pastikan tabel
/// api_device_events dan api_command_events terbentuk dan data lama utuh.
#[test]
fn k_migration_v18_to_v19_data_intact() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());

    // Buka DB sekali untuk memicu semua migrasi (v1–v19)
    {
        drop(SqliteMarketStore::open(&db).unwrap());
        // Tambah data ke tabel lama
        db_conn(&db)
            .execute(
                "INSERT INTO kill_switch_events
                 (scope_type, scope_key, state, trigger_source, actor, reason_code,
                  reason_detail, recorded_at)
                 VALUES ('global','global','active','manual','user:owner','test',
                         'upgrade test','2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
    }

    // Simulasi DB v18: hapus entri migrasi v19–v21 dan drop tabel v19–v21
    {
        let conn = db_conn(&db);
        conn.execute("DELETE FROM schema_migrations WHERE version >= 19", [])
            .unwrap();
        conn.execute_batch(
            "DROP TABLE IF EXISTS drawdown_peak_resets;
             DROP TABLE IF EXISTS dispatch_leases;
             DROP TABLE IF EXISTS equity_observations;
             DROP TABLE IF EXISTS position_reconciliation_events;
             DROP TABLE IF EXISTS reconciliation_findings;
             DROP TABLE IF EXISTS reconciliation_runs;
             DROP TABLE IF EXISTS entry_activation_events;
             DROP TABLE IF EXISTS engine_runs;
             DROP TABLE IF EXISTS api_device_events;
             DROP TABLE IF EXISTS api_command_events;
             DROP TABLE IF EXISTS listing_registry_versions;
             DROP TABLE IF EXISTS market_profile_versions;
             DROP TABLE IF EXISTS order_assessment_evidence;
             DROP TABLE IF EXISTS position_stop_loss_changes;
             DROP TABLE IF EXISTS saksi_fill_run_closures;
             DROP TABLE IF EXISTS saksi_fill_results;
             DROP TABLE IF EXISTS saksi_fill_run_signals;
             DROP TABLE IF EXISTS saksi_fill_runs;",
        )
        .unwrap();
        let ver: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(ver, 18, "DB must be at version 18 after simulated rollback");
    }

    // Buka kembali: migrasi v19 dan v20 harus berjalan otomatis
    SqliteMarketStore::open(&db).unwrap();

    // Verifikasi v20 terpasang (via rusqlite langsung)
    let conn = db_conn(&db);
    let ver: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(ver, 23, "DB must be upgraded to latest version 23");

    let has_devices: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='api_device_events'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(has_devices, 1, "api_device_events must exist after upgrade");

    let ks: i64 = conn
        .query_row("SELECT COUNT(*) FROM kill_switch_events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        ks, 1,
        "kill_switch_events data must be intact after upgrade"
    );

    let ok: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok", "PRAGMA integrity_check must be ok after upgrade");
}

/// Simulasi upgrade DB versi 17 → 19: hapus entri v18 dan v19 dari
/// schema_migrations, drop tabel v18 dan v19, buka ulang.
#[test]
fn k_migration_v17_to_v19_data_intact() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());

    // Buka DB sekali untuk memicu semua migrasi
    {
        drop(SqliteMarketStore::open(&db).unwrap());
        db_conn(&db)
            .execute(
                "INSERT INTO kill_switch_events
                 (scope_type, scope_key, state, trigger_source, actor, reason_code,
                  reason_detail, recorded_at)
                 VALUES ('global','global','active','manual','user:owner','test',
                         'v17 upgrade test','2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
    }

    // Simulasi DB v17: hapus v18–v20, drop tabel mereka
    {
        let conn = db_conn(&db);
        conn.execute("DELETE FROM schema_migrations WHERE version >= 18", [])
            .unwrap();
        conn.execute_batch(
            "DROP TABLE IF EXISTS drawdown_peak_resets;
             DROP TABLE IF EXISTS dispatch_leases;
             DROP TABLE IF EXISTS equity_observations;
             DROP TABLE IF EXISTS position_reconciliation_events;
             DROP TABLE IF EXISTS reconciliation_findings;
             DROP TABLE IF EXISTS reconciliation_runs;
             DROP TABLE IF EXISTS entry_activation_events;
             DROP TABLE IF EXISTS engine_runs;
             DROP TABLE IF EXISTS api_device_events;
             DROP TABLE IF EXISTS api_command_events;
             DROP TABLE IF EXISTS order_submissions;
             DROP TABLE IF EXISTS order_broker_updates;
             DROP TABLE IF EXISTS position_close_requests;
             DROP TABLE IF EXISTS position_close_events;
             DROP TABLE IF EXISTS listing_registry_versions;
             DROP TABLE IF EXISTS market_profile_versions;
             DROP TABLE IF EXISTS order_assessment_evidence;
             DROP TABLE IF EXISTS position_stop_loss_changes;
             DROP TABLE IF EXISTS saksi_fill_run_closures;
             DROP TABLE IF EXISTS saksi_fill_results;
             DROP TABLE IF EXISTS saksi_fill_run_signals;
             DROP TABLE IF EXISTS saksi_fill_runs;",
        )
        .unwrap();
        let ver: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(ver, 17, "DB must be at version 17 after simulated rollback");
    }

    // Buka kembali: migrasi v18, v19, dan v20 harus berjalan
    SqliteMarketStore::open(&db).unwrap();

    let conn = db_conn(&db);
    let ver: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(ver, 23, "DB must reach latest version 23 from v17");

    let has_orders: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='order_submissions'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        has_orders, 1,
        "order_submissions (v18) must exist after upgrade"
    );

    let has_devices: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='api_device_events'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        has_devices, 1,
        "api_device_events (v19) must exist after upgrade"
    );

    let ks: i64 = conn
        .query_row("SELECT COUNT(*) FROM kill_switch_events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        ks, 1,
        "kill_switch_events data must be intact after v17→v19 upgrade"
    );

    let ok: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        ok, "ok",
        "PRAGMA integrity_check must be ok after v17→v19 upgrade"
    );
}

// Unused import guard for add_api_device in this integration test build.
#[test]
fn k_storage_helper_add_device_direct() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_db(tmp.path());
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let token = "a".repeat(64);
    let hash = hash_api_device_token(&token);
    let summary = add_api_device(
        &mut store,
        "dev-direct-1",
        "direct",
        &hash,
        "cli:owner",
        chrono::Utc::now(),
    )
    .unwrap();
    assert_eq!(summary.device_id, "dev-direct-1");
    assert!(!summary.revoked);
}
