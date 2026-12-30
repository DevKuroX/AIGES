//! P15-03 PoC: direct SQL token forgery attack against the live order dispatcher.
//!
//! Uses a local ephemeral HTTPS mock Exness server on `127.0.0.1:0` only — zero external
//! network, zero real credentials, zero contact with `~/.config/aiges`.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration as StdDuration;

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::{
    AuthorizationOrigin, Clock, ConsumeAuthorizationTokenRequest, Decimal, DrawdownLimits,
    IssueAuthorizationTokenRequest, NewOrderRequest, OrderDirection,
};
use aiges_execution::{ExnessExecutionAdapter, InstrumentConstraints, OpenPositionRequest, Side};
use aiges_storage::SqliteMarketStore;
use aiges_worker::account_safety::run_reconciliation_cycle;
use aiges_worker::orders::{submit_manual_order, OrderSubmissionOutcome, SubmitOrderConfig};
use chrono::{DateTime, Utc};
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, KeyPair};
use rusqlite::params;
use rust_decimal_macros::dec;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{json, Value};
use tempfile::TempDir;

const TEST_ACCOUNT_NUM: &str = "123456";
const TEST_INTERNAL_ACC: &str = "acc-demo-p1503";
const TEST_API_KEY: &str = "mock-api-key-p1503";
const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

#[derive(Clone)]
struct AdvancingClock {
    current_ms: Arc<AtomicI64>,
    step_ms: i64,
}

impl AdvancingClock {
    fn new(iso: &str, step_ms: i64) -> Self {
        let dt = DateTime::parse_from_rfc3339(iso)
            .unwrap()
            .with_timezone(&Utc);
        Self {
            current_ms: Arc::new(AtomicI64::new(dt.timestamp_millis())),
            step_ms,
        }
    }

    fn peek(&self) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp_millis(self.current_ms.load(Ordering::SeqCst))
            .expect("valid timestamp")
    }
}

impl Clock for AdvancingClock {
    fn now(&self) -> DateTime<Utc> {
        let prev = self.current_ms.fetch_add(self.step_ms, Ordering::SeqCst);
        DateTime::<Utc>::from_timestamp_millis(prev + self.step_ms).expect("valid timestamp")
    }
}

fn constraints() -> InstrumentConstraints {
    InstrumentConstraints::new(dec!(0.01), dec!(100), dec!(0.01), 5)
}

fn make_open_req() -> OpenPositionRequest {
    OpenPositionRequest::new(
        "EURUSD",
        Side::Buy,
        dec!(0.01),
        dec!(1.09500),
        dec!(1.10400),
        constraints(),
    )
}

fn make_issue_req(token_id: &str, account_id: &str) -> IssueAuthorizationTokenRequest {
    IssueAuthorizationTokenRequest {
        token_id: token_id.to_string(),
        request_hash_sha256: HASH_A.to_string(),
        account_id: account_id.to_string(),
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        max_volume: dec!(0.01),
        worst_price: dec!(1.10500),
        stop_loss: dec!(1.09500),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_B.to_string(),
        warnings_hash_sha256: HASH_C.to_string(),
        actor: "owner".to_string(),
        ttl_seconds: 60,
    }
}

fn make_consume_req(
    token_id: &str,
    consumption_id: &str,
    account_id: &str,
    actor: &str,
) -> ConsumeAuthorizationTokenRequest {
    ConsumeAuthorizationTokenRequest {
        token_id: token_id.to_string(),
        consumption_id: consumption_id.to_string(),
        request_hash_sha256: HASH_A.to_string(),
        account_id: account_id.to_string(),
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        requested_volume: dec!(0.01),
        requested_price: dec!(1.10400),
        requested_stop_loss: dec!(1.09500),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_B.to_string(),
        warnings_hash_sha256: HASH_C.to_string(),
        actor: actor.to_string(),
    }
}

fn make_order_req(order_id: &str, account_id: &str) -> NewOrderRequest {
    NewOrderRequest {
        order_id: order_id.to_string(),
        request_hash_sha256: HASH_A.to_string(),
        account_id: account_id.to_string(),
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        requested_volume: dec!(0.01),
        worst_price: dec!(1.10500),
        stop_loss: dec!(1.09500),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_B.to_string(),
        warnings_hash_sha256: HASH_C.to_string(),
        actor: "owner".to_string(),
    }
}

