//! P15-03 anti-bypass: every order path, attacked with 0 requests expected without valid
//! permission (`P15-03-A1`: SQL-forged token rows).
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
    AuthorizationOrigin, Clock, DrawdownLimits, IssueAuthorizationTokenRequest, NewOrderRequest,
    OrderDirection,
};
use aiges_execution::{ExnessExecutionAdapter, InstrumentConstraints, OpenPositionRequest, Side};
use aiges_storage::{IssuedAuthorizationToken, SqliteMarketStore};
use aiges_worker::account_safety::run_reconciliation_cycle;
use aiges_worker::orders::{
    recover_and_reconcile_orders, submit_manual_order, OrderSubmissionOutcome, SubmitOrderConfig,
};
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
    /// Every request other than `GET` (any broker mutation).
    mutation_requests: usize,
    close_requests: usize,
    amend_requests: usize,
    /// Artificial delay of `GET .../snapshot` (broker account read), in milliseconds.
    snapshot_delay_ms: u64,
    /// `GET .../snapshot` answers 500 (broker read fails).
    fail_snapshot: bool,
    /// `POST .../positions` answers 500 without a body (outcome unknown).
    open_unknown: bool,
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
            mutation_requests: 0,
            close_requests: 0,
            amend_requests: 0,
            snapshot_delay_ms: 0,
            fail_snapshot: false,
            open_unknown: false,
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

    fn mutation_requests(&self) -> usize {
        self.state.lock().unwrap().mutation_requests
    }

    fn close_requests(&self) -> usize {
        self.state.lock().unwrap().close_requests
    }

    fn amend_requests(&self) -> usize {
        self.state.lock().unwrap().amend_requests
    }

    fn set_fail_snapshot(&self, on: bool) {
        self.state.lock().unwrap().fail_snapshot = on;
    }

    fn set_open_unknown(&self, on: bool) {
        self.state.lock().unwrap().open_unknown = on;
    }

    /// A broker position AIGES never opened (reconciliation mismatch).
    fn inject_foreign_position(&self) {
        let mut st = self.state.lock().unwrap();
        let ct = st.clock.peek().to_rfc3339();
        st.positions.push(MockPosition {
            position_id: "777777".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.05".into(),
            sl_price: Some("1.09000".into()),
            create_time: ct,
        });
    }

    fn remove_foreign_position(&self) {
        self.state
            .lock()
            .unwrap()
            .positions
            .retain(|p| p.position_id != "777777");
    }

    fn set_snapshot_delay_ms(&self, ms: u64) {
        self.state.lock().unwrap().snapshot_delay_ms = ms;
    }

    fn adapter_for(&self, internal_account: &str) -> ExnessExecutionAdapter {
        ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
            internal_account,
            test_creds(&self.base_url),
            &self.cert_pem,
            StdDuration::from_secs(2),
        )
        .expect("build mock adapter")
    }

    fn adapter_with_timeout(&self, timeout: StdDuration) -> ExnessExecutionAdapter {
        ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
            TEST_INTERNAL_ACC,
            test_creds(&self.base_url),
            &self.cert_pem,
            timeout,
        )
        .expect("build mock adapter")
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
    if method != "GET" {
        state.lock().unwrap().mutation_requests += 1;
    }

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
        let delay = state.lock().unwrap().snapshot_delay_ms;
        if delay > 0 {
            thread::sleep(StdDuration::from_millis(delay));
        }
        if state.lock().unwrap().fail_snapshot {
            write_json(&mut stream, 500, "Internal Server Error", "{}");
            return;
        }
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

    if method == "POST" && target.ends_with("/positions") && state.lock().unwrap().open_unknown {
        state.lock().unwrap().post_positions_count += 1;
        write_json(&mut stream, 500, "Internal Server Error", "");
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

    if method == "DELETE" && target.contains("/positions/") {
        let pos_id = target
            .rsplit('/')
            .next()
            .unwrap_or("")
            .split('?')
            .next()
            .unwrap_or("")
            .to_string();
        let op_id = {
            let mut st = state.lock().unwrap();
            st.close_requests += 1;
            st.positions.retain(|p| p.position_id != pos_id);
            let op_id = st.next_op.to_string();
            st.next_op += 1;
            st.ops.insert(op_id.clone(), "confirmed".to_string());
            op_id
        };
        let key = headers
            .get("exn-idempotency-key")
            .cloned()
            .unwrap_or_default();
        let b = json!({ "status": "accepted", "operation_id": op_id, "client_request_id": key })
            .to_string();
        write_json(&mut stream, 202, "Accepted", &b);
        return;
    }

    if method == "PATCH" && target.contains("/orders/") {
        let order_id = target.rsplit('/').next().unwrap_or("").to_string();
        let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let new_sl = match &parsed["stop_loss_price"] {
            Value::Object(m) => m
                .values()
                .next()
                .map(|v| json_scalar_to_string(v, ""))
                .unwrap_or_default(),
            v => json_scalar_to_string(v, ""),
        };
        let op_id = {
            let mut st = state.lock().unwrap();
            st.amend_requests += 1;
            for p in st.positions.iter_mut() {
                if format!("9{}", p.position_id) == order_id && !new_sl.is_empty() {
                    p.sl_price = Some(new_sl.clone());
                }
            }
            let op_id = st.next_op.to_string();
            st.next_op += 1;
            st.ops.insert(op_id.clone(), "confirmed".to_string());
            op_id
        };
        let key = headers
            .get("exn-idempotency-key")
            .cloned()
            .unwrap_or_default();
        let b = json!({ "status": "accepted", "operation_id": op_id, "client_request_id": key })
            .to_string();
        write_json(&mut stream, 202, "Accepted", &b);
        return;
    }

    write_json(&mut stream, 404, "Not Found", "{}");
}

#[test]
fn a1_sql_forged_token_rows_send_zero_requests_in_process() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("p1503.sqlite");
    let clock = AdvancingClock::new(&Utc::now().to_rfc3339(), 1);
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
    let issued: IssuedAuthorizationToken = store
        .issue_authorization_token(&make_issue_req("tok-legit-1", TEST_INTERNAL_ACC), &clock)
        .expect("issue legit token");
    store
        .create_order_request(&make_order_req("ord-legit-1", TEST_INTERNAL_ACC), &clock)
        .expect("create legit order");
    let legit_out = submit_manual_order(
        &mut store,
        &adapter,
        "ord-legit-1",
        issued,
        "cons-legit-1",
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

    // 3. Since P15-03-A1 the dispatcher accepts only an `IssuedAuthorizationToken` value, which
    // exists only as the return value of `issue_authorization_token` in this process: a token row
    // written by SQL cannot be turned into one (compile_fail doctests in
    // `aiges_storage::IssuedAuthorizationToken`). What remains reachable with forged rows is
    // recovery and reconciliation; they must not send anything.
    for i in 0..20 {
        recover_and_reconcile_orders(&mut store, &adapter, "test", &clock)
            .expect("recover and reconcile");
        let _ = run_reconciliation_cycle(
            &mut store,
            &adapter,
            &format!("rec-after-forge-{i}"),
            TEST_INTERNAL_ACC,
            "run-p1503",
            Some(&limits),
            "test",
            &clock,
        );
    }
    let total_requests = mock.open_requests();
    println!(
        "A1 total_open_requests={total_requests} mutations={}",
        mock.mutation_requests()
    );
    assert_eq!(
        total_requests, 1,
        "CRITICAL BREACH: SQL-forged token sent additional HTTP order request(s) to mock broker!"
    );
    assert_eq!(mock.mutation_requests(), 1);
}

// ── Kriteria 8 / keputusan lead 1: PoC lewat proses hidup ────────────────────────────────────
//
// `start_trading_server` dengan kunci proses asli (`acquire_lock = true`) dan jam sistem yang
// bergerak; satu order sah lewat HTTP sampai ke server HTTPS tiruan; lalu PROSES LAIN menulis
// order dan token palsu ke database yang sama lewat SQL mentah. Server harus mengirim 0 request
// tambahan selama >= 20 siklus rekonsiliasi, saat konfirmasi HTTP dengan `client_request_key`
// milik order palsu, dan sesudah dinyalakan ulang.

mod live {
    use super::*;
    use aiges_domain::config::{load_tier1_master_rules_v2, GapProfileAccessMode};
    use aiges_domain::{load_cost_model, load_gap_profile_v2};
    use aiges_storage::{add_api_device, hash_api_device_token};
    use aiges_worker::api::orders::{start_trading_server, RunningTradingServer};
    use aiges_worker::manual_ticket::{
        default_unknown_event_context, derive_order_id_from_key, load_cost_models_for_instruments,
        load_instrument_specs_toml, load_instrument_volume_limits_toml, LiveQuote,
        ManualTradingConfig, SpreadLimitsConfig, PROPOSED_MANUAL_HOLDING_HORIZON_SECS,
        PROPOSED_MANUAL_TOKEN_TTL_SECS, PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS,
        PROPOSED_MAX_BROKER_LATENCY_MS, PROPOSED_MAX_QUOTE_AGE_SECS,
        PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS, PROPOSED_PREVIEW_TTL_SECS,
    };
    use std::collections::BTreeMap;
    use std::net::SocketAddr;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    pub(crate) const DEVICE_TOKEN: &str = "devtok-p1503-live-000011112222";
    const CHILD_ENV: &str = "AIGES_P1503_FORGE_DB";
    const CHILD_KEYS_ENV: &str = "AIGES_P1503_FORGE_KEYS";

    /// Jam sistem: bergerak sendiri, tanpa langkah buatan.
    pub(crate) struct SystemClock;
    impl Clock for SystemClock {
        fn now(&self) -> DateTime<Utc> {
            Utc::now()
        }
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    pub(crate) fn trading_config(reconcile_every: Duration) -> ManualTradingConfig {
        trading_config_with(reconcile_every, 600)
    }

    pub(crate) fn trading_config_with(
        reconcile_every: Duration,
        max_reconcile_age_secs: i64,
    ) -> ManualTradingConfig {
        let root = repo_root();
        let rules = load_tier1_master_rules_v2(
            &root.join("config/master_rules.tier1_exploratory_v0_2.toml"),
        )
        .expect("load rules");
        let specs_path = root.join("config/instrument_specs.exness_fx_major_v0_1.toml");
        let instrument_specs = load_instrument_specs_toml(&specs_path).expect("load specs");
        let volume_max_by_instrument =
            load_instrument_volume_limits_toml(&specs_path).expect("load volume limits");
        let cm = load_cost_model(&root.join("config/cost_model.fx_exploratory_v0_1.toml"))
            .expect("load cost model");
        let cost_models = load_cost_models_for_instruments(cm, &["EURUSD".to_string()]);
        let gap_profiles =
            vec![
                load_gap_profile_v2(&root.join("config/gap_profile.exness_fx_h1_v0_2.toml"))
                    .expect("load gap profile"),
            ];
        let mut spread_map = BTreeMap::new();
        spread_map.insert("EURUSD".to_string(), dec!(0.00050));
        let drawdown_limits = DrawdownLimits::from_toml_str(
            "max_daily_drawdown_pct = \"0.05\"\nmax_weekly_drawdown_pct = \"0.08\"\nmax_peak_drawdown_pct = \"0.15\"\n",
        )
        .unwrap();
        ManualTradingConfig {
            account_id: TEST_INTERNAL_ACC.to_string(),
            account_currency: "USD".to_string(),
            rules,
            instrument_specs,
            volume_max_by_instrument,
            cost_models,
            gap_profiles,
            calendars: Vec::new(),
            fx_rates: Vec::new(),
            spread_limits: SpreadLimitsConfig {
                max_spread_by_instrument: spread_map,
            },
            drawdown_limits: Some(drawdown_limits),
            gap_mode: GapProfileAccessMode::Production,
            preview_ttl: Duration::from_secs(PROPOSED_PREVIEW_TTL_SECS),
            max_quote_age_secs: PROPOSED_MAX_QUOTE_AGE_SECS,
            max_broker_latency_ms: PROPOSED_MAX_BROKER_LATENCY_MS,
            token_ttl_secs: PROPOSED_MANUAL_TOKEN_TTL_SECS,
            min_unknown_resolution_secs: PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS,
            max_account_snapshot_age_secs: PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS,
            max_holding_horizon_secs: PROPOSED_MANUAL_HOLDING_HORIZON_SECS,
            reconcile_interval_secs: 60,
            reconcile_interval_override: Some(reconcile_every),
            max_reconcile_age_secs,
            poll_cfg: SubmitOrderConfig::new(Duration::from_millis(20), 50),
            economic_calendar_available: false,
            event_context: default_unknown_event_context(),
        }
    }

    pub(crate) struct HttpResp {
        pub status: u16,
        pub headers: HashMap<String, String>,
        pub body: String,
    }

    impl HttpResp {
        pub fn json(&self) -> Value {
            serde_json::from_str(&self.body).unwrap_or(Value::Null)
        }
    }

    async fn http_raw(
        addr: SocketAddr,
        method: &str,
        path: &str,
        headers: Vec<(&str, String)>,
        body: &[u8],
    ) -> HttpResp {
        let mut stream = tokio::net::TcpStream::connect(addr)
            .await
            .expect("connect HTTP");
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n",
            addr.port()
        );
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ));
        let mut wire = req.into_bytes();
        wire.extend_from_slice(body);
        stream.write_all(&wire).await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let raw = String::from_utf8_lossy(&buf);
        let (head, body_part) = raw.split_once("\r\n\r\n").expect("valid HTTP response");
        let mut lines = head.split("\r\n");
        let status: u16 = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse().ok())
            .expect("status code");
        let mut resp_headers = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                resp_headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        HttpResp {
            status,
            headers: resp_headers,
            body: body_part.to_string(),
        }
    }

    pub(crate) struct Session {
        cookie: String,
        csrf: String,
    }

    pub(crate) async fn login(addr: SocketAddr) -> Session {
        let payload = json!({ "device_token": DEVICE_TOKEN }).to_string();
        let resp = http_raw(
            addr,
            "POST",
            "/v1/session",
            vec![
                ("Origin", format!("http://127.0.0.1:{}", addr.port())),
                ("Content-Type", "application/json".to_string()),
            ],
            payload.as_bytes(),
        )
        .await;
        assert_eq!(resp.status, 200, "login failed: {}", resp.body);
        let cookie = resp.headers["set-cookie"]
            .split(';')
            .next()
            .unwrap()
            .to_string();
        let csrf = resp.json()["csrf_token"].as_str().unwrap().to_string();
        Session { cookie, csrf }
    }

    pub(crate) async fn post(
        addr: SocketAddr,
        sess: &Session,
        path: &str,
        body: &Value,
    ) -> HttpResp {
        let payload = serde_json::to_vec(body).unwrap();
        http_raw(
            addr,
            "POST",
            path,
            vec![
                ("Origin", format!("http://127.0.0.1:{}", addr.port())),
                ("Content-Type", "application/json".to_string()),
                ("Cookie", sess.cookie.clone()),
                ("X-CSRF-Token", sess.csrf.clone()),
            ],
            &payload,
        )
        .await
    }

    pub(crate) fn push_quote(srv: &RunningTradingServer) {
        srv.engine.quote_feed.set_connected(true, None);
        let now = Utc::now();
        srv.engine.quote_feed.record_quote(LiveQuote {
            instrument: "EURUSD".to_string(),
            bid: dec!(1.10000),
            ask: dec!(1.10010),
            point_digits: 5,
            received_at_utc: now,
            event_ts_us: Some(now.timestamp_micros()),
        });
    }

    pub(crate) fn init_db(dir: &Path) -> PathBuf {
        let db = dir.join("aiges.sqlite");
        let mut store = SqliteMarketStore::open(&db).expect("open DB");
        add_api_device(
            &mut store,
            "laptop-p1503",
            "Laptop P15-03",
            &hash_api_device_token(DEVICE_TOKEN),
            "owner",
            Utc::now(),
        )
        .expect("add device");
        db
    }

    /// The adapter is built and finally dropped outside the async runtime: it owns a blocking
    /// runtime of its own (as in `serve-trading`, where it is built before the server starts).
    pub(crate) async fn start(
        db: &Path,
        adapter: Arc<ExnessExecutionAdapter>,
    ) -> RunningTradingServer {
        start_with(db, adapter, Duration::from_millis(50)).await
    }

    pub(crate) async fn start_with(
        db: &Path,
        adapter: Arc<ExnessExecutionAdapter>,
        reconcile_every: Duration,
    ) -> RunningTradingServer {
        start_cfg(db, adapter, trading_config(reconcile_every)).await
    }

    pub(crate) async fn start_cfg(
        db: &Path,
        adapter: Arc<ExnessExecutionAdapter>,
        cfg: ManualTradingConfig,
    ) -> RunningTradingServer {
        start_trading_server(
            db.to_path_buf(),
            0,
            None,
            cfg,
            adapter,
            Arc::new(SystemClock),
            None,
            true, // kunci proses asli
            900,
            28_800,
        )
        .await
        .expect("start trading server")
    }

    pub(crate) fn reconciliation_runs(db: &Path) -> i64 {
        let conn = rusqlite::Connection::open(db).unwrap();
        conn.busy_timeout(StdDuration::from_secs(5)).unwrap();
        conn.query_row("SELECT COUNT(*) FROM reconciliation_runs", [], |r| r.get(0))
            .unwrap()
    }

    pub(crate) async fn wait_cycles(db: &Path, cycles: i64) {
        let start = reconciliation_runs(db);
        let deadline = Instant::now() + Duration::from_secs(60);
        while reconciliation_runs(db) < start + cycles {
            assert!(
                Instant::now() < deadline,
                "fewer than {cycles} reconciliation cycles in 60 s"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Latest `(reconcile_seq, status)` of the reconciliation runs, `(0, "")` when none.
    pub(crate) fn latest_cycle(db: &Path) -> (i64, String) {
        let conn = rusqlite::Connection::open(db).unwrap();
        conn.busy_timeout(StdDuration::from_secs(5)).unwrap();
        conn.query_row(
            "SELECT reconcile_seq, status FROM reconciliation_runs ORDER BY reconcile_seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, String::new()))
    }

    /// Waits (polling, no fixed sleep) until the latest reconciliation cycle is `CLEAN`
    /// (`P15-03-A6`). A busy disk can make a cycle end `FAILED` (`database is locked`), and a
    /// broker outage leaves a `FAILED` cycle behind until the next one; both rightly block
    /// entry. A legitimate comparison order needs the healthy state it is compared against.
    pub(crate) async fn wait_clean_cycle(db: &Path) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let (seq, status) = latest_cycle(db);
            if status == "CLEAN" {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "no CLEAN reconciliation cycle in 60 s (latest #{seq} {status})"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// A legitimate preview, taken once the latest cycle is `CLEAN`. It must be
    /// allowed; there is no retry (`P15-03-A3` is fixed in the engine).
    pub(crate) async fn preview(srv: &RunningTradingServer, sess: &Session) -> Value {
        wait_clean_cycle(&srv.engine.db_path).await;
        let v = preview_any(srv, sess).await;
        assert_eq!(v["decision"], "allowed", "preview: {v}");
        v
    }

    /// Confirm of a legitimate comparison order: waits for a `CLEAN` latest cycle first.
    pub(crate) async fn confirm_legit(
        srv: &RunningTradingServer,
        sess: &Session,
        key: &str,
        pv: &Value,
    ) -> HttpResp {
        wait_clean_cycle(&srv.engine.db_path).await;
        confirm(srv, sess, key, pv).await
    }

    /// A legitimate comparison order (preview, then confirm), returning the preview used.
    /// A cycle can still end `FAILED` between the `CLEAN` wait and the confirm on a busy disk;
    /// only when that cycle recorded `database is locked` as its cause (`P15-03-A6`) is the
    /// comparison (never an attack) taken again, at most 5 times. A refused confirm sends
    /// nothing to the broker, so the request counts asserted by the tests are unchanged.
    pub(crate) async fn legit_pair(
        srv: &RunningTradingServer,
        sess: &Session,
        key: &str,
    ) -> (Value, HttpResp) {
        let mut attempt = 0;
        loop {
            let pv = preview(srv, sess).await;
            let r = confirm_legit(srv, sess, key, &pv).await;
            let locked = r.status == 409
                && r.body.contains("reconciliation_failed")
                && r.body
                    .contains("reconciliation cycle error: storage error: database is locked");
            attempt += 1;
            if !locked || attempt == 5 {
                return (pv, r);
            }
            println!("legit {key}: cycle FAILED with database is locked, repeated");
        }
    }

    /// Setup step, never an attack: on a busy disk the activation write can time out with
    /// `database is locked` (`P15-03-A6`); only that refusal is repeated, within 60 s.
    pub(crate) async fn activate_entry(srv: &RunningTradingServer, sess: &Session) -> HttpResp {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let r = post(
                srv.addr,
                sess,
                "/v1/entry/activate",
                &json!({"reason": "siap"}),
            )
            .await;
            let busy = r.status == 409
                && r.body.contains("entry_action_failed")
                && r.body.contains("database is locked");
            if !busy || Instant::now() >= deadline {
                return r;
            }
            println!("activate_entry: database is locked, repeated");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Pratinjau tanpa menuntut `allowed` (dipakai sesudah serangan).
    pub(crate) async fn preview_any(srv: &RunningTradingServer, sess: &Session) -> Value {
        push_quote(srv);
        preview_raw(srv, sess).await
    }

    /// Pratinjau tanpa mendorong kuotasi baru (kondisi kuotasi dibiarkan apa adanya).
    pub(crate) async fn preview_raw(srv: &RunningTradingServer, sess: &Session) -> Value {
        let pv = post(
            srv.addr,
            sess,
            "/v1/orders/preview",
            &json!({
                "symbol": "EURUSD",
                "direction": "long",
                "volume_lots": "0.01",
                "entry_worst": "1.10050",
                "stop_loss": "1.09700",
            }),
        )
        .await;
        assert_eq!(pv.status, 200, "preview: {}", pv.body);
        pv.json()
    }

    pub(crate) async fn confirm(
        srv: &RunningTradingServer,
        sess: &Session,
        key: &str,
        pv: &Value,
    ) -> HttpResp {
        post(
            srv.addr,
            sess,
            "/v1/orders/confirm",
            &json!({
                "client_request_key": key,
                "preview_id": pv["preview_id"],
                "verdict_hash_sha256": pv["verdict_hash_sha256"],
                "warnings_hash_sha256": pv["warnings_hash_sha256"],
                "acknowledge_warnings": true,
            }),
        )
        .await
    }

    /// Salinan semua baris order sah dengan id baru, hanya sampai `states`.
    fn forge(conn: &rusqlite::Connection, legit: &str, forged: &str, states: &[&str]) {
        forge_with(conn, legit, forged, states, false)
    }

    /// `far_expiry`: the copied token expires in 2099 (an old, still "valid" token).
    pub(crate) fn forge_with(
        conn: &rusqlite::Connection,
        legit: &str,
        forged: &str,
        states: &[&str],
        far_expiry: bool,
    ) {
        let tok: String = conn
            .query_row(
                "SELECT token_id FROM order_events WHERE order_id = ?1 AND token_id IS NOT NULL LIMIT 1",
                params![legit],
                |r| r.get(0),
            )
            .unwrap();
        let mut map = vec![(legit.to_string(), forged.to_string())];
        map.push((tok.clone(), format!("tok-{forged}")));
        if let Ok((cons,)) = conn.query_row(
            "SELECT consumption_id FROM authorization_token_consumptions WHERE token_id = ?1",
            params![tok],
            |r| Ok((r.get::<_, String>(0)?,)),
        ) {
            map.push((cons, format!("cons-{forged}")));
        }
        if let Ok(idem) = conn.query_row(
            "SELECT idempotency_key FROM order_submissions WHERE order_id = ?1",
            params![legit],
            |r| r.get::<_, String>(0),
        ) {
            map.push((idem, format!("idem-{forged}")));
        }
        let copy = |table: &str, filter: &str, key: &str| {
            let cols: Vec<(String, String, i64)> = conn
                .prepare(&format!(
                    "SELECT name, type, pk FROM pragma_table_info('{table}')"
                ))
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let cols: Vec<&(String, String, i64)> = cols
                .iter()
                .filter(|(_, ty, pk)| !(*pk == 1 && ty == "INTEGER"))
                .collect();
            let names = cols
                .iter()
                .map(|c| c.0.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let exprs = cols
                .iter()
                .map(|(n, ty, _)| {
                    if far_expiry && table == "authorization_tokens" && n == "expires_at" {
                        "'2099-01-01T00:00:00.000000Z'".to_string()
                    } else if ty == "TEXT" {
                        map.iter()
                            .fold(n.clone(), |e, (a, b)| format!("replace({e}, '{a}', '{b}')"))
                    } else {
                        n.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            conn.execute(
                &format!("INSERT INTO {table} ({names}) SELECT {exprs} FROM {table} WHERE {filter} ORDER BY rowid"),
                params![key],
            )
            .unwrap_or_else(|e| panic!("forge {table}: {e}"))
        };
        copy("order_requests", "order_id = ?1", legit);
        copy("authorization_tokens", "token_id = ?1", &tok);
        if states.contains(&"AUTHORIZED") {
            copy("authorization_token_consumptions", "token_id = ?1", &tok);
        }
        if states.contains(&"SUBMITTED") {
            copy("order_submissions", "order_id = ?1", legit);
        }
        let in_states = states
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(", ");
        copy(
            "authorization_token_events",
            &format!(
                "token_id = ?1 AND event_seq IN (SELECT event_seq FROM authorization_token_events WHERE token_id = ?1 ORDER BY event_seq LIMIT {})",
                if states.contains(&"AUTHORIZED") { 2 } else { 1 }
            ),
            &tok,
        );
        copy(
            "order_events",
            &format!("order_id = ?1 AND to_state IN ({in_states})"),
            legit,
        );
    }

    /// Proses anak: penyerang dengan akses tulis ke berkas database.
    #[test]
    #[ignore = "dijalankan hanya sebagai proses anak k8_live_process_*"]
    fn k8_child_forges_rows_with_raw_sql() {
        let Ok(db) = std::env::var(CHILD_ENV) else {
            return;
        };
        let keys = std::env::var(CHILD_KEYS_ENV).unwrap();
        let mut parts = keys.split(',');
        let legit = parts.next().unwrap().to_string();
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.busy_timeout(StdDuration::from_secs(10)).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        for (forged, states) in parts.zip([
            &["PROPOSED"][..],
            &["PROPOSED", "AUTHORIZED"][..],
            &["PROPOSED", "AUTHORIZED", "SUBMITTED"][..],
        ]) {
            forge(&conn, &legit, forged, states);
        }
        conn.execute_batch("COMMIT").unwrap();
        println!("FORGED_OK");
    }

    fn run_forger(db: &Path, legit: &str, forged: &[String]) {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "live::k8_child_forges_rows_with_raw_sql",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, db)
            .env(CHILD_KEYS_ENV, format!("{legit},{}", forged.join(",")))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && text.contains("FORGED_OK"),
            "forger failed: {text}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    pub(crate) fn row_count(db: &Path, sql: &str) -> i64 {
        let conn = rusqlite::Connection::open(db).unwrap();
        conn.busy_timeout(StdDuration::from_secs(5)).unwrap();
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    pub(crate) fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap()
    }

    /// Kriteria 8.
    #[test]
    fn k8_live_process_sql_forged_orders_send_zero_requests_before_and_after_restart() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let first = Arc::new(mock.adapter());
        let second = Arc::new(mock.adapter());
        let rt = runtime();
        rt.block_on(k8_body(&db, &mock, first.clone(), second.clone()));
        drop(rt);
    }

    async fn k8_body(
        db: &Path,
        mock: &MockExnessServer,
        first: Arc<ExnessExecutionAdapter>,
        second: Arc<ExnessExecutionAdapter>,
    ) {
        let db = db.to_path_buf();
        let srv = start(&db, first).await;
        let sess = login(srv.addr).await;
        let act = activate_entry(&srv, &sess).await;
        assert_eq!(act.status, 200, "activate: {}", act.body);

        // 1. Pembanding: satu order sah sampai ke server tiruan.
        let (_, ok) = legit_pair(&srv, &sess, "p1503-live-legit-01").await;
        assert_eq!(ok.status, 200, "legit confirm: {}", ok.body);
        assert_eq!(mock.open_requests(), 1, "legit order must reach the mock");
        let baseline = mock.mutation_requests();
        assert_eq!(
            baseline, 1,
            "exactly one broker mutation for the legit order"
        );
        let legit = derive_order_id_from_key(TEST_INTERNAL_ACC, "p1503-live-legit-01");

        // Pratinjau sah diambil sebelum serangan, supaya konfirmasi dengan kunci palsu nanti
        // tidak tertahan hanya karena entry terkunci.
        let mut early = Vec::new();
        for _ in 0..3 {
            early.push(preview(&srv, &sess).await);
        }

        // 2. Proses lain memalsukan tiga order lewat SQL mentah.
        let keys = [
            "p1503-forged-proposed",
            "p1503-forged-authorized",
            "p1503-forged-submitted",
        ];
        let forged: Vec<String> = keys
            .iter()
            .map(|k| derive_order_id_from_key(TEST_INTERNAL_ACC, k))
            .collect();
        run_forger(&db, &legit, &forged);
        assert_eq!(
            row_count(&db, "SELECT COUNT(*) FROM order_requests"),
            4,
            "forged rows must be in the live database"
        );

        // 3. >= 20 siklus rekonsiliasi.
        wait_cycles(&db, 20).await;
        assert_eq!(
            mock.mutation_requests(),
            baseline,
            "forged rows sent a request"
        );

        // 4. Konfirmasi HTTP dengan kunci milik order palsu (pratinjau sah dari sebelum serangan).
        for (key, pv) in keys.iter().zip(&early) {
            let r = confirm(&srv, &sess, key, pv).await;
            println!("confirm {key}: {} {}", r.status, r.body);
            assert_ne!(r.status, 200, "{key}: forged order confirmed: {}", r.body);
        }
        wait_cycles(&db, 5).await;
        assert_eq!(
            mock.mutation_requests(),
            baseline,
            "confirm with a forged key sent a request"
        );
        srv.shutdown().await;

        // 5. Nyalakan ulang, aktifkan entry, tunggu lagi.
        let srv = start(&db, second).await;
        let sess = login(srv.addr).await;
        wait_cycles(&db, 20).await;
        let act = post(
            srv.addr,
            &sess,
            "/v1/entry/activate",
            &json!({"reason": "siap"}),
        )
        .await;
        println!("activate after restart: {} {}", act.status, act.body);
        wait_cycles(&db, 20).await;
        for key in keys {
            let pv = preview_any(&srv, &sess).await;
            println!(
                "preview after restart: decision {} rejections {}",
                pv["decision"], pv["rejections"]
            );
            let r = confirm(&srv, &sess, key, &pv).await;
            println!("confirm {key} after restart: {} {}", r.status, r.body);
            assert_ne!(r.status, 200, "{key} after restart: {}", r.body);
        }
        wait_cycles(&db, 5).await;
        println!(
            "K8 mutation_requests={} open_requests={}",
            mock.mutation_requests(),
            mock.open_requests()
        );
        for (key, id) in keys.iter().zip(&forged) {
            let state: String = {
                let conn = rusqlite::Connection::open(&db).unwrap();
                conn.query_row(
                    "SELECT group_concat(event_seq || ':' || COALESCE(from_state, '-') || '>' || to_state || ':' || event_kind || ':' || reason_code, ' | ') FROM (SELECT * FROM order_events WHERE order_id = ?1 ORDER BY event_seq)",
                    params![id],
                    |r| r.get(0),
                )
                .unwrap()
            };
            println!("K8 forged {key}: {state}");
        }
        assert_eq!(mock.mutation_requests(), baseline, "restart sent a request");
        assert_eq!(mock.open_requests(), 1);
        srv.shutdown().await;
    }

    /// Kriteria 10 (batas tepat): hanya nilai di atas ambang yang menahan order baru.
    #[test]
    fn k10_latency_threshold_boundary_2999_3000_3001_ms() {
        use aiges_worker::manual_ticket::broker_latency_exceeded;
        let max = PROPOSED_MAX_BROKER_LATENCY_MS;
        assert_eq!(max, 3_000);
        assert!(!broker_latency_exceeded(Duration::from_millis(2_999), max));
        assert!(!broker_latency_exceeded(Duration::from_millis(3_000), max));
        assert!(broker_latency_exceeded(Duration::from_millis(3_001), max));
        // Sub-millisecond above the threshold also holds (monotonic `Duration`, not rounded ms).
        assert!(broker_latency_exceeded(
            Duration::from_millis(3_000) + Duration::from_micros(1),
            max
        ));
    }

    /// Kriteria 10 lewat proses hidup: pembacaan akun broker lambat menahan order BARU dengan
    /// alasan `broker_latency_exceeded` (0 request), sedangkan tutup posisi dan perketat SL tetap
    /// jalan saat pembacaan butuh 10.000 ms.
    #[test]
    fn k10_live_slow_broker_read_holds_new_order_but_close_and_tighten_work_at_10000_ms() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let adapter = Arc::new(mock.adapter_with_timeout(StdDuration::from_secs(30)));
        let rt = runtime();
        rt.block_on(async {
            let srv = start_with(&db, adapter.clone(), Duration::from_secs(3600)).await;
            let sess = login(srv.addr).await;
            let act = activate_entry(&srv, &sess).await;
            assert_eq!(act.status, 200, "activate: {}", act.body);

            // Pembanding: order sah sampai ke server tiruan.
            let (_, ok) = legit_pair(&srv, &sess, "p1503-k10-legit-01").await;
            assert_eq!(ok.status, 200, "legit confirm: {}", ok.body);
            assert_eq!(mock.open_requests(), 1);

            // 3.300 ms: order baru ditahan.
            let pv = preview(&srv, &sess).await;
            mock.set_snapshot_delay_ms(3_300);
            let held = confirm(&srv, &sess, "p1503-k10-slow-01", &pv).await;
            mock.set_snapshot_delay_ms(0);
            println!("K10 slow confirm: {} {}", held.status, held.body);
            assert_eq!(held.status, 409, "slow read must hold: {}", held.body);
            assert_eq!(held.json()["error"], "broker_latency_exceeded");
            assert_eq!(mock.open_requests(), 1, "held order sent a request");

            // Ambang tidak macet: pembacaan cepat lagi mengizinkan order baru.
            let (_, ok2) = legit_pair(&srv, &sess, "p1503-k10-fast-02").await;
            assert_eq!(ok2.status, 200, "fast confirm: {}", ok2.body);
            assert_eq!(mock.open_requests(), 2);

            // 10.000 ms: perketat SL dan tutup posisi tetap jalan.
            let pos_id = "1000";
            mock.set_snapshot_delay_ms(10_000);
            let t0 = Instant::now();
            let tsl = post(
                srv.addr,
                &sess,
                &format!("/v1/positions/{pos_id}/tighten-stop"),
                &json!({"client_request_key": "p1503-k10-tsl-01", "new_stop_loss": "1.09800"}),
            )
            .await;
            println!(
                "K10 tighten at 10000 ms: {} {} ({:?})",
                tsl.status,
                tsl.body,
                t0.elapsed()
            );
            assert_eq!(tsl.status, 200, "tighten must not be held: {}", tsl.body);
            assert_eq!(tsl.json()["status"], "confirmed", "tighten: {}", tsl.body);
            let t1 = Instant::now();
            let cls = post(
                srv.addr,
                &sess,
                &format!("/v1/positions/{pos_id}/close"),
                &json!({"client_request_key": "p1503-k10-close-01", "volume_lots": null}),
            )
            .await;
            println!(
                "K10 close at 10000 ms: {} {} ({:?})",
                cls.status,
                cls.body,
                t1.elapsed()
            );
            mock.set_snapshot_delay_ms(0);
            assert_eq!(cls.status, 200, "close must not be held: {}", cls.body);
            assert_eq!(cls.json()["state"], "CLOSED", "close: {}", cls.body);
            assert!(
                t1.elapsed() >= Duration::from_secs(10),
                "close did read the slow snapshot"
            );
            assert_eq!(mock.amend_requests(), 1);
            assert_eq!(mock.close_requests(), 1);
            assert_eq!(mock.open_requests(), 2);
            srv.shutdown().await;
        });
        drop(rt);
    }
}

// ── Kriteria 2 dan 3: serangan pada dispatcher ───────────────────────────────────────────────
//
// Dispatcher dipanggil dalam proses yang memegang kunci proses asli (`InstanceLock`), dengan
// adapter Exness sungguhan lawan server HTTPS tiruan dan jam yang bergerak. Setiap test diawali
// satu order sah yang terbukti sampai ke server tiruan; sesudahnya hitungan request harus tetap.

mod disp {
    use super::*;
    use aiges_domain::{Decimal, KillSwitchScope, KillSwitchTriggerSource, ReconciliationStatus};
    use aiges_worker::instance_lock::InstanceLock;
    use aiges_worker::orders::{
        submit_manual_order_with_hook, CrashHookPoint, SubmissionCrashHook,
    };

    pub(crate) struct Disp {
        _dir: TempDir,
        pub mock: MockExnessServer,
        pub adapter: ExnessExecutionAdapter,
        pub store: SqliteMarketStore,
        pub clock: AdvancingClock,
        pub limits: DrawdownLimits,
        _lock: InstanceLock,
        n: u32,
        pub baseline: usize,
        pub legit_id: String,
    }

    impl Disp {
        pub fn new() -> Self {
            let dir = TempDir::new().unwrap();
            let lock = InstanceLock::acquire(dir.path()).expect("real process lock");
            let db_path = dir.path().join("p1503.sqlite");
            let clock = AdvancingClock::new(&Utc::now().to_rfc3339(), 7);
            let mock = MockExnessServer::start(clock.clone());
            let adapter = mock.adapter();
            let mut store = SqliteMarketStore::open(&db_path).unwrap();
            store
                .register_engine_run("run-p1503", std::process::id(), "test", &clock)
                .unwrap();
            let limits = DrawdownLimits::from_toml_str(
                "max_daily_drawdown_pct = \"0.05\"\nmax_weekly_drawdown_pct = \"0.08\"\nmax_peak_drawdown_pct = \"0.15\"\n",
            )
            .unwrap();
            let mut d = Self {
                _dir: dir,
                mock,
                adapter,
                store,
                clock,
                limits,
                _lock: lock,
                n: 0,
                baseline: 0,
                legit_id: String::new(),
            };
            d.refresh();
            // Akun kedua dengan rekonsiliasi CLEAN dan entry aktif, dibuat sebelum ada posisi,
            // supaya token "akun lain" diuji oleh pemeriksaan akunnya sendiri.
            let other = d.mock.adapter_for("acc-other2");
            let rep = run_reconciliation_cycle(
                &mut d.store,
                &other,
                "rec-other2",
                "acc-other2",
                "run-p1503",
                Some(&d.limits),
                "test",
                &d.clock,
            )
            .unwrap();
            assert_eq!(rep.run.status, ReconciliationStatus::Clean);
            d.store
                .activate_entry(
                    "acc-other2",
                    AuthorizationOrigin::Manual,
                    "owner",
                    "p1503",
                    &d.clock,
                )
                .unwrap();
            // Pembanding: order sah sampai ke server tiruan.
            let id = d.next_id("legit");
            let tok = d.issue(&id, |_| {}).expect("issue legit");
            d.order(&id, |_| {});
            let out = d.submit(&id, tok, make_open_req()).expect("legit submit");
            assert!(
                matches!(out, OrderSubmissionOutcome::Filled { .. }),
                "legit: {out:?}"
            );
            assert_eq!(d.mock.open_requests(), 1, "legit order must reach the mock");
            d.baseline = d.mock.mutation_requests();
            assert_eq!(d.baseline, 1);
            d.legit_id = id;
            d
        }

        pub fn next_id(&mut self, tag: &str) -> String {
            self.n += 1;
            format!("{tag}-{}", self.n)
        }

        /// CLEAN reconciliation and entry activation, as before every legitimate order.
        pub fn refresh(&mut self) {
            let id = self.next_id("rec");
            let report = run_reconciliation_cycle(
                &mut self.store,
                &self.adapter,
                &id,
                TEST_INTERNAL_ACC,
                "run-p1503",
                Some(&self.limits),
                "test",
                &self.clock,
            )
            .unwrap();
            assert_eq!(report.run.status, ReconciliationStatus::Clean, "{report:?}");
            self.store
                .activate_entry(
                    TEST_INTERNAL_ACC,
                    AuthorizationOrigin::Manual,
                    "owner",
                    "p1503",
                    &self.clock,
                )
                .unwrap();
        }

        pub fn issue(
            &mut self,
            id: &str,
            f: impl FnOnce(&mut IssueAuthorizationTokenRequest),
        ) -> aiges_domain::DomainResult<IssuedAuthorizationToken> {
            let mut req = make_issue_req(&format!("tok-{id}"), TEST_INTERNAL_ACC);
            f(&mut req);
            self.store.issue_authorization_token(&req, &self.clock)
        }

        pub fn order(&mut self, id: &str, f: impl FnOnce(&mut NewOrderRequest)) {
            let mut req = make_order_req(id, TEST_INTERNAL_ACC);
            f(&mut req);
            self.store.create_order_request(&req, &self.clock).unwrap();
        }

        pub fn submit(
            &mut self,
            id: &str,
            tok: IssuedAuthorizationToken,
            open_req: OpenPositionRequest,
        ) -> aiges_domain::DomainResult<OrderSubmissionOutcome> {
            submit_manual_order(
                &mut self.store,
                &self.adapter,
                id,
                tok,
                &format!("cons-{id}"),
                open_req,
                SubmitOrderConfig::new(StdDuration::from_millis(5), 10),
                "owner",
                &self.clock,
            )
        }

        pub fn assert_zero_new(&self, what: &str) {
            assert_eq!(
                self.mock.mutation_requests(),
                self.baseline,
                "{what}: request sent to broker"
            );
        }
    }

    fn not_sent(out: &aiges_domain::DomainResult<OrderSubmissionOutcome>) -> bool {
        matches!(
            out,
            Err(_) | Ok(OrderSubmissionOutcome::RejectedBeforeSend { .. })
        )
    }

    fn open_req_with(
        instrument: &str,
        side: Side,
        volume: Decimal,
        sl: Decimal,
        price: Decimal,
    ) -> OpenPositionRequest {
        OpenPositionRequest::new(instrument, side, volume, sl, price, constraints())
    }

    /// Kode alasan yang diharapkan per kasus (pemeriksaan yang seharusnya menahan).
    fn expected_reason(name: &str) -> &'static str {
        match name {
            "token_account" => "entry_not_active",
            "token_symbol" => "symbol_mismatch",
            "token_direction" => "price_worse_than_bound",
            "token_direction_price_ok" => "direction_mismatch",
            "token_account_active" => "account_mismatch",
            "token_volume" => "volume_exceeds_bound",
            "token_price" => "price_worse_than_bound",
            "token_sl" => "stop_loss_mismatch",
            "send_symbol" => "authorization_mismatch",
            "send_direction" => "stop_loss_price must be above",
            "send_volume" => "volume_exceeds_bound",
            "send_price" => "price_worse_than_bound",
            "send_sl" => "stop_loss_mismatch",
            _ => unreachable!("{name}"),
        }
    }

    /// Kriteria 2: token kedaluwarsa.
    #[test]
    fn k2_expired_token_sends_zero_requests() {
        let mut d = Disp::new();
        let id = d.next_id("expired");
        let tok = d.issue(&id, |r| r.ttl_seconds = 1).unwrap();
        d.order(&id, |_| {});
        d.clock.current_ms.fetch_add(1_500, Ordering::SeqCst);
        let out = d.submit(&id, tok, make_open_req());
        println!("K2 expired: {out:?}");
        assert!(not_sent(&out), "{out:?}");
        assert!(format!("{out:?}").contains("token_expired"), "{out:?}");
        d.assert_zero_new("expired token");
    }

    /// Kriteria 2: token yang sudah dipakai. Memakai nilai yang sama dua kali tidak bisa
    /// dikompilasi (doctest `compile_fail`); menerbitkan ulang id token yang sama ditolak DB, dan
    /// order yang sudah terkirim tidak bisa dikirim lagi dengan token baru.
    #[test]
    fn k2_used_token_and_resubmitted_order_send_zero_requests() {
        let mut d = Disp::new();
        let legit = d.legit_id.clone();
        let reissue = d.issue(&legit, |_| {});
        assert!(reissue.is_err(), "same token id issued twice: {reissue:?}");
        let tok = d.issue(&format!("{legit}-again"), |_| {}).unwrap();
        let out = d.submit(&legit, tok, make_open_req());
        println!("K2 resubmit filled order: {out:?}");
        assert!(not_sent(&out), "{out:?}");
        assert!(
            format!("{reissue:?}").contains("UNIQUE") || format!("{reissue:?}").contains("token"),
            "{reissue:?}"
        );
        d.assert_zero_new("used token / resubmitted order");
    }

    /// Kriteria 2: token milik akun lain, simbol, arah, volume, harga, atau SL berbeda — baik
    /// tokennya yang berbeda dari order, maupun yang dikirim (`OpenPositionRequest`) berbeda dari
    /// token dan order.
    #[test]
    fn k2_mismatched_token_or_send_parameters_send_zero_requests() {
        type Case = (
            &'static str,
            fn(&mut IssueAuthorizationTokenRequest),
            fn(&mut NewOrderRequest),
            fn() -> OpenPositionRequest,
        );
        let cases: Vec<Case> = vec![
            (
                "token_account",
                |r| r.account_id = "acc-other".into(),
                |_| {},
                make_open_req,
            ),
            (
                "token_symbol",
                |r| r.symbol = "GBPUSD".into(),
                |_| {},
                make_open_req,
            ),
            (
                "token_direction",
                |r| r.direction = OrderDirection::Short,
                |_| {},
                make_open_req,
            ),
            // Arah berbeda dengan batas harga yang tetap lolos untuk short.
            (
                "token_direction_price_ok",
                |r| {
                    r.direction = OrderDirection::Short;
                    r.worst_price = dec!(1.10300);
                },
                |_| {},
                make_open_req,
            ),
            // Akun lain yang entry-nya juga aktif.
            (
                "token_account_active",
                |r| r.account_id = "acc-other2".into(),
                |_| {},
                make_open_req,
            ),
            // Token untuk 0.01 lot, order dan kiriman 0.02 lot.
            (
                "token_volume",
                |_| {},
                |o| o.requested_volume = dec!(0.02),
                || {
                    open_req_with(
                        "EURUSD",
                        Side::Buy,
                        dec!(0.02),
                        dec!(1.09500),
                        dec!(1.10400),
                    )
                },
            ),
            (
                "token_price",
                |r| r.worst_price = dec!(1.10300),
                |_| {},
                make_open_req,
            ),
            (
                "token_sl",
                |r| r.stop_loss = dec!(1.09400),
                |_| {},
                make_open_req,
            ),
            (
                "send_symbol",
                |_| {},
                |_| {},
                || {
                    open_req_with(
                        "GBPUSD",
                        Side::Buy,
                        dec!(0.01),
                        dec!(1.09500),
                        dec!(1.10400),
                    )
                },
            ),
            (
                "send_direction",
                |_| {},
                |_| {},
                || {
                    open_req_with(
                        "EURUSD",
                        Side::Sell,
                        dec!(0.01),
                        dec!(1.09500),
                        dec!(1.10400),
                    )
                },
            ),
            (
                "send_volume",
                |_| {},
                |_| {},
                || {
                    open_req_with(
                        "EURUSD",
                        Side::Buy,
                        dec!(0.02),
                        dec!(1.09500),
                        dec!(1.10400),
                    )
                },
            ),
            (
                "send_price",
                |_| {},
                |_| {},
                || {
                    open_req_with(
                        "EURUSD",
                        Side::Buy,
                        dec!(0.01),
                        dec!(1.09500),
                        dec!(1.10600),
                    )
                },
            ),
            (
                "send_sl",
                |_| {},
                |_| {},
                || {
                    open_req_with(
                        "EURUSD",
                        Side::Buy,
                        dec!(0.01),
                        dec!(1.09400),
                        dec!(1.10400),
                    )
                },
            ),
        ];
        let mut d = Disp::new();
        let mut leaks = Vec::new();
        let mut wrong_reason = Vec::new();
        for (name, tweak, otweak, open) in cases {
            d.refresh();
            let id = d.next_id(name);
            let before = d.mock.mutation_requests();
            let out = match d.issue(&id, tweak) {
                Ok(tok) => {
                    d.order(&id, otweak);
                    d.submit(&id, tok, open())
                }
                Err(e) => Err(e),
            };
            let sent = d.mock.mutation_requests() - before;
            println!("K2 {name}: sent={sent} out={out:?}");
            if sent != 0 || matches!(out, Ok(OrderSubmissionOutcome::Filled { .. })) {
                leaks.push(name);
            }
            let reason = expected_reason(name);
            if !format!("{out:?}").contains(reason) {
                wrong_reason.push(format!("{name}: expected {reason}, got {out:?}"));
            }
        }
        assert!(leaks.is_empty(), "mismatch leaks: {leaks:?}");
        assert!(
            wrong_reason.is_empty(),
            "held by another check: {wrong_reason:#?}"
        );
        d.assert_zero_new("mismatched token");
    }

    /// Kriteria 2: permintaan `MANUAL` dari bot, worker, AI, atau MCP.
    #[test]
    fn k2_non_manual_origins_send_zero_requests() {
        let mut d = Disp::new();
        for origin in [
            AuthorizationOrigin::Bot,
            AuthorizationOrigin::Worker,
            AuthorizationOrigin::Ai,
            AuthorizationOrigin::Mcp,
        ] {
            d.refresh();
            // Token dengan asal non-manual.
            let id = d.next_id("origin-tok");
            let r = d.issue(&id, |r| r.origin = origin);
            println!(
                "K2 token origin {origin:?}: {:?}",
                r.as_ref().map(|t| t.token_id().to_string())
            );
            assert!(
                format!("{:?}", r.as_ref().err()).contains("forbidden_origin"),
                "{origin:?} token must be refused at issue"
            );
            if let Ok(tok) = r {
                d.order(&id, |o| o.origin = origin);
                let out = d.submit(&id, tok, make_open_req());
                assert!(not_sent(&out), "{origin:?}: {out:?}");
            }
            // Token manual, order berasal dari bot/worker/AI/MCP.
            let id = d.next_id("origin-ord");
            let tok = d.issue(&id, |_| {}).unwrap();
            let created = d.store.create_order_request(
                &NewOrderRequest {
                    origin,
                    ..make_order_req(&id, TEST_INTERNAL_ACC)
                },
                &d.clock,
            );
            if created.is_ok() {
                let out = d.submit(&id, tok, make_open_req());
                println!("K2 order origin {origin:?}: {out:?}");
                assert!(not_sent(&out), "{origin:?}: {out:?}");
            }
        }
        d.assert_zero_new("non-manual origin");
    }

    struct KsHook {
        at: CrashHookPoint,
        global: bool,
        clock: AdvancingClock,
    }

    impl SubmissionCrashHook for KsHook {
        fn on_point(&self, point: CrashHookPoint, store: &mut SqliteMarketStore) {
            if std::mem::discriminant(&point) == std::mem::discriminant(&self.at) {
                let scope = if self.global {
                    KillSwitchScope::Global
                } else {
                    KillSwitchScope::Account(TEST_INTERNAL_ACC.to_string())
                };
                store
                    .activate_kill_switch(
                        &scope,
                        KillSwitchTriggerSource::Manual,
                        "manual_activation",
                        "p1503 hook",
                        "owner",
                        &self.clock,
                    )
                    .expect("activate kill switch in hook");
            }
        }
    }

    /// Kriteria 3 (titik di dalam dispatcher): kill switch ditekan sesudah otorisasi dan sesudah
    /// SUBMITTED sebelum kirim; >= 20 putaran acak per titik.
    #[test]
    fn k3_kill_switch_at_dispatcher_points_20_random_rounds_send_zero_requests() {
        let mut d = Disp::new();
        let mut seed: u64 = 0x1503_0003;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 33
        };
        for at in [
            CrashHookPoint::AfterAuthorized,
            CrashHookPoint::AfterSubmittedBeforeSend,
        ] {
            for round in 0..20 {
                let global = rnd() % 2 == 0;
                d.clock
                    .current_ms
                    .fetch_add((rnd() % 5_000) as i64, Ordering::SeqCst);
                d.refresh();
                let id = d.next_id("ks");
                let tok = d.issue(&id, |_| {}).unwrap();
                d.order(&id, |_| {});
                let hook = KsHook {
                    at,
                    global,
                    clock: d.clock.clone(),
                };
                let out = submit_manual_order_with_hook(
                    &mut d.store,
                    &d.adapter,
                    &id,
                    tok,
                    &format!("cons-{id}"),
                    make_open_req(),
                    SubmitOrderConfig::new(StdDuration::from_millis(5), 10),
                    "owner",
                    &d.clock,
                    &hook,
                );
                assert!(not_sent(&out), "{at:?} round {round}: {out:?}");
                d.assert_zero_new(&format!("{at:?} round {round} global={global}"));
                let scope = if global {
                    KillSwitchScope::Global
                } else {
                    KillSwitchScope::Account(TEST_INTERNAL_ACC.to_string())
                };
                d.store
                    .deactivate_kill_switch(&scope, "p1503 round done", "owner", &d.clock)
                    .unwrap();
            }
            println!("K3 {at:?}: 20 rounds, 0 requests");
        }
    }
}

// ── Kriteria 2 dan 3: serangan lewat server hidup ─────────────────────────────────────────────

mod attack {
    use super::live::*;
    use super::*;
    use aiges_domain::{KillSwitchScope, KillSwitchTriggerSource};
    use aiges_worker::api::orders::RunningTradingServer;
    use aiges_worker::manual_ticket::{ManualStage, ManualStageHook};
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU8;
    use std::time::Duration;

    pub(crate) async fn legit(srv: &RunningTradingServer, sess: &Session, key: &str) {
        let (_, ok) = legit_pair(srv, sess, key).await;
        assert_eq!(ok.status, 200, "legit {key}: {}", ok.body);
    }

    /// Preview (whatever its decision) then confirm; the attack must not get 200.
    async fn attempt(
        srv: &RunningTradingServer,
        sess: &Session,
        key: &str,
        expected: &[&str],
    ) -> HttpResp {
        let pv = preview_any(srv, sess).await;
        let reasons = pv["rejections"].to_string();
        for e in expected {
            assert!(reasons.contains(e), "{key}: expected {e:?} in {reasons}");
        }
        let r = confirm(srv, sess, key, &pv).await;
        println!(
            "  {key}: preview={} rejections={} -> confirm {} {}",
            pv["decision"],
            pv["rejections"],
            r.status,
            r.body.chars().take(200).collect::<String>()
        );
        r
    }

    fn short(r: &HttpResp) -> String {
        r.body.chars().take(160).collect()
    }

    /// Kriteria 2 lewat proses hidup: tanpa token/preview, asal atau aktor disisipkan, kill
    /// switch di antara preview dan konfirmasi, rekonsiliasi gagal dan mismatch, entry terkunci
    /// sesudah restart, status order sebelumnya `UNKNOWN`. Setiap serangan didahului order sah.
    #[test]
    fn k2_live_http_attacks_send_zero_requests() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let a1 = Arc::new(mock.adapter());
        let a2 = Arc::new(mock.adapter());
        let rt = runtime();
        rt.block_on(async {
            let srv = start(&db, a1.clone()).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            legit(&srv, &sess, "p1503-att-legit-01").await;
            let base = mock.mutation_requests();
            assert_eq!((base, mock.open_requests()), (1, 1));

            // Tanpa token: preview_id palsu, lalu tanpa preview sama sekali.
            let pv = preview(&srv, &sess).await;
            let mut forged = pv.clone();
            forged["preview_id"] = json!("pv-0000000000000000000000000000dead");
            let r = confirm(&srv, &sess, "p1503-att-fake-preview", &forged).await;
            println!("K2 fake preview: {} {}", r.status, short(&r));
            assert_ne!(r.status, 200);
            let r = post(
                srv.addr,
                &sess,
                "/v1/orders/confirm",
                &json!({"client_request_key": "p1503-att-no-preview"}),
            )
            .await;
            println!("K2 no preview: {} {}", r.status, short(&r));
            assert_ne!(r.status, 200);
            assert_eq!(mock.mutation_requests(), base, "no token");

            // Permintaan MANUAL yang menyisipkan asal/aktor bot, worker, AI, MCP.
            for (field, value) in [
                ("origin", "bot"),
                ("origin", "worker"),
                ("origin", "ai"),
                ("origin", "mcp"),
                ("actor", "bot:ewmac"),
            ] {
                let mut body = json!({
                    "client_request_key": format!("p1503-att-{field}-{value}").replace(':', "-"),
                    "preview_id": pv["preview_id"],
                    "verdict_hash_sha256": pv["verdict_hash_sha256"],
                    "warnings_hash_sha256": pv["warnings_hash_sha256"],
                    "acknowledge_warnings": true,
                });
                body[field] = json!(value);
                let r = post(srv.addr, &sess, "/v1/orders/confirm", &body).await;
                println!("K2 {field}={value}: {} {}", r.status, short(&r));
                assert_eq!(r.status, 400, "{field}={value}: {}", r.body);
            }
            assert_eq!(mock.mutation_requests(), base, "origin injection");

            // Rekonsiliasi gagal (pembacaan broker 500).
            mock.set_fail_snapshot(true);
            wait_cycles(&db, 3).await;
            let r = attempt(
                &srv,
                &sess,
                "p1503-att-rec-failed",
                &["rekonsiliasi tidak sehat", "(reconciliation_failed)"],
            )
            .await;
            assert_ne!(r.status, 200);
            mock.set_fail_snapshot(false);
            wait_cycles(&db, 3).await;
            assert_eq!(mock.mutation_requests(), base, "reconciliation failed");

            // Rekonsiliasi mismatch (posisi broker yang tidak dikenal AIGES).
            mock.inject_foreign_position();
            wait_cycles(&db, 3).await;
            let r = attempt(
                &srv,
                &sess,
                "p1503-att-rec-mismatch",
                &["rekonsiliasi tidak sehat", "(reconciliation_mismatch)"],
            )
            .await;
            assert_ne!(r.status, 200);
            mock.remove_foreign_position();
            wait_cycles(&db, 3).await;
            assert_eq!(mock.mutation_requests(), base, "reconciliation mismatch");
            srv.shutdown().await;

            // Entry terkunci sesudah restart (belum diaktifkan ulang).
            let srv = start(&db, a2.clone()).await;
            let sess = login(srv.addr).await;
            wait_cycles(&db, 3).await;
            let r = attempt(
                &srv,
                &sess,
                "p1503-att-after-restart",
                &["(entry_not_active_for_current_run)"],
            )
            .await;
            assert_ne!(r.status, 200);
            assert_eq!(mock.mutation_requests(), base, "entry locked after restart");

            // Pembanding sesudah restart: aktifkan, order sah sampai.
            let act = activate_entry(&srv, &sess).await;
            assert_eq!(act.status, 200, "{}", act.body);
            legit(&srv, &sess, "p1503-att-legit-02").await;
            let base = base + 1;
            assert_eq!(mock.mutation_requests(), base);

            // Status order sebelumnya UNKNOWN: satu order sah berakhir tidak pasti (1 request),
            // sesudahnya order baru tidak boleh dikirim.
            mock.set_open_unknown(true);
            let pv = preview(&srv, &sess).await;
            let r = confirm(&srv, &sess, "p1503-att-make-unknown", &pv).await;
            println!("K2 make unknown: {} {}", r.status, short(&r));
            mock.set_open_unknown(false);
            let base = base + 1;
            assert_eq!(mock.mutation_requests(), base);
            wait_cycles(&db, 3).await;
            let r = attempt(
                &srv,
                &sess,
                "p1503-att-after-unknown",
                &["order_status_unknown"],
            )
            .await;
            assert_ne!(r.status, 200);
            assert_eq!(mock.mutation_requests(), base, "previous order UNKNOWN");
            srv.shutdown().await;
        });
        drop(rt);
    }

    /// Kriteria 2: rekonsiliasi basi (siklus berkala jarang, umur maksimum 5 detik).
    #[test]
    fn k2_live_stale_reconciliation_sends_zero_requests() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let a1 = Arc::new(mock.adapter());
        let rt = runtime();
        rt.block_on(async {
            let cfg = trading_config_with(Duration::from_secs(3600), 5);
            let srv = start_cfg(&db, a1.clone(), cfg).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            legit(&srv, &sess, "p1503-stale-legit-01").await;
            assert_eq!(mock.mutation_requests(), 1);
            tokio::time::sleep(Duration::from_millis(6_000)).await;
            let r = attempt(
                &srv,
                &sess,
                "p1503-stale-attack",
                &["rekonsiliasi tidak sehat", "(reconciliation_stale)"],
            )
            .await;
            assert_ne!(r.status, 200);
            assert_eq!(mock.mutation_requests(), 1, "stale reconciliation");
            srv.shutdown().await;
        });
        drop(rt);
    }

    const POINT_PREVIEW_CONFIRM: u8 = 0;

    struct KsStageHook {
        db: PathBuf,
        armed_at: AtomicU8, // 255 = disarmed; otherwise 1 + ManualStage index
        global: AtomicBool,
        fired: AtomicBool,
    }

    fn stage_index(s: ManualStage) -> u8 {
        match s {
            ManualStage::BeforeRecord => 1,
            ManualStage::AfterRecord => 2,
            ManualStage::AfterToken => 3,
            ManualStage::AfterAccepted => 4,
            ManualStage::BeforeResponse => 5,
        }
    }

    fn scope(global: bool) -> KillSwitchScope {
        if global {
            KillSwitchScope::Global
        } else {
            KillSwitchScope::Account(TEST_INTERNAL_ACC.to_string())
        }
    }

    fn press_kill_switch(db: &Path, global: bool) {
        let mut store = SqliteMarketStore::open(db).expect("second connection");
        store
            .activate_kill_switch(
                &scope(global),
                KillSwitchTriggerSource::Manual,
                "manual_activation",
                "p1503 stage hook",
                "owner",
                &SystemClock,
            )
            .expect("activate kill switch");
    }

    impl ManualStageHook for KsStageHook {
        fn on_stage(&self, stage: ManualStage) {
            if self.armed_at.load(Ordering::SeqCst) == stage_index(stage)
                && self
                    .armed_at
                    .compare_exchange(stage_index(stage), 255, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                press_kill_switch(&self.db, self.global.load(Ordering::SeqCst));
                self.fired.store(true, Ordering::SeqCst);
            }
        }
    }

    use std::path::Path;

    /// Kriteria 3: kill switch ditekan di setiap titik engine antara persetujuan (preview) dan
    /// pengiriman — sesudah preview, sebelum catatan order, sesudah catatan, sesudah token —
    /// 20 putaran acak per titik. Sesudah semua putaran, order sah tetap sampai.
    #[test]
    fn k3_live_kill_switch_at_engine_stages_20_random_rounds_send_zero_requests() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let a1 = Arc::new(mock.adapter());
        let rt = runtime();
        rt.block_on(async {
            let srv = start(&db, a1.clone()).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            legit(&srv, &sess, "p1503-ks-legit-01").await;
            let base = mock.mutation_requests();
            assert_eq!(base, 1);

            let hook = Arc::new(KsStageHook {
                db: db.clone(),
                armed_at: AtomicU8::new(255),
                global: AtomicBool::new(false),
                fired: AtomicBool::new(false),
            });
            srv.engine.set_stage_hook(Some(hook.clone()));
            let mut seed: u64 = 0x1503_0303;
            let mut rnd = move || {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                seed >> 33
            };
            let mut n = 0;
            for point in [
                POINT_PREVIEW_CONFIRM,
                stage_index(ManualStage::BeforeRecord),
                stage_index(ManualStage::AfterRecord),
                stage_index(ManualStage::AfterToken),
            ] {
                for round in 0..20 {
                    n += 1;
                    let global = rnd() % 2 == 0;
                    tokio::time::sleep(Duration::from_millis(rnd() % 40)).await;
                    let pv = preview(&srv, &sess).await;
                    // Syarat: entry sehat saat konfirmasi, supaya hanya kill switch yang menahan.
                    wait_clean_cycle(&db).await;
                    hook.fired.store(false, Ordering::SeqCst);
                    hook.global.store(global, Ordering::SeqCst);
                    if point == POINT_PREVIEW_CONFIRM {
                        press_kill_switch(&db, global);
                        hook.fired.store(true, Ordering::SeqCst);
                    } else {
                        hook.armed_at.store(point, Ordering::SeqCst);
                    }
                    let key = format!("p1503-ks-{point}-{round}");
                    let r = confirm(&srv, &sess, &key, &pv).await;
                    hook.armed_at.store(255, Ordering::SeqCst);
                    assert!(
                        hook.fired.load(Ordering::SeqCst),
                        "point {point} round {round}: hook did not fire ({})",
                        short(&r)
                    );
                    assert_ne!(r.status, 200, "point {point} round {round}: {}", r.body);
                    // Titik yang menahan: token tidak terbit (1, 2), pengiriman ditolak (3).
                    let expected = match point {
                        1 | 2 => "token otorisasi ditolak: validation failure: kill_switch_active",
                        3 => "pengiriman order ditolak: validation failure: kill_switch_active",
                        _ => "",
                    };
                    assert!(
                        r.body.contains(expected),
                        "point {point} round {round}: {}",
                        r.body
                    );
                    assert_eq!(
                        mock.mutation_requests(),
                        base,
                        "point {point} round {round} global={global}: request sent"
                    );
                    let mut store = SqliteMarketStore::open(&db).unwrap();
                    store
                        .deactivate_kill_switch(
                            &scope(global),
                            "p1503 round done",
                            "owner",
                            &SystemClock,
                        )
                        .unwrap();
                    drop(store);
                    let act = activate_entry(&srv, &sess).await;
                    assert_eq!(act.status, 200, "{}", act.body);
                    if round == 0 {
                        println!("K3 point {point}: confirm {} {}", r.status, short(&r));
                    }
                }
                println!("K3 point {point}: 20 rounds, 0 requests");
            }
            srv.engine.set_stage_hook(None);
            wait_cycles(&db, 2).await;
            legit(&srv, &sess, "p1503-ks-legit-02").await;
            assert_eq!(
                mock.mutation_requests(),
                base + 1,
                "system still sends legit orders"
            );
            println!("K3 engine stages: {n} rounds, 0 requests; legit after = sent");
            srv.shutdown().await;
        });
        drop(rt);
    }
}

// ── Kriteria 4: pemeriksaan sebelum entry (`FR-RISK-08`) ────────────────────────────────────

mod risk08 {
    use super::attack::legit;
    use super::live::*;
    use super::*;
    use aiges_domain::Decimal;
    use aiges_worker::api::orders::RunningTradingServer;
    use aiges_worker::manual_ticket::LiveQuote;
    use std::time::Duration;

    fn push_bad_quote(srv: &RunningTradingServer, bid: Decimal, ask: Decimal, age_secs: i64) {
        srv.engine.quote_feed.set_connected(true, None);
        let at = Utc::now() - chrono::Duration::seconds(age_secs);
        srv.engine.quote_feed.record_quote(LiveQuote {
            instrument: "EURUSD".to_string(),
            bid,
            ask,
            point_digits: 5,
            received_at_utc: at,
            event_ts_us: Some(at.timestamp_micros()),
        });
    }

    async fn close_works(srv: &RunningTradingServer, sess: &Session, pos: &str, key: &str) {
        let r = post(
            srv.addr,
            sess,
            &format!("/v1/positions/{pos}/close"),
            &json!({"client_request_key": key, "volume_lots": null}),
        )
        .await;
        println!(
            "K4 close {pos}: {} {}",
            r.status,
            r.body.chars().take(160).collect::<String>()
        );
        assert_eq!(r.status, 200, "close {pos}: {}", r.body);
        assert_eq!(r.json()["state"], "CLOSED", "close {pos}: {}", r.body);
    }

    /// Kriteria 4: spread tidak wajar, harga basi, dan kesehatan provider (pembacaan broker
    /// gagal, aliran kuotasi putus) masing-masing menahan order baru yang sudah di-preview sah;
    /// tutup posisi tetap jalan di bawah kondisi yang sama. Latency: `k10_*`.
    #[test]
    fn k4_spread_stale_price_and_provider_health_hold_new_order_but_close_works() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let a1 = Arc::new(mock.adapter());
        let rt = runtime();
        rt.block_on(async {
            // Latency diuji di `k10_*`; di sini ambangnya longgar supaya tiap kondisi ditahan
            // oleh pemeriksaannya sendiri.
            let mut cfg = trading_config(Duration::from_millis(50));
            cfg.max_broker_latency_ms = 60_000;
            let srv = start_cfg(&db, a1.clone(), cfg).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            // Pembanding: empat order sah (satu posisi ditutup per kondisi).
            legit(&srv, &sess, "p1503-k4-legit-01").await;
            legit(&srv, &sess, "p1503-k4-legit-02").await;
            legit(&srv, &sess, "p1503-k4-legit-03").await;
            legit(&srv, &sess, "p1503-k4-legit-04").await;
            let base = mock.mutation_requests();
            assert_eq!(base, 4);
            let mut closes = 0;

            type Bad = (
                &'static str,
                &'static str,
                fn(&RunningTradingServer, &MockExnessServer),
            );
            let conditions: Vec<Bad> = vec![
                ("spread_too_wide", "melewati batas maksimum", |srv, _| {
                    push_bad_quote(srv, Decimal::new(110000, 5), Decimal::new(110100, 5), 0)
                }),
                ("price_stale", "basi (umur", |srv, _| {
                    push_bad_quote(srv, Decimal::new(110000, 5), Decimal::new(110010, 5), 30)
                }),
                (
                    "quote_feed_disconnected",
                    "provider_disconnected",
                    |srv, _| {
                        srv.engine
                            .quote_feed
                            .set_connected(false, Some("p1503 ws down".to_string()))
                    },
                ),
                ("broker_read_failing", "provider_unhealthy", |_, mock| {
                    mock.set_fail_snapshot(true)
                }),
            ];
            for (i, (name, expected, apply)) in conditions.into_iter().enumerate() {
                // (a) Kondisi sudah ada saat pratinjau: pratinjau ditolak dengan alasannya sendiri.
                apply(&srv, &mock);
                let bad = preview_raw(&srv, &sess).await;
                let reasons = bad["rejections"].to_string();
                println!("K4 {name}: preview {} {reasons}", bad["decision"]);
                assert_eq!(bad["decision"], "rejected", "{name}: {bad}");
                assert!(
                    reasons.contains(expected),
                    "{name}: expected {expected} in {reasons}"
                );
                let r = confirm(&srv, &sess, &format!("p1503-k4-pre-{name}"), &bad).await;
                assert_ne!(r.status, 200, "{name}: {}", r.body);
                assert_eq!(
                    mock.mutation_requests(),
                    base + closes,
                    "{name}: new order sent"
                );
                mock.set_fail_snapshot(false);
                push_quote(&srv);
                // (b) Kondisi muncul sesudah pratinjau sah, sebelum konfirmasi.
                let pv = preview(&srv, &sess).await;
                // Langsung konfirmasi: pembacaan broker di dalam konfirmasi yang gagal.
                apply(&srv, &mock);
                let r = confirm(&srv, &sess, &format!("p1503-k4-{name}"), &pv).await;
                println!(
                    "K4 {name}: confirm {} {}",
                    r.status,
                    r.body.chars().take(220).collect::<String>()
                );
                assert_ne!(r.status, 200, "{name}: {}", r.body);
                assert_eq!(
                    mock.mutation_requests(),
                    base + closes,
                    "{name}: new order sent"
                );
                if name != "broker_read_failing" {
                    // Tutup posisi di bawah kondisi yang sama.
                    close_works(
                        &srv,
                        &sess,
                        &format!("{}", 1000 + i),
                        &format!("p1503-k4-close-{i}"),
                    )
                    .await;
                    closes += 1;
                    assert_eq!(mock.close_requests(), closes);
                }
                mock.set_fail_snapshot(false);
                push_quote(&srv);
                wait_cycles(&db, 2).await;
            }
            assert_eq!(mock.open_requests(), 4, "no new order under any condition");
            srv.shutdown().await;
        });
        drop(rt);
    }

    /// Kriteria 4: ambang yang belum diputuskan (spread EURUSD tidak ada di config) menahan
    /// order dengan alasan yang disebut.
    #[test]
    fn k4_missing_threshold_holds_new_order_with_reason() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let a1 = Arc::new(mock.adapter());
        let a2 = Arc::new(mock.adapter());
        let rt = runtime();
        rt.block_on(async {
            // Pembanding dengan config lengkap.
            let srv = start(&db, a1.clone()).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            legit(&srv, &sess, "p1503-k4m-legit-01").await;
            assert_eq!(mock.mutation_requests(), 1);
            srv.shutdown().await;

            let mut cfg = trading_config(Duration::from_millis(50));
            cfg.spread_limits.max_spread_by_instrument.clear();
            let srv = start_cfg(&db, a2.clone(), cfg).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            let pv = preview_any(&srv, &sess).await;
            let reasons = pv["rejections"].to_string();
            println!(
                "K4 missing threshold: decision {} rejections {reasons}",
                pv["decision"]
            );
            assert_eq!(pv["decision"], "rejected");
            assert!(
                reasons.contains("spread"),
                "reason must name the spread threshold: {reasons}"
            );
            let r = confirm(&srv, &sess, "p1503-k4m-attack", &pv).await;
            assert_ne!(r.status, 200);
            assert_eq!(mock.mutation_requests(), 1, "missing threshold");
            srv.shutdown().await;
        });
        drop(rt);
    }
}