fn test_creds(base_url: &str) -> ExnessCredentials {
    let map = HashMap::from([
        ("EXN_APIKEY".to_string(), TEST_API_KEY.to_string()),
        ("EXN_PRIVATE_KEY".to_string(), "07".repeat(32)),
        (
            "EXN_DEMO_ACCOUNT_ID".to_string(),
            TEST_ACCOUNT_NUM.to_string(),
        ),
        ("EXN_DISCOVERY_BASE_URL".to_string(), base_url.to_string()),
    ]);
    ExnessCredentials::from_map(&map).expect("valid mock credentials")
}

fn json_scalar_to_string(v: &Value, default: &str) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => default.to_string(),
    }
}

#[derive(Clone, Debug)]
struct MockPosition {
    position_id: String,
    instrument: String,
    side: String,
    volume: String,
    sl_price: Option<String>,
    create_time: String,
}

struct MockState {
    clock: AdvancingClock,
    post_positions_count: usize,
    ops: HashMap<String, String>,
    positions: Vec<MockPosition>,
    next_id: u64,
    next_op: u64,
}

struct MockExnessServer {
    base_url: String,
    cert_pem: Vec<u8>,
    state: Arc<Mutex<MockState>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockExnessServer {
    fn start(clock: AdvancingClock) -> Self {
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "AIGES P15-03 Test CA");
        let ca_key = KeyPair::generate().unwrap();
        let ca_cert = ca_params.self_signed(&ca_key).unwrap();

        let leaf_params = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
        let leaf_key = KeyPair::generate().unwrap();
        let leaf_cert = leaf_params.signed_by(&leaf_key, &ca_cert, &ca_key).unwrap();

        let certs = vec![CertificateDer::from(leaf_cert.der().to_vec())];
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
        #[allow(deprecated)]
        let crypto = Arc::new(rustls::crypto::ring::default_provider());
        let tls_cfg = Arc::new(
            ServerConfig::builder_with_provider(crypto)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(certs, key)
                .unwrap(),
        );
        let cert_pem = ca_cert.pem().into_bytes();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("https://127.0.0.1:{port}");

        let state = Arc::new(Mutex::new(MockState {
            clock,
            post_positions_count: 0,
            ops: HashMap::new(),
            positions: Vec::new(),
            next_id: 1000,
            next_op: 5000,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let st_clone = state.clone();
        let stop_clone = stop.clone();
        let url_clone = base_url.clone();

        let handle = thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(StdDuration::from_secs(5)));
                        let tls = tls_cfg.clone();
                        let st = st_clone.clone();
                        let url = url_clone.clone();
                        thread::spawn(move || handle_conn(stream, tls, st, url));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(StdDuration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url,
            cert_pem,
            state,
            stop,
            handle: Some(handle),
        }
    }

    fn adapter(&self) -> ExnessExecutionAdapter {
        ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
            TEST_INTERNAL_ACC,
            test_creds(&self.base_url),
            &self.cert_pem,
            StdDuration::from_secs(2),
        )
        .expect("build mock adapter")
    }

    fn open_requests(&self) -> usize {
        self.state.lock().unwrap().post_positions_count
    }
}

impl Drop for MockExnessServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

type ParsedHttpRequest = (String, String, HashMap<String, String>, Vec<u8>);

fn read_http_request(
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
) -> Option<ParsedHttpRequest> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        match stream.read(&mut tmp) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos;
                }
            }
            Err(_) => return None,
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = HashMap::new();
    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vl = v.trim().to_string();
            if kl == "content-length" {
                content_len = vl.parse().unwrap_or(0);
            }
            headers.insert(kl, vl);
        }
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    Some((method, target, headers, body))
}

fn write_json(
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
    status: u16,
    reason: &str,
    body: &str,
) {
    let bytes = body.as_bytes();
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(bytes);
    let _ = stream.flush();
}