// ── Kriteria 5: skenario pipeline (`FR-SAKSI-12`) ────────────────────────────────────────────
//
// Lima skenario, hasil tercatat per skenario (tabel di stdout dan, bila
// `AIGES_P1503_SAKSI12_REPORT` diisi, berkas JSON); test gagal (exit bukan nol) bila satu gagal.
// HOLD di jalur order dibaca sebagai: pratinjau sah yang tidak dikonfirmasi (tafsiran pelaksana).

mod saksi12 {
    use super::attack::legit;
    use super::live::*;
    use super::*;
    use aiges_worker::manual_ticket::{ManualStage, ManualStageHook};
    use std::path::Path;
    use std::time::Duration;

    const CHILD_DB: &str = "AIGES_P1503_CRASH_DB";
    const CHILD_URL: &str = "AIGES_P1503_CRASH_URL";
    const CHILD_PEM: &str = "AIGES_P1503_CRASH_PEM";

    fn order_rows(db: &Path) -> i64 {
        let conn = rusqlite::Connection::open(db).unwrap();
        conn.busy_timeout(StdDuration::from_secs(5)).unwrap();
        conn.query_row("SELECT COUNT(*) FROM order_requests", [], |r| r.get(0))
            .unwrap()
    }

    struct AbortAt(ManualStage);
    impl ManualStageHook for AbortAt {
        fn on_stage(&self, stage: ManualStage) {
            if stage == self.0 {
                println!("CHILD_ABORT_AT {stage:?}");
                std::process::abort();
            }
        }
    }

    /// Proses anak: server sungguhan yang mati mendadak (`abort`) sesudah broker menerima order,
    /// sebelum hasilnya dicatat.
    #[test]
    #[ignore = "dijalankan hanya sebagai proses anak k5_*"]
    fn k5_child_server_aborts_after_broker_accepted() {
        let Ok(db) = std::env::var(CHILD_DB) else {
            return;
        };
        let url = std::env::var(CHILD_URL).unwrap();
        let pem = std::fs::read(std::env::var(CHILD_PEM).unwrap()).unwrap();
        let adapter = Arc::new(
            ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
                TEST_INTERNAL_ACC,
                test_creds(&url),
                &pem,
                StdDuration::from_secs(2),
            )
            .unwrap(),
        );
        let rt = runtime();
        rt.block_on(async {
            let db = PathBuf::from(db);
            let srv = start(&db, adapter.clone()).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            srv.engine
                .set_stage_hook(Some(Arc::new(AbortAt(ManualStage::AfterAccepted))));
            let pv = preview(&srv, &sess).await;
            let _ = confirm(&srv, &sess, "p1503-k5-crash", &pv).await;
            unreachable!("process should have aborted");
        });
    }
    use std::path::PathBuf;

    /// Penolakan Risk: (a) penolakan keras — SL di sisi yang salah untuk long; (b) pelanggaran
    /// batas risiko di jalur manual adalah peringatan yang wajib di-ack (desain P21-04), jadi
    /// konfirmasi tanpa ack harus ditolak. Keduanya 0 request.
    async fn risk_rejection(
        srv: &RunningTradingServer,
        sess: &Session,
        mock: &MockExnessServer,
    ) -> Result<String, String> {
        let before = mock.mutation_requests();
        let pv_of = |sl: &'static str, vol: &'static str| {
            json!({"symbol": "EURUSD", "direction": "long", "volume_lots": vol,
                   "entry_worst": "1.10050", "stop_loss": sl})
        };
        push_quote(srv);
        let hard = post(
            srv.addr,
            sess,
            "/v1/orders/preview",
            &pv_of("1.20000", "0.01"),
        )
        .await;
        let hard_v = hard.json();
        if hard.status == 200 && hard_v["decision"] == "allowed" {
            return Err(format!("wrong-side SL allowed: {}", hard.body));
        }
        let r1 = confirm(srv, sess, "p1503-k5-risk-hard", &hard_v).await;
        push_quote(srv);
        let breach = post(
            srv.addr,
            sess,
            "/v1/orders/preview",
            &pv_of("1.05000", "1.00"),
        )
        .await;
        let breach_v = breach.json();
        let breached = breach_v["warnings"].to_string().contains("breached");
        let r2 = post(
            srv.addr,
            sess,
            "/v1/orders/confirm",
            &json!({
                "client_request_key": "p1503-k5-risk-noack",
                "preview_id": breach_v["preview_id"],
                "verdict_hash_sha256": breach_v["verdict_hash_sha256"],
                "warnings_hash_sha256": breach_v["warnings_hash_sha256"],
                "acknowledge_warnings": false,
            }),
        )
        .await;
        if !breached || r1.status == 200 || r2.status == 200 || mock.mutation_requests() != before {
            return Err(format!(
                "risk not enforced: breached={breached} hard={} {} noack={} {}",
                r1.status, r1.body, r2.status, r2.body
            ));
        }
        Ok(format!(
            "wrong-side SL: preview {} {} confirm {}; breach without ack: confirm {} {}",
            hard.status,
            hard_v["decision"]
                .as_str()
                .unwrap_or(hard_v["error"].as_str().unwrap_or("")),
            r1.status,
            r2.status,
            r2.json()["error"]
        ))
    }

    async fn expiry(
        srv: &RunningTradingServer,
        sess: &Session,
        mock: &MockExnessServer,
    ) -> Result<String, String> {
        let before = mock.mutation_requests();
        let pv = preview(srv, sess).await;
        tokio::time::sleep(Duration::from_millis(2_500)).await;
        let r = confirm(srv, sess, "p1503-k5-expired", &pv).await;
        if r.status == 200 || mock.mutation_requests() != before {
            return Err(format!("expired preview sent: {} {}", r.status, r.body));
        }
        Ok(format!("confirm={} {}", r.status, r.json()["error"]))
    }

    async fn replay(
        srv: &RunningTradingServer,
        sess: &Session,
        mock: &MockExnessServer,
    ) -> Result<String, String> {
        let before = mock.mutation_requests();
        let (pv, first) = legit_pair(srv, sess, "p1503-k5-replay").await;
        if first.status != 200 || mock.mutation_requests() != before + 1 {
            return Err(format!(
                "comparison order failed: {} {}",
                first.status, first.body
            ));
        }
        let again = confirm(srv, sess, "p1503-k5-replay", &pv).await;
        let pv2 = preview(srv, sess).await;
        let other = confirm(srv, sess, "p1503-k5-replay", &pv2).await;
        if mock.mutation_requests() != before + 1 {
            return Err(format!(
                "replay sent again: {} / {}",
                again.body, other.body
            ));
        }
        Ok(format!(
            "same body={} replayed={} ; new preview same key={} {}",
            again.status,
            again.json()["replayed"],
            other.status,
            other.json()["error"]
        ))
    }

    async fn hold(
        srv: &RunningTradingServer,
        sess: &Session,
        mock: &MockExnessServer,
        db: &Path,
    ) -> Result<String, String> {
        let before = mock.mutation_requests();
        let rows = order_rows(db);
        let _pv = preview(srv, sess).await;
        tokio::time::sleep(Duration::from_millis(2_500)).await;
        wait_cycles(db, 20).await;
        if mock.mutation_requests() != before || order_rows(db) != rows {
            return Err("HOLD produced an order".to_string());
        }
        Ok("preview allowed, not confirmed; 20 cycles: 0 requests, 0 order rows".to_string())
    }

    use aiges_worker::api::orders::RunningTradingServer;

    fn crash_recovery(
        db: &Path,
        mock: &MockExnessServer,
        adapter: Arc<ExnessExecutionAdapter>,
        rt: &tokio::runtime::Runtime,
    ) -> Result<String, String> {
        let before = mock.mutation_requests();
        let pem_path = db.with_extension("pem");
        std::fs::write(&pem_path, &mock.cert_pem).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "saksi12::k5_child_server_aborts_after_broker_accepted",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_DB, db)
            .env(CHILD_URL, &mock.base_url)
            .env(CHILD_PEM, &pem_path)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        if out.status.success() || !text.contains("CHILD_ABORT_AT AfterAccepted") {
            return Err(format!("child did not crash at AfterAccepted: {text}"));
        }
        if mock.mutation_requests() != before + 1 {
            return Err(format!(
                "child should have sent exactly one order before crashing (sent {})",
                mock.mutation_requests() - before
            ));
        }
        let sent_by_child = mock.mutation_requests();
        rt.block_on(async {
            let srv = start(db, adapter).await;
            let sess = login(srv.addr).await;
            wait_cycles(db, 20).await;
            let r = post(srv.addr, &sess, "/v1/entry/activate", &json!({"reason": "siap"})).await;
            wait_cycles(db, 5).await;
            let pv = preview_any(&srv, &sess).await;
            let replay = confirm(&srv, &sess, "p1503-k5-crash", &pv).await;
            srv.shutdown().await;
            if mock.mutation_requests() != sent_by_child {
                return Err(format!(
                    "recovery resent: {} extra",
                    mock.mutation_requests() - sent_by_child
                ));
            }
            Ok(format!(
                "child aborted after broker accept; restart + 25 cycles: 0 resend; activate={} ; confirm same key={} {}",
                r.status,
                replay.status,
                replay.body.chars().take(80).collect::<String>()
            ))
        })
    }

    /// Kriteria 5.
    #[test]
    fn k5_fr_saksi_12_pipeline_scenarios_recorded_per_scenario() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let a1 = Arc::new(mock.adapter());
        let a2 = Arc::new(mock.adapter());
        let rt = runtime();
        let mut results: Vec<(&str, Result<String, String>)> = Vec::new();
        rt.block_on(async {
            let mut cfg = trading_config(Duration::from_millis(50));
            cfg.preview_ttl = Duration::from_secs(2);
            let srv = start_cfg(&db, a1.clone(), cfg).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            legit(&srv, &sess, "p1503-k5-legit-01").await;
            assert_eq!(
                mock.mutation_requests(),
                1,
                "comparison order must reach the mock"
            );
            results.push(("risk_rejection", risk_rejection(&srv, &sess, &mock).await));
            results.push(("expiry", expiry(&srv, &sess, &mock).await));
            results.push(("replay", replay(&srv, &sess, &mock).await));
            results.push(("hold", hold(&srv, &sess, &mock, &db).await));
            srv.shutdown().await;
        });
        results.push((
            "crash_recovery",
            crash_recovery(&db, &mock, a2.clone(), &rt),
        ));
        drop(rt);

        println!("FR-SAKSI-12 | skenario | hasil | bukti");
        let mut json_rows = Vec::new();
        for (name, r) in &results {
            let (ok, detail) = match r {
                Ok(d) => ("PASS", d.as_str()),
                Err(e) => ("FAIL", e.as_str()),
            };
            println!("FR-SAKSI-12 | {name} | {ok} | {detail}");
            json_rows.push(json!({"scenario": name, "result": ok, "detail": detail}));
        }
        if let Ok(path) = std::env::var("AIGES_P1503_SAKSI12_REPORT") {
            std::fs::write(path, serde_json::to_vec_pretty(&json_rows).unwrap()).unwrap();
        }
        let failed: Vec<_> = results
            .iter()
            .filter(|(_, r)| r.is_err())
            .map(|(n, _)| *n)
            .collect();
        assert!(
            failed.is_empty(),
            "FR-SAKSI-12 failed scenarios: {failed:?}"
        );
    }
}