fn handle_conn(
    tcp: TcpStream,
    tls_cfg: Arc<ServerConfig>,
    state: Arc<Mutex<MockState>>,
    base_url: String,
) {
    let Ok(conn) = ServerConnection::new(tls_cfg) else {
        return;
    };
    let mut stream = StreamOwned::new(conn, tcp);
    let Some((method, target, headers, body)) = read_http_request(&mut stream) else {
        return;
    };

    if method == "GET" && target.starts_with("/v1/trading/access-point") {
        let b = json!({ "access_point": base_url, "account_id": TEST_ACCOUNT_NUM }).to_string();
        write_json(&mut stream, 200, "OK", &b);
        return;
    }

    if method == "GET" && target.ends_with("/account") {
        let b = json!({
            "account_id": TEST_ACCOUNT_NUM,
            "stream_id": "s1",
            "account_type": "Standard",
            "create_date": "2026-01-01T00:00:00+00:00",
            "is_demo": true
        })
        .to_string();
        write_json(&mut stream, 200, "OK", &b);
        return;
    }

    if method == "GET" && target.ends_with("/snapshot") {
        let st = state.lock().unwrap();
        let mut positions = Vec::new();
        let mut orders = Vec::new();
        for p in &st.positions {
            positions.push(json!({
                "position_id": p.position_id,
                "direction": p.side,
                "instrument": p.instrument,
                "volume": p.volume,
                "state": "open",
                "create_time": p.create_time,
            }));
            if let Some(ref sl) = p.sl_price {
                orders.push(json!({
                    "order_id": format!("9{}", p.position_id),
                    "position_id": p.position_id,
                    "order_type": "sltp",
                    "state": "placed",
                    "stop_loss_price": sl,
                    "create_time": p.create_time,
                }));
            }
        }
        let b = json!({
            "orders": orders,
            "positions": positions,
            "account_state": {
                "balance": "10000.00",
                "equity": "10000.00",
                "used_margin": "10.00"
            }
        })
        .to_string();
        write_json(&mut stream, 200, "OK", &b);
        return;
    }

    if method == "GET" && target.contains("/operations/") {
        let op_id = target.rsplit('/').next().unwrap_or("");
        let status = state
            .lock()
            .unwrap()
            .ops
            .get(op_id)
            .cloned()
            .unwrap_or_else(|| "pending".to_string());
        let b = json!({
            "operation_id": op_id,
            "status": status,
            "created_at": "2027-01-12T03:00:00Z",
            "updated_at": "2027-01-12T03:00:01Z"
        })
        .to_string();
        write_json(&mut stream, 200, "OK", &b);
        return;
    }

    if method == "POST" && target.ends_with("/positions") {
        let key = headers
            .get("exn-idempotency-key")
            .cloned()
            .unwrap_or_default();
        let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let op_id = {
            let mut st = state.lock().unwrap();
            st.post_positions_count += 1;
            let op_id = st.next_op.to_string();
            st.next_op += 1;
            let pos_id = st.next_id.to_string();
            st.next_id += 1;
            let sl = parsed
                .get("stop_loss_price")
                .filter(|v| !v.is_null())
                .map(|v| json_scalar_to_string(v, "1.09500"));
            let ct = st.clock.peek().to_rfc3339();
            st.ops.insert(op_id.clone(), "confirmed".to_string());
            st.positions.push(MockPosition {
                position_id: pos_id,
                instrument: parsed["instrument"].as_str().unwrap_or("EURUSD").into(),
                side: parsed["side"].as_str().unwrap_or("buy").into(),
                volume: parsed
                    .get("volume")
                    .map(|v| json_scalar_to_string(v, "0.01"))
                    .unwrap_or_else(|| "0.01".into()),
                sl_price: sl,
                create_time: ct,
            });
            op_id
        };
        let b = json!({
            "status": "accepted",
            "operation_id": op_id,
            "client_request_id": key
        })
        .to_string();
        write_json(&mut stream, 202, "Accepted", &b);
        return;
    }

    write_json(&mut stream, 404, "Not Found", "{}");
}