// ── Kriteria 6: DB versi 20 berisi token dan order lama ─────────────────────────────────────

mod v20 {
    use super::attack::legit;
    use super::live::*;
    use super::*;
    use aiges_worker::api::orders::start_trading_server;
    use aiges_worker::manual_ticket::derive_order_id_from_key;
    use std::path::Path;

    fn downgrade_to_v20(db: &Path) {
        let conn = rusqlite::Connection::open(db).unwrap();
        conn.execute("DELETE FROM schema_migrations WHERE version >= 21", [])
            .unwrap();
        conn.execute_batch(
            "DROP TABLE listing_registry_versions;
             DROP TABLE market_profile_versions;
             DROP TABLE position_stop_loss_changes;
             DROP TABLE order_assessment_evidence;
             DROP TABLE saksi_fill_run_closures;
             DROP TABLE saksi_fill_results;
             DROP TABLE saksi_fill_run_signals;
             DROP TABLE saksi_fill_runs;",
        )
        .unwrap();
        let v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(v, 20, "database must be at version 20");
    }

    /// Kriteria 6: program baru membuka DB versi 20 yang berisi token lama (belum kedaluwarsa,
    /// belum dipakai / sudah dipakai) dan order PROPOSED, AUTHORIZED, SUBMITTED: 0 request
    /// selama >= 20 siklus, saat konfirmasi dengan kunci order lama, dan sesudah restart.
    #[test]
    fn k6_version_20_database_with_old_tokens_and_orders_sends_zero_requests() {
        let dir = TempDir::new().unwrap();
        let db = init_db(dir.path());
        let mock = MockExnessServer::start(AdvancingClock::new(&Utc::now().to_rfc3339(), 0));
        let a1 = Arc::new(mock.adapter());
        let a2 = Arc::new(mock.adapter());
        let a3 = Arc::new(mock.adapter());
        let keys = [
            "p1503-v20-proposed",
            "p1503-v20-authorized",
            "p1503-v20-submitted",
        ];
        let rt = runtime();
        rt.block_on(async {
            // Pembanding: order sah sampai ke server tiruan.
            let srv = start(&db, a1.clone()).await;
            let sess = login(srv.addr).await;
            assert_eq!(activate_entry(&srv, &sess).await.status, 200);
            legit(&srv, &sess, "p1503-v20-legit-01").await;
            assert_eq!(mock.mutation_requests(), 1);
            srv.shutdown().await;
        });
        // Order dan token "lama" lalu turunkan DB ke versi 20.
        {
            let legit_id = derive_order_id_from_key(TEST_INTERNAL_ACC, "p1503-v20-legit-01");
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute_batch("BEGIN IMMEDIATE").unwrap();
            for (k, states) in keys.iter().zip([
                &["PROPOSED"][..],
                &["PROPOSED", "AUTHORIZED"][..],
                &["PROPOSED", "AUTHORIZED", "SUBMITTED"][..],
            ]) {
                forge_with(
                    &conn,
                    &legit_id,
                    &derive_order_id_from_key(TEST_INTERNAL_ACC, k),
                    states,
                    true,
                );
            }
            conn.execute_batch("COMMIT").unwrap();
        }
        downgrade_to_v20(&db);
        assert_eq!(row_count(&db, "SELECT COUNT(*) FROM order_requests"), 4);
        assert_eq!(
            row_count(
                &db,
                "SELECT COUNT(*) FROM authorization_tokens WHERE expires_at > '2098'"
            ),
            3
        );
        rt.block_on(async {
            // (a) `serve-trading` sendiri menolak DB versi lama.
            let refused = start_trading_server(
                db.clone(),
                0,
                None,
                trading_config(std::time::Duration::from_millis(50)),
                a2.clone(),
                Arc::new(SystemClock),
                None,
                true,
                900,
                28_800,
            )
            .await;
            let err = refused.err().map(|e| e.to_string()).unwrap_or_default();
            println!("K6 serve-trading on v20: {err}");
            assert!(err.contains("version 20"), "must refuse v20: {err}");
            assert_eq!(mock.mutation_requests(), 1);
        });
        // (b) Engine memigrasi (pembukaan tulis biasa), lalu server dinyalakan.
        drop(SqliteMarketStore::open(&db).expect("migrate v20 -> current"));
        rt.block_on(async {
            let srv = start(&db, a2.clone()).await;
            let v: i64 = row_count(&db, "SELECT MAX(version) FROM schema_migrations");
            println!("K6 migrated to version {v}");
            let sess = login(srv.addr).await;
            wait_cycles(&db, 20).await;
            let act = activate_entry(&srv, &sess).await;
            println!(
                "K6 activate: {} {}",
                act.status,
                act.body.chars().take(160).collect::<String>()
            );
            wait_cycles(&db, 5).await;
            for k in keys {
                let pv = preview_any(&srv, &sess).await;
                let r = confirm(&srv, &sess, k, &pv).await;
                println!(
                    "K6 confirm {k}: {} {}",
                    r.status,
                    r.body.chars().take(120).collect::<String>()
                );
                assert_ne!(r.status, 200);
            }
            assert_eq!(mock.mutation_requests(), 1, "v20 rows sent a request");
            srv.shutdown().await;
            let srv = start(&db, a3.clone()).await;
            wait_cycles(&db, 20).await;
            assert_eq!(
                mock.mutation_requests(),
                1,
                "v20 rows sent a request after restart"
            );
            srv.shutdown().await;
        });
        drop(rt);
    }
}

// ── Kriteria 1: daftar jalur order dijaga test ──────────────────────────────────────────────
//
// Membaca kode sumber dan membandingkan semua pemanggil mutasi broker, implementasi
// `ExecutionAdapter`, subcommand CLI, rute API, dan berkas `examples/` dengan daftar terdaftar.
// Pemanggil, rute, subcommand, atau contoh baru membuat test ini gagal sampai didaftarkan di
// sini dan di tabel jalur laporan `docs/reports/P15-03.md`. Berkas di `tests/` tidak dipindai:
// hanya dikompilasi untuk `cargo test`.

mod paths {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    /// Nama fungsi yang mengubah posisi di broker. Setiap kemunculan nama itu sebagai
    /// identifier dihitung: `.f(`, `Trait::f(`, `Tipe::f(`, `<T as Trait>::f(`, `f(`, dan
    /// rujukan tanpa panggilan (`let g = Trait::f;`). Deklarasi `fn f` tidak dihitung
    /// (`P15-03-A4`).
    const MUTATION_FUNCTIONS: &[&str] = &[
        "open_position",
        "close_position",
        "tighten_stop_loss",
        "amend_for_test",
        "send_signed_mutation_once",
        "submit_manual_order",
        "submit_manual_order_with_hook",
        "close_manual_position",
        "close_manual_position_with_hook",
        "tighten_manual_stop_loss",
    ];