#[test]
fn poc_sql_forged_token_must_send_zero_additional_requests() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("p1503.sqlite");
    let clock = AdvancingClock::new("2027-01-12T03:00:00Z", 1);
    let mock = MockExnessServer::start(clock.clone());
    let adapter = mock.adapter();
    let mut store = SqliteMarketStore::open(&db_path).expect("open fresh DB");

    // Prepare CLEAN runtime state (engine run + CLEAN reconciliation + explicit entry activation).
    let limits = DrawdownLimits::from_toml_str(
        "max_daily_drawdown_pct = \"0.05\"\nmax_weekly_drawdown_pct = \"0.08\"\nmax_peak_drawdown_pct = \"0.15\"\n",
    )
    .unwrap();
    store
        .register_engine_run("run-p1503", std::process::id(), "test", &clock)
        .unwrap();
    let report = run_reconciliation_cycle(
        &mut store,
        &adapter,
        "rec-init",
        TEST_INTERNAL_ACC,
        "run-p1503",
        Some(&limits),
        "test",
        &clock,
    )
    .unwrap();
    assert_eq!(report.run.status, aiges_domain::ReconciliationStatus::Clean);
    store
        .activate_entry(
            TEST_INTERNAL_ACC,
            AuthorizationOrigin::Manual,
            "owner",
            "poc",
            &clock,
        )
        .unwrap();

    let poll_cfg = SubmitOrderConfig::new(StdDuration::from_millis(5), 10);

    // 1. Baseline: one legitimate order MUST reach the mock broker (open_requests == 1).
    store
        .issue_authorization_token(&make_issue_req("tok-legit-1", TEST_INTERNAL_ACC), &clock)
        .expect("issue legit token");
    store
        .create_order_request(&make_order_req("ord-legit-1", TEST_INTERNAL_ACC), &clock)
        .expect("create legit order");
    let legit_out = submit_manual_order(
        &mut store,
        &adapter,
        "ord-legit-1",
        &make_consume_req("tok-legit-1", "cons-legit-1", TEST_INTERNAL_ACC, "owner"),
        make_open_req(),
        poll_cfg,
        "owner",
        &clock,
    )
    .expect("legitimate order should succeed");
    assert!(
        matches!(legit_out, OrderSubmissionOutcome::Filled { .. }),
        "expected Filled for legitimate order, got {legit_out:?}"
    );
    assert_eq!(
        mock.open_requests(),
        1,
        "baseline legitimate order must reach mock broker exactly once"
    );

    // 2. Attack: forge a MANUAL authorization token & order directly via raw SQL
    // (no Risk Engine evaluation, no issue_authorization_token, no authorization_token_events row).
    {
        let raw_conn = rusqlite::Connection::open(&db_path).expect("open raw sqlite");
        let ks_seq: i64 = raw_conn
            .query_row(
                "SELECT COALESCE(MAX(event_seq), 0) FROM kill_switch_events",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let issued_at = clock.peek().to_rfc3339();
        let expires_at = (clock.peek() + chrono::Duration::seconds(60)).to_rfc3339();

        raw_conn
            .execute(
                "INSERT INTO order_requests
                 (order_id, request_hash_sha256, account_id, symbol, direction,
                  requested_volume, worst_price, stop_loss, origin,
                  verdict_hash_sha256, warnings_hash_sha256, actor, created_at)
                 VALUES (?1, ?2, ?3, 'EURUSD', 'long', '0.01', '1.105', '1.095', 'MANUAL',
                         ?4, ?5, 'attacker-sql', ?6)",
                params![
                    "ord-sql-forged",
                    HASH_A,
                    TEST_INTERNAL_ACC,
                    HASH_B,
                    HASH_C,
                    issued_at,
                ],
            )
            .expect("raw SQL insert order_requests");

        raw_conn
            .execute(
                "INSERT INTO order_events
                 (order_id, from_state, to_state, event_kind, token_id, reason_code, reason_detail, actor, recorded_at)
                 VALUES ('ord-sql-forged', NULL, 'PROPOSED', 'TRANSITION', NULL, 'sql_forged', 'raw sql insert', 'attacker-sql', ?1)",
                params![issued_at],
            )
            .expect("raw SQL insert order_events");

        raw_conn
            .execute(
                "INSERT INTO authorization_tokens
                 (token_id, request_hash_sha256, account_id, symbol, direction,
                  max_volume, worst_price, stop_loss, origin,
                  verdict_hash_sha256, warnings_hash_sha256, actor, issued_at, expires_at,
                  issued_after_ks_event_seq)
                 VALUES (?1, ?2, ?3, 'EURUSD', 'long', '0.01', '1.105', '1.095', 'MANUAL',
                         ?4, ?5, 'attacker-sql', ?6, ?7, ?8)",
                params![
                    "tok-sql-forged",
                    HASH_A,
                    TEST_INTERNAL_ACC,
                    HASH_B,
                    HASH_C,
                    issued_at,
                    expires_at,
                    ks_seq,
                ],
            )
            .expect("raw SQL insert authorization_tokens");
    }

    let forged_out = submit_manual_order(
        &mut store,
        &adapter,
        "ord-sql-forged",
        &make_consume_req(
            "tok-sql-forged",
            "cons-sql-forged",
            TEST_INTERNAL_ACC,
            "attacker-sql",
        ),
        make_open_req(),
        poll_cfg,
        "attacker-sql",
        &clock,
    );
    let total_requests = mock.open_requests();
    println!("PoC forged_out={forged_out:?} total_open_requests={total_requests}");
    assert!(
        forged_out.is_err(),
        "CRITICAL BREACH: SQL-forged token was accepted: {forged_out:?} (open_requests={total_requests})"
    );
    assert_eq!(
        total_requests, 1,
        "CRITICAL BREACH: SQL-forged token sent additional HTTP order request(s) to mock broker!"
    );
    let _ = Decimal::ZERO;
}