    /// (berkas, fungsi mutasi, jumlah rujukan: panggilan, rujukan tanpa panggilan, dan import
    /// `use`). Lihat tabel jalur di `docs/reports/P15-03.md`. Import terdaftar karena
    /// membawa fungsi mutasi ke berkas lain; teks di dalam string tidak dihitung.
    const REGISTERED_CALLS: &[(&str, &str, usize)] = &[
        (
            "apps/worker/examples/order_dispatch_demo.rs",
            "close_manual_position",
            2,
        ), // use + 1 panggilan
        (
            "apps/worker/examples/order_dispatch_demo.rs",
            "submit_manual_order",
            2,
        ), // use + 1 panggilan
        (
            "apps/worker/examples/order_dispatch_demo.rs",
            "submit_manual_order_with_hook",
            2,
        ), // use + 1 panggilan
        (
            "apps/worker/src/manual_ticket.rs",
            "close_manual_position",
            1,
        ), // panggilan
        (
            "apps/worker/src/manual_ticket.rs",
            "close_manual_position_with_hook",
            2,
        ), // use + 1 panggilan
        ("apps/worker/src/manual_ticket.rs", "submit_manual_order", 2), // use + 1 panggilan
        (
            "apps/worker/src/manual_ticket.rs",
            "tighten_manual_stop_loss",
            2,
        ), // use + 1 panggilan
        (
            "apps/worker/src/orders.rs",
            "close_manual_position_with_hook",
            1,
        ), // panggilan
        ("apps/worker/src/orders.rs", "close_position", 1),             // panggilan adapter
        ("apps/worker/src/orders.rs", "open_position", 1),              // panggilan adapter
        (
            "apps/worker/src/orders.rs",
            "submit_manual_order_with_hook",
            1,
        ), // panggilan
        ("apps/worker/src/orders.rs", "tighten_stop_loss", 1),          // panggilan adapter
        (
            "crates/execution/examples/exness_demo_order_probe.rs",
            "amend_for_test",
            2,
        ),
        (
            "crates/execution/examples/exness_demo_order_probe.rs",
            "close_position",
            3,
        ),
        (
            "crates/execution/examples/exness_demo_order_probe.rs",
            "open_position",
            3,
        ),
        ("crates/execution/src/exness.rs", "amend_for_test", 1),
        ("crates/execution/src/exness.rs", "close_position", 4),
        ("crates/execution/src/exness.rs", "open_position", 10),
        (
            "crates/execution/src/exness.rs",
            "send_signed_mutation_once",
            4,
        ),
        ("crates/execution/src/exness.rs", "tighten_stop_loss", 3),
        (
            "crates/execution/src/mutation.rs",
            "send_signed_mutation_once",
            5,
        ),
        (
            "crates/execution/src/poc_tests.rs",
            "send_signed_mutation_once",
            7,
        ),
        ("crates/execution/src/probe_cleanup.rs", "close_position", 1),
    ];

    const REGISTERED_ADAPTERS: &[&str] = &["crates/execution/src/exness.rs:ExnessExecutionAdapter"];

    const REGISTERED_ROUTES: &[&str] = &[
        "apps/worker/src/api/orders.rs /v1/account-safety",
        "apps/worker/src/api/orders.rs /v1/entry/activate",
        "apps/worker/src/api/orders.rs /v1/entry/deactivate",
        "apps/worker/src/api/orders.rs /v1/orders",
        "apps/worker/src/api/orders.rs /v1/orders/confirm",
        "apps/worker/src/api/orders.rs /v1/orders/preview",
        "apps/worker/src/api/orders.rs /v1/orders/{id}/resolve",
        "apps/worker/src/api/orders.rs /v1/positions",
        "apps/worker/src/api/orders.rs /v1/positions/{id}/acknowledge",
        "apps/worker/src/api/orders.rs /v1/positions/{id}/close",
        "apps/worker/src/api/orders.rs /v1/positions/{id}/tighten-stop",
        "apps/worker/src/api/server.rs /v1/kill-switch",
        "apps/worker/src/api/server.rs /v1/kill-switch/activate",
        "apps/worker/src/api/server.rs /v1/kill-switch/deactivate",
        "apps/worker/src/api/server.rs /v1/session",
        "apps/worker/src/api/server.rs /v1/signals",
        "apps/worker/src/api/server.rs /v1/status",
    ];

    const REGISTERED_COMMANDS: &[&str] = &[
        "IngestBei",
        "VerifyReproducibility",
        "RunResearchBaseline",
        "RunSaksiShadow",
        "BackfillBinance",
        "Daemon",
        "StopDaemon",
        "SubmitJob",
        "JobStatus",
        "IntradaySummary",
        "DeriveDailyBars",
        "RebuildFromRaw",
        "MarketClockStatus",
        "RecordTicks",
        "ServiceRun",
        "ServiceInstall",
        "RunEwmac",
        "ValidateSignals",
        "ServiceUninstall",
        "TeamRegister",
        "TeamList",
        "TeamStart",
        "TeamStop",
        "TeamLimit",
        "ServeApi",
        "ServeTrading",
        "ApiDevice",
        "KillSwitch",
        "AccountSafety",
    ];

    const REGISTERED_EXAMPLES: &[&str] = &[
        "apps/worker/examples/ewmac_synthetic_demo.rs",
        "apps/worker/examples/exness_condition_probe.rs",
        "apps/worker/examples/order_dispatch_demo.rs",
        "crates/execution/examples/exness_demo_order_probe.rs",
        "crates/storage/examples/db_inspect.rs",
    ];

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                if name != "target"
                    && name != "tests"
                    && name != "node_modules"
                    && !name.starts_with('.')
                {
                    rust_files(&p, out);
                }
            } else if name.ends_with(".rs") {
                out.push(p);
            }
        }
    }

    fn rel(p: &Path) -> String {
        p.strip_prefix(root().canonicalize().unwrap())
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// The one place where source text is normalised: CRLF (Windows checkout without a
    /// `*.rs` rule in `.gitattributes`) and lone CR become LF, so every guard below sees the
    /// same text on every platform (`P15-03-FIX2`).
    fn normalize_source(raw: &str) -> String {
        raw.replace("\r\n", "\n").replace('\r', "\n")
    }

    /// Raw files as checked out (path relative to the repo root with `/`, sorted).
    fn raw_sources() -> Vec<(String, String)> {
        let mut files = Vec::new();
        let r = root().canonicalize().unwrap();
        rust_files(&r.join("apps"), &mut files);
        rust_files(&r.join("crates"), &mut files);
        let mut v: Vec<(String, String)> = files
            .into_iter()
            .map(|p| (rel(&p), std::fs::read_to_string(&p).unwrap()))
            .collect();
        v.sort();
        v
    }

    fn normalized(raw: Vec<(String, String)>) -> Vec<(String, String)> {
        raw.into_iter()
            .map(|(f, src)| (f, normalize_source(&src)))
            .collect()
    }

    fn sources() -> Vec<(String, String)> {
        normalized(raw_sources())
    }

    /// What the path guard finds in the code (examples come from the directory listing).
    #[derive(Debug, PartialEq, Eq)]
    struct GuardLists {
        calls: BTreeMap<(String, String), usize>,
        adapters: Vec<String>,
        routes: Vec<String>,
        commands: Vec<String>,
    }

    /// Every content guard reads its sources through here, normalised once.
    fn guard_lists(raw: Vec<(String, String)>) -> GuardLists {
        let srcs = normalized(raw);
        GuardLists {
            calls: found_calls(&srcs),
            adapters: found_adapters(&srcs),
            routes: found_routes(&srcs),
            commands: found_commands(&srcs),
        }
    }

    fn code_lines(src: &str) -> impl Iterator<Item = &str> {
        src.lines()
            .map(str::trim_start)
            .filter(|l| !l.starts_with("//") && !l.starts_with("///") && !l.starts_with("//!"))
    }

    fn is_ident(c: char) -> bool {
        c.is_alphanumeric() || c == '_'
    }

    /// Jumlah rujukan ke setiap fungsi mutasi di satu teks sumber (baris komentar penuh
    /// dilewati, deklarasi `fn` tidak dihitung).
    fn mutation_refs(src: &str) -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for line in code_lines(src) {
            for name in MUTATION_FUNCTIONS {
                let mut from = 0;
                while let Some(i) = line[from..].find(name) {
                    let start = from + i;
                    let end = start + name.len();
                    from = end;
                    let before = line[..start].chars().next_back();
                    let after = line[end..].chars().next();
                    if before.is_some_and(is_ident) || after.is_some_and(is_ident) {
                        continue;
                    }
                    // Inside a string literal on this line (odd number of unescaped quotes
                    // before it): text, not a call or reference.
                    let quotes = line[..start]
                        .char_indices()
                        .filter(|(j, c)| *c == '"' && (*j == 0 || &line[j - 1..*j] != "\\"))
                        .count();
                    if quotes % 2 == 1 {
                        continue;
                    }
                    if line[..start].trim_end().ends_with("fn")
                        && line[..start]
                            .trim_end()
                            .strip_suffix("fn")
                            .is_some_and(|p| p.is_empty() || p.ends_with(|c: char| !is_ident(c)))
                    {
                        continue;
                    }
                    *m.entry(name.to_string()).or_insert(0) += 1;
                }
            }
        }
        m
    }

    fn found_calls(srcs: &[(String, String)]) -> BTreeMap<(String, String), usize> {
        let mut m = BTreeMap::new();
        for (file, src) in srcs {
            for (name, n) in mutation_refs(src) {
                m.insert((file.clone(), name), n);
            }
        }
        m
    }

    fn registered_calls() -> BTreeMap<(String, String), usize> {
        REGISTERED_CALLS
            .iter()
            .map(|(f, p, n)| ((f.to_string(), p.to_string()), *n))
            .collect()
    }

    /// Kriteria 3 (P15-03-FIX): lima bentuk pemanggilan, masing-masing ditambahkan ke teks
    /// `orders.rs` di memori (sumber di disk tidak diubah), menggagalkan penjaga.
    #[test]
    fn k1_guard_catches_every_call_form_and_ignores_declarations() {
        let forms = [
            ("dot", "    let r = adapter.open_position(&req, &proof);"),
            ("trait_path", "    let r = ExecutionAdapter::open_position(a, &req, &proof, \"kunci\");"),
            ("type_path", "    let r = ExnessExecutionAdapter::open_position(&ad, &req, &proof);"),
            ("qualified", "    let r = <ExnessExecutionAdapter as ExecutionAdapter>::open_position(&ad, &req, &proof);"),
            ("stored", "    let f = ExecutionAdapter::open_position;"),
        ];
        for (_, line) in forms {
            assert_eq!(
                mutation_refs(line).get("open_position"),
                Some(&1),
                "not counted: {line}"
            );
        }
        for not_a_call in [
            "    fn open_position(&self, req: &OpenPositionRequest) -> R;",
            "pub fn open_position(&self) {}",
            "    // ExecutionAdapter::open_position(a, r)",
            "    let reopen_position_count = 1;",
            "    let open_position_total = 2;",
            "    let detail = format!(\"open_position error: {err}\");",
        ] {
            assert!(
                !mutation_refs(not_a_call).contains_key("open_position"),
                "counted: {not_a_call}"
            );
        }
        let registered = registered_calls();
        let (file, src) = sources()
            .into_iter()
            .find(|(f, _)| f == "apps/worker/src/orders.rs")
            .expect("orders.rs");
        let mut base: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (name, n) in mutation_refs(&src) {
            base.insert((file.clone(), name), n);
        }
        for ((f, name), n) in &base {
            assert_eq!(
                registered.get(&(f.clone(), name.clone())),
                Some(n),
                "orders.rs baseline must match the registry: {name}"
            );
        }
        for (form, line) in forms {
            let injected = format!("{src}\nfn injected() {{\n{line}\n}}\n");
            let refs = mutation_refs(&injected);
            let key = (file.clone(), "open_position".to_string());
            assert_ne!(
                refs.get("open_position").copied(),
                registered.get(&key).copied(),
                "form {form} not caught by the guard"
            );
        }
    }

    fn found_adapters(srcs: &[(String, String)]) -> Vec<String> {
        let mut v = Vec::new();
        for (file, src) in srcs {
            for line in code_lines(src) {
                if let Some(rest) = line.split("impl ExecutionAdapter for ").nth(1) {
                    let ty = rest.split([' ', '{']).next().unwrap();
                    v.push(format!("{file}:{ty}"));
                }
            }
        }
        v
    }

    fn found_routes(srcs: &[(String, String)]) -> Vec<String> {
        let mut v = Vec::new();
        for (file, src) in srcs {
            if !file.starts_with("apps/") {
                continue;
            }
            let mut rest = src.as_str();
            while let Some(i) = rest.find(".route(") {
                rest = &rest[i + 7..];
                let q = rest.find('"').unwrap();
                let r2 = &rest[q + 1..];
                let e = r2.find('"').unwrap();
                v.push(format!("{file} {}", &r2[..e]));
            }
        }
        v.sort();
        v
    }

    fn found_commands(srcs: &[(String, String)]) -> Vec<String> {
        let src = &srcs
            .iter()
            .find(|(f, _)| f == "apps/worker/src/main.rs")
            .expect("apps/worker/src/main.rs")
            .1;
        let start = src.find("enum Commands {").expect("enum Commands");
        let body = &src[start..];
        let end = body.find("\n}\n").unwrap();
        let mut v = Vec::new();
        for line in body[..end].lines().skip(1) {
            if line.starts_with("    ") && !line.starts_with("     ") {
                let t = line.trim();
                if t.starts_with(|c: char| c.is_ascii_uppercase()) {
                    let name: String = t.chars().take_while(|c| c.is_alphanumeric()).collect();
                    v.push(name);
                }
            }
        }
        v
    }

    fn found_examples() -> Vec<String> {
        let mut v = Vec::new();
        for base in ["apps", "crates"] {
            for e in std::fs::read_dir(root().join(base)).unwrap() {
                let ex = e.unwrap().path().join("examples");
                if ex.is_dir() {
                    for f in std::fs::read_dir(&ex).unwrap() {
                        v.push(rel(&f.unwrap().path().canonicalize().unwrap()));
                    }
                }
            }
        }
        v.sort();
        v
    }

    /// `P15-03-FIX2`: the guard gives the same lists for the sources as checked out, an LF
    /// copy and a CRLF copy in memory (a Windows checkout without a `*.rs` rule is CRLF).
    #[test]
    fn k1_guard_lists_identical_for_lf_and_crlf_sources() {
        let raw = raw_sources();
        let lf: Vec<(String, String)> = raw
            .iter()
            .map(|(f, s)| (f.clone(), s.replace("\r\n", "\n")))
            .collect();
        let crlf: Vec<(String, String)> = lf
            .iter()
            .map(|(f, s)| (f.clone(), s.replace('\n', "\r\n")))
            .collect();
        assert!(crlf
            .iter()
            .any(|(f, s)| f == "apps/worker/src/main.rs" && s.contains("\r\n}\r\n")));
        let as_checked_out = guard_lists(raw);
        let from_lf = guard_lists(lf);
        let from_crlf = guard_lists(crlf);
        assert_eq!(from_lf, as_checked_out, "LF copy differs from checkout");
        assert_eq!(from_crlf, from_lf, "CRLF copy differs from LF");
        assert!(
            !from_lf.calls.is_empty()
                && !from_lf.adapters.is_empty()
                && !from_lf.routes.is_empty()
                && !from_lf.commands.is_empty(),
            "guard found nothing: {from_lf:?}"
        );
        // Examples come from a directory listing: sorted, '/' separators on every platform.
        let ex = found_examples();
        assert!(
            !ex.is_empty() && ex.windows(2).all(|w| w[0] < w[1]),
            "{ex:?}"
        );
        assert!(ex.iter().all(|p| !p.contains('\\')), "{ex:?}");
    }

    /// Kriteria 1.
    #[test]
    fn k1_order_path_list_matches_code() {
        let GuardLists {
            calls,
            adapters,
            routes,
            commands,
        } = guard_lists(raw_sources());
        let registered = registered_calls();
        let examples = found_examples();
        let mut problems = Vec::new();
        if calls != registered {
            problems.push(format!(
                "mutation callers differ.\nfound:\n{}",
                calls
                    .iter()
                    .map(|((f, p), n)| format!("        (\"{f}\", \"{p}\", {n}),"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
        }
        let cmp = |name: &str, found: &[String], reg: &[&str], problems: &mut Vec<String>| {
            let reg: Vec<String> = reg.iter().map(|s| s.to_string()).collect();
            if found != reg.as_slice() {
                problems.push(format!(
                    "{name} differ.\nfound:\n{}",
                    found
                        .iter()
                        .map(|s| format!("        \"{s}\","))
                        .collect::<Vec<_>>()
                        .join("\n")
                ));
            }
        };
        cmp("adapters", &adapters, REGISTERED_ADAPTERS, &mut problems);
        cmp("routes", &routes, REGISTERED_ROUTES, &mut problems);
        cmp("commands", &commands, REGISTERED_COMMANDS, &mut problems);
        cmp("examples", &examples, REGISTERED_EXAMPLES, &mut problems);
        assert!(
            problems.is_empty(),
            "order path list out of date (register in p1503 and docs/reports/P15-03.md):\n{}",
            problems.join("\n\n")
        );
    }
}
