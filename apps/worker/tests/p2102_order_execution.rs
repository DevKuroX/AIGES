//! P21-02 (`P2-E1`): PoC SIGKILL recovery, pre-send gates (`P15-01-A5`, `P15-01-A6`),
//! proof binding (`FR-RISK-10`), reconciliation (`FR-BOT-13`, `FR-RISK-14`),
//! missing-SL protection (`FR-RISK-21`), close while kill switch active (`FR-BOT-29` c),
//! demo flip rejection (`FR-BOT-29` e), and test-only source guard (`P15-01-A7`, `P21-01-A5`).
//!
//! Uses a local ephemeral HTTPS mock Exness server on `127.0.0.1:0` only — zero network,
//! zero real credentials, zero contact with `/home/ubuntu/aiges/demo/`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration as StdDuration, Instant};

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::{
    AuthorizationOrigin, ConsumeAuthorizationTokenRequest, FixedClock,
    IssueAuthorizationTokenRequest, IssuedAuthorizationToken, KillSwitchScope,
    KillSwitchTriggerSource, NewOrderRequest, OrderBrokerUpdateKind, OrderDirection,
    OrderEventKind, OrderLifecycleState, PositionCloseRequest, PositionCloseState,
    ProtectionStatus, REASON_BROKER_OUTCOME_UNKNOWN, REASON_KILL_SWITCH_ACTIVE,
    REASON_OPERATION_POLL_TIMEOUT, REASON_REAL_ACCOUNT_REJECTED,
    REASON_RECONCILE_AMBIGUOUS_MATCHES, REASON_RECONCILE_ZERO_MATCHES,
    REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT, REASON_TOKEN_EXPIRED,
    REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH, REASON_UNPROTECTED_POSITION_MISSING_SL,
};
use aiges_execution::{
    ExecutionAdapter, ExecutionError, ExnessExecutionAdapter, InstrumentConstraints,
    OpenPositionRequest, Side,
};
use aiges_storage::SqliteMarketStore;
use aiges_worker::orders::{
    close_manual_position, recover_and_reconcile_orders, submit_manual_order,
    submit_manual_order_with_hook, CrashHookPoint, OrderSubmissionOutcome, PositionCloseOutcome,
    SubmissionCrashHook, SubmitOrderConfig,
};
use chrono::{DateTime, Utc};
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, KeyPair};
use rust_decimal_macros::dec;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{json, Value};
use tempfile::TempDir;

const TEST_ACCOUNT_NUM: &str = "123456";
const TEST_INTERNAL_ACC: &str = "acc-demo-01";
const TEST_API_KEY: &str = "mock-api-key-p2102";
const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn base_time() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2027-01-12T03:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

fn constraints() -> InstrumentConstraints {
    InstrumentConstraints::new(dec!(0.01), dec!(100), dec!(0.01), 5)
}

fn make_issue_req(
    token_id: &str,
    account_id: &str,
    ttl_secs: i64,
) -> IssueAuthorizationTokenRequest {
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
        ttl_seconds: ttl_secs,
    }
}

fn make_consume_req(
    token_id: &str,
    consumption_id: &str,
    account_id: &str,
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
        actor: "owner".to_string(),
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

fn default_cfg() -> SubmitOrderConfig {
    SubmitOrderConfig::new(StdDuration::from_millis(5), 10, 60)
}

// ---------------------------------------------------------------------------
// Local HTTPS mock Exness server with idempotency-key deduplication
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct MockPosition {
    position_id: String,
    instrument: String,
    side: String,
    volume: String,
    sl_price: Option<String>,
    create_time: String,
    open: bool,
}

#[derive(Clone, Debug)]
struct MockOp {
    status: String,
}

#[derive(Default)]
struct MockState {
    is_demo: bool,
    omit_sl_in_snapshot: bool,
    open_behavior: OpenBehavior,
    op_behavior: OpBehavior,
    post_positions_count: usize,
    post_close_count: usize,
    idem_to_op: HashMap<String, String>,
    ops: HashMap<String, MockOp>,
    positions: Vec<MockPosition>,
    next_id: u64,
    next_op: u64,
    delay_ms_on_open: u64,
    snapshot_delay_ms: u64,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
enum OpenBehavior {
    #[default]
    Accept,
    Http500,
    DropConnection,
    Reject400,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
enum OpBehavior {
    #[default]
    ConfirmImmediately,
    StayPending,
    Reject,
}

impl MockState {
    fn new() -> Self {
        Self {
            is_demo: true,
            next_id: 1000,
            next_op: 5000,
            ..Default::default()
        }
    }

    fn unique_open_positions(&self) -> usize {
        self.positions.iter().filter(|p| p.open).count()
    }
}

struct MockExnessServer {
    base_url: String,
    cert_pem: Vec<u8>,
    state: Arc<Mutex<MockState>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockExnessServer {
    fn start(state: MockState) -> Self {
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "AIGES P21-02 Test CA");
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

        let state = Arc::new(Mutex::new(state));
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

    fn write_cert_file(&self, dir: &Path) -> PathBuf {
        let p = dir.join("mock_ca.pem");
        std::fs::write(&p, &self.cert_pem).unwrap();
        p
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
        let b = json!({
            "access_point": base_url,
            "account_id": TEST_ACCOUNT_NUM
        })
        .to_string();
        write_json(&mut stream, 200, "OK", &b);
        return;
    }

    if method == "GET" && target.ends_with("/account") {
        let is_demo = state.lock().unwrap().is_demo;
        let b = json!({
            "account_id": TEST_ACCOUNT_NUM,
            "stream_id": "s1",
            "account_type": "Standard",
            "create_date": "2026-01-01T00:00:00+00:00",
            "is_demo": is_demo
        })
        .to_string();
        write_json(&mut stream, 200, "OK", &b);
        return;
    }

    if method == "GET" && target.ends_with("/snapshot") {
        let (delay_ms, snapshot_json) = {
            let st = state.lock().unwrap();
            let mut positions = Vec::new();
            let mut orders = Vec::new();
            for p in &st.positions {
                positions.push(json!({
                    "position_id": p.position_id,
                    "direction": p.side,
                    "instrument": p.instrument,
                    "volume": p.volume,
                    "state": if p.open { "open" } else { "closed" },
                    "create_time": p.create_time,
                }));
                if p.open {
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
            }
            (
                st.snapshot_delay_ms,
                json!({
                    "orders": orders,
                    "positions": positions,
                    "account_state": {
                        "balance": "10000.00",
                        "equity": "10000.00",
                        "used_margin": "10.00"
                    }
                })
                .to_string(),
            )
        };
        if delay_ms > 0 {
            thread::sleep(StdDuration::from_millis(delay_ms));
        }
        write_json(&mut stream, 200, "OK", &snapshot_json);
        return;
    }

    if method == "GET" && target.contains("/operations/") {
        let op_id = target.rsplit('/').next().unwrap_or("");
        let status = {
            let st = state.lock().unwrap();
            st.ops
                .get(op_id)
                .map(|o| o.status.clone())
                .unwrap_or_else(|| "pending".to_string())
        };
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
        let (behavior, delay_ms, op_id) = {
            let mut st = state.lock().unwrap();
            st.post_positions_count += 1;
            if let Some(existing_op) = st.idem_to_op.get(&key).cloned() {
                (st.open_behavior.clone(), st.delay_ms_on_open, existing_op)
            } else {
                let op_id = st.next_op.to_string();
                st.next_op += 1;
                let pos_id = st.next_id.to_string();
                st.next_id += 1;
                let op_status = match st.op_behavior {
                    OpBehavior::ConfirmImmediately => "confirmed",
                    OpBehavior::StayPending => "pending",
                    OpBehavior::Reject => "rejected",
                };
                match st.open_behavior {
                    OpenBehavior::Accept | OpenBehavior::DropConnection => {
                        st.idem_to_op.insert(key.clone(), op_id.clone());
                        st.ops.insert(
                            op_id.clone(),
                            MockOp {
                                status: op_status.to_string(),
                            },
                        );
                        if !matches!(st.op_behavior, OpBehavior::Reject) {
                            let sl = if st.omit_sl_in_snapshot {
                                None
                            } else {
                                parsed
                                    .get("stop_loss_price")
                                    .filter(|v| !v.is_null())
                                    .map(|v| json_scalar_to_string(v, "1.09500"))
                            };
                            st.positions.push(MockPosition {
                                position_id: pos_id,
                                instrument: parsed["instrument"]
                                    .as_str()
                                    .unwrap_or("EURUSD")
                                    .into(),
                                side: parsed["side"].as_str().unwrap_or("buy").into(),
                                volume: parsed
                                    .get("volume")
                                    .map(|v| json_scalar_to_string(v, "0.01"))
                                    .unwrap_or_else(|| "0.01".into()),
                                sl_price: sl,
                                create_time: "2027-01-12T03:00:00Z".into(),
                                open: true,
                            });
                        }
                    }
                    OpenBehavior::Http500 | OpenBehavior::Reject400 => {}
                }
                (st.open_behavior.clone(), st.delay_ms_on_open, op_id)
            }
        };
        if delay_ms > 0 {
            thread::sleep(StdDuration::from_millis(delay_ms));
        }
        match behavior {
            OpenBehavior::Accept => {
                let b = json!({
                    "status": "accepted",
                    "operation_id": op_id,
                    "client_request_id": key
                })
                .to_string();
                write_json(&mut stream, 202, "Accepted", &b);
            }
            OpenBehavior::Http500 => {
                write_json(
                    &mut stream,
                    500,
                    "Internal Server Error",
                    r#"{"error":"boom"}"#,
                );
            }
            OpenBehavior::Reject400 => {
                write_json(
                    &mut stream,
                    400,
                    "Bad Request",
                    r#"{"code":3000,"error_message":"REJECTED"}"#,
                );
            }
            OpenBehavior::DropConnection => {
                drop(stream);
            }
        }
        return;
    }

    if method == "DELETE" && target.contains("/positions/") {
        let key = headers
            .get("exn-idempotency-key")
            .cloned()
            .unwrap_or_default();
        let pos_id = target
            .split("/positions/")
            .nth(1)
            .and_then(|s| s.split('?').next())
            .unwrap_or("")
            .to_string();
        let (behavior, op_id) = {
            let mut st = state.lock().unwrap();
            st.post_close_count += 1;
            let op_id = st.next_op.to_string();
            st.next_op += 1;
            let op_status = match st.op_behavior {
                OpBehavior::ConfirmImmediately => "confirmed",
                OpBehavior::StayPending => "pending",
                OpBehavior::Reject => "rejected",
            };
            if matches!(st.open_behavior, OpenBehavior::Accept) {
                st.ops.insert(
                    op_id.clone(),
                    MockOp {
                        status: op_status.to_string(),
                    },
                );
                if let Some(p) = st.positions.iter_mut().find(|p| p.position_id == pos_id) {
                    p.open = false;
                }
            }
            (st.open_behavior.clone(), op_id)
        };
        match behavior {
            OpenBehavior::Accept => {
                let b = json!({
                    "status": "accepted",
                    "operation_id": op_id,
                    "client_request_id": key
                })
                .to_string();
                write_json(&mut stream, 202, "Accepted", &b);
            }
            OpenBehavior::DropConnection => drop(stream),
            OpenBehavior::Http500 => write_json(&mut stream, 500, "Internal Server Error", "{}"),
            OpenBehavior::Reject400 => write_json(
                &mut stream,
                400,
                "Bad Request",
                r#"{"code":3000,"error_message":"NO"}"#,
            ),
        }
        return;
    }

    write_json(
        &mut stream,
        404,
        "Not Found",
        r#"{"code":404,"error_message":"not found"}"#,
    );
}

// ---------------------------------------------------------------------------
// Child process hooks for deterministic & random SIGKILL PoC
// ---------------------------------------------------------------------------

struct HangAtHook(CrashHookPoint);

impl SubmissionCrashHook for HangAtHook {
    fn on_point(&self, point: CrashHookPoint, _store: &mut SqliteMarketStore) {
        if point == self.0 {
            println!("HOOK_REACHED:{point:?}");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            thread::sleep(StdDuration::from_secs(30));
        }
    }
}

fn parse_hook(raw: &str) -> CrashHookPoint {
    match raw {
        "AfterAuthorized" => CrashHookPoint::AfterAuthorized,
        "AfterSubmittedBeforeSend" => CrashHookPoint::AfterSubmittedBeforeSend,
        "AfterSendBeforeRecordOutcome" => CrashHookPoint::AfterSendBeforeRecordOutcome,
        "AfterOperationAccepted" => CrashHookPoint::AfterOperationAccepted,
        "AfterOperationConfirmedBeforeSnapshot" => {
            CrashHookPoint::AfterOperationConfirmedBeforeSnapshot
        }
        other => panic!("unknown hook {other}"),
    }
}

#[test]
fn poc_p2102_child() {
    let mode = std::env::var("AIGES_P2102_CHILD_MODE").ok();
    let Some(mode) = mode else {
        return;
    };
    let db_path = PathBuf::from(std::env::var("AIGES_P2102_DB").unwrap());
    let base_url = std::env::var("AIGES_P2102_URL").unwrap();
    let cert_pem = std::fs::read(std::env::var("AIGES_P2102_CERT").unwrap()).unwrap();
    let order_id = std::env::var("AIGES_P2102_ORDER_ID").unwrap();
    let token_id = std::env::var("AIGES_P2102_TOKEN_ID").unwrap();

    let adapter = ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
        TEST_INTERNAL_ACC,
        test_creds(&base_url),
        &cert_pem,
        StdDuration::from_secs(2),
    )
    .unwrap();
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(base_time());

    match mode.as_str() {
        "hang_at" => {
            let hook_name = std::env::var("AIGES_P2102_HOOK").unwrap();
            let hook = HangAtHook(parse_hook(&hook_name));
            let _ = submit_manual_order_with_hook(
                &mut store,
                &adapter,
                &order_id,
                &make_consume_req(&token_id, &format!("cons-{token_id}"), TEST_INTERNAL_ACC),
                make_open_req(),
                default_cfg(),
                "owner",
                &clock,
                &hook,
            );
        }
        "free_run" => {
            println!("READY_TO_RUN");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let out = submit_manual_order(
                &mut store,
                &adapter,
                &order_id,
                &make_consume_req(&token_id, &format!("cons-{token_id}"), TEST_INTERNAL_ACC),
                make_open_req(),
                default_cfg(),
                "owner",
                &clock,
            );
            println!("FREE_DONE:{out:?}");
        }
        "concurrent_submit" => {
            let go_file = PathBuf::from(std::env::var("AIGES_P2102_GO_FILE").unwrap());
            println!("CHILD_READY:{order_id}");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let deadline = Instant::now() + StdDuration::from_secs(10);
            while !go_file.exists() && Instant::now() < deadline {
                thread::sleep(StdDuration::from_millis(2));
            }
            let out = submit_manual_order(
                &mut store,
                &adapter,
                &order_id,
                &make_consume_req(&token_id, &format!("cons-{token_id}"), TEST_INTERNAL_ACC),
                make_open_req(),
                default_cfg(),
                "owner",
                &clock,
            );
            match out {
                Ok(OrderSubmissionOutcome::Filled { .. }) => println!("RESULT:FILLED"),
                Ok(OrderSubmissionOutcome::RejectedBeforeSend { reason_code, .. }) => {
                    println!("RESULT:REJECTED_BEFORE_SEND:{reason_code}")
                }
                Ok(OrderSubmissionOutcome::Rejected { reason_code, .. }) => {
                    println!("RESULT:REJECTED:{reason_code}")
                }
                Ok(OrderSubmissionOutcome::Unknown { reason_code, .. }) => {
                    println!("RESULT:UNKNOWN:{reason_code}")
                }
                Err(e) => println!("RESULT:ERR:{e}"),
            }
        }
        other => panic!("unknown child mode {other}"),
    }
}

fn verify_invariant_after_crash(
    db_path: &Path,
    order_id: &str,
    server: &MockExnessServer,
    clock: &FixedClock,
) {
    let adapter = server.adapter();
    let mut store = SqliteMarketStore::open(db_path).unwrap();
    let _ = recover_and_reconcile_orders(&mut store, &adapter, "reconciler", 60, clock).unwrap();

    let (post_count, uniq_pos) = {
        let st = server.state.lock().unwrap();
        (st.post_positions_count, st.unique_open_positions())
    };
    assert!(
        post_count <= 1,
        "order {order_id}: server saw {post_count} POST /positions (> 1!)"
    );
    assert!(
        uniq_pos <= 1,
        "order {order_id}: server created {uniq_pos} positions (> 1!)"
    );
    let final_state = store.current_order_state(order_id).unwrap().unwrap();
    if uniq_pos == 0 {
        assert_ne!(
            final_state,
            OrderLifecycleState::Filled,
            "order {order_id}: AIGES claimed FILLED when server has 0 positions!"
        );
    } else {
        assert!(
            matches!(
                final_state,
                OrderLifecycleState::Filled | OrderLifecycleState::Unknown
            ),
            "order {order_id}: server has 1 position, AIGES state must be FILLED or UNKNOWN, got {final_state:?}"
        );
    }
}

/// PoC (Section 7): SIGKILL at every single boundary point + 30 random-timing SIGKILL rounds.
#[test]
fn poc_p2102_sigkill_every_point_and_30_random_rounds() {
    let started = Instant::now();
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());
    let exe = std::env::current_exe().unwrap();

    // 1. Deterministic SIGKILL at ALL 5 hook points.
    for hook in [
        "AfterAuthorized",
        "AfterSubmittedBeforeSend",
        "AfterSendBeforeRecordOutcome",
        "AfterOperationAccepted",
        "AfterOperationConfirmedBeforeSnapshot",
    ] {
        let server = MockExnessServer::start(MockState::new());
        let cert = server.write_cert_file(dir.path());
        let db = dir.path().join(format!("poc-{hook}.sqlite"));
        let oid = format!("ord-{hook}");
        let tid = format!("tok-{hook}");
        {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            s.issue_authorization_token(&make_issue_req(&tid, TEST_INTERNAL_ACC, 120), &clock)
                .unwrap();
            s.create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
                .unwrap();
        }
        let mut child = Command::new(&exe)
            .args(["--exact", "poc_p2102_child", "--nocapture"])
            .env("AIGES_P2102_CHILD_MODE", "hang_at")
            .env("AIGES_P2102_DB", &db)
            .env("AIGES_P2102_URL", &server.base_url)
            .env("AIGES_P2102_CERT", &cert)
            .env("AIGES_P2102_ORDER_ID", &oid)
            .env("AIGES_P2102_TOKEN_ID", &tid)
            .env("AIGES_P2102_HOOK", hook)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        let mut reached = false;
        while reader.read_line(&mut line).unwrap() > 0 {
            if line.contains("HOOK_REACHED:") {
                reached = true;
                break;
            }
            line.clear();
        }
        assert!(reached, "child never reached hook {hook}");
        child.kill().unwrap();
        let _ = child.wait();

        verify_invariant_after_crash(&db, &oid, &server, &clock);
    }

    // 2. 30 random-timing SIGKILL rounds.
    let mut rng: u64 = 0x517c_c1b7_2722_0a95;
    let mut next_u64 = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut random_with_pos = 0usize;
    let mut random_zero_pos = 0usize;
    for round in 0..30usize {
        let mut st = MockState::new();
        st.delay_ms_on_open = 15 + (next_u64() % 40);
        st.snapshot_delay_ms = 10 + (next_u64() % 30);
        let server = MockExnessServer::start(st);
        let cert = server.write_cert_file(dir.path());
        let db = dir.path().join(format!("poc-rand-{round:02}.sqlite"));
        let oid = format!("ord-rand-{round:02}");
        let tid = format!("tok-rand-{round:02}");
        {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            s.issue_authorization_token(&make_issue_req(&tid, TEST_INTERNAL_ACC, 120), &clock)
                .unwrap();
            s.create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
                .unwrap();
        }
        let mut child = Command::new(&exe)
            .args(["--exact", "poc_p2102_child", "--nocapture"])
            .env("AIGES_P2102_CHILD_MODE", "free_run")
            .env("AIGES_P2102_DB", &db)
            .env("AIGES_P2102_URL", &server.base_url)
            .env("AIGES_P2102_CERT", &cert)
            .env("AIGES_P2102_ORDER_ID", &oid)
            .env("AIGES_P2102_TOKEN_ID", &tid)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            if line.contains("READY_TO_RUN") {
                break;
            }
            line.clear();
        }
        let sleep_ms = if round < 10 {
            next_u64() % 18
        } else {
            25 + (next_u64() % 220)
        };
        thread::sleep(StdDuration::from_millis(sleep_ms));
        let _ = child.kill();
        let _ = child.wait();

        verify_invariant_after_crash(&db, &oid, &server, &clock);
        if server.state.lock().unwrap().unique_open_positions() == 1 {
            random_with_pos += 1;
        } else {
            random_zero_pos += 1;
        }
    }

    let elapsed = started.elapsed();
    println!(
        "POC_P2102_SUMMARY deterministic_hooks=5 random_rounds=30 random_with_pos={random_with_pos} random_zero_pos={random_zero_pos} elapsed_ms={}",
        elapsed.as_millis()
    );
    assert!(
        elapsed < StdDuration::from_secs(120),
        "PoC exceeded 120s budget: {elapsed:?}"
    );
}

// ---------------------------------------------------------------------------
// Acceptance Criteria 2..10
// ---------------------------------------------------------------------------

struct MutateStoreHook<F>(std::sync::Mutex<Option<F>>);

impl<F: FnOnce(&mut SqliteMarketStore)> SubmissionCrashHook for MutateStoreHook<F> {
    fn on_point(&self, point: CrashHookPoint, store: &mut SqliteMarketStore) {
        if point == CrashHookPoint::AfterAuthorized {
            if let Some(f) = self.0.lock().unwrap().take() {
                f(store);
            }
        }
    }
}

/// Criterion 2 (`P15-01-A5`): kill switch (active or activated-then-deactivated) or token expiry
/// between `AUTHORIZED` and `SUBMITTED` rejects before send with 0 HTTP requests, plus race test.
#[test]
fn c2_a5_kill_switch_and_expiry_between_authorized_and_submitted_block_send() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());
    let server = MockExnessServer::start(MockState::new());
    let adapter = server.adapter();

    // 2a. Inverted audit_p1501_v2.rs A5: direct record_order_event(SUBMITTED) after KS -> Err.
    {
        let mut s = SqliteMarketStore::open(&dir.path().join("c2-direct.sqlite")).unwrap();
        s.issue_authorization_token(&make_issue_req("tok-d", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("ord-d", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("tok-d", "cons-d", TEST_INTERNAL_ACC),
            "ord-d",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.activate_kill_switch(
            &KillSwitchScope::Global,
            KillSwitchTriggerSource::Manual,
            "manual",
            "audit A5 test",
            "owner",
            &clock,
        )
        .unwrap();
        let err = s
            .record_order_event(
                "ord-d",
                OrderLifecycleState::Submitted,
                OrderEventKind::Transition,
                None,
                "try_submit",
                "must fail after kill switch",
                "engine",
                &clock,
            )
            .expect_err("direct SUBMITTED after kill switch must be rejected");
        assert!(
            err.to_string().contains(REASON_KILL_SWITCH_ACTIVE),
            "expected {REASON_KILL_SWITCH_ACTIVE}, got: {err}"
        );
    }

    // 2b. Kill switch activated right between AUTHORIZED and SUBMITTED -> 0 HTTP requests.
    {
        let mut s = SqliteMarketStore::open(&dir.path().join("c2-ks-active.sqlite")).unwrap();
        s.issue_authorization_token(&make_issue_req("tok-ks1", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("ord-ks1", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        let hook = MutateStoreHook(Mutex::new(Some(|st: &mut SqliteMarketStore| {
            st.activate_kill_switch(
                &KillSwitchScope::Global,
                KillSwitchTriggerSource::Manual,
                "manual",
                "mid-flight kill switch",
                "owner",
                &FixedClock::new(base_time()),
            )
            .unwrap();
        })));
        let out = submit_manual_order_with_hook(
            &mut s,
            &adapter,
            "ord-ks1",
            &make_consume_req("tok-ks1", "cons-ks1", TEST_INTERNAL_ACC),
            make_open_req(),
            default_cfg(),
            "owner",
            &clock,
            &hook,
        )
        .unwrap();
        match out {
            OrderSubmissionOutcome::RejectedBeforeSend { reason_code, .. } => {
                assert_eq!(reason_code, REASON_KILL_SWITCH_ACTIVE);
            }
            other => panic!("expected RejectedBeforeSend(kill_switch_active), got {other:?}"),
        }
        assert_eq!(
            s.current_order_state("ord-ks1").unwrap(),
            Some(OrderLifecycleState::Rejected)
        );
    }

    // 2c. Kill switch activated AND deactivated between AUTHORIZED and SUBMITTED -> 0 HTTP requests.
    {
        let mut s = SqliteMarketStore::open(&dir.path().join("c2-ks-bounce.sqlite")).unwrap();
        s.issue_authorization_token(&make_issue_req("tok-ks2", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("ord-ks2", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        let hook = MutateStoreHook(Mutex::new(Some(|st: &mut SqliteMarketStore| {
            let c = FixedClock::new(base_time());
            st.activate_kill_switch(
                &KillSwitchScope::Account(TEST_INTERNAL_ACC.to_string()),
                KillSwitchTriggerSource::Manual,
                "manual",
                "trip kill switch",
                "owner",
                &c,
            )
            .unwrap();
            st.deactivate_kill_switch(
                &KillSwitchScope::Account(TEST_INTERNAL_ACC.to_string()),
                "re-open after trip",
                "owner",
                &c,
            )
            .unwrap();
        })));
        let out = submit_manual_order_with_hook(
            &mut s,
            &adapter,
            "ord-ks2",
            &make_consume_req("tok-ks2", "cons-ks2", TEST_INTERNAL_ACC),
            make_open_req(),
            default_cfg(),
            "owner",
            &clock,
            &hook,
        )
        .unwrap();
        match out {
            OrderSubmissionOutcome::RejectedBeforeSend { reason_code, .. } => {
                assert_eq!(reason_code, REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH);
            }
            other => panic!("expected RejectedBeforeSend(issued_before_ks), got {other:?}"),
        }
    }

    // 2d. Token expires between AUTHORIZED and SUBMITTED -> 0 HTTP requests.
    {
        let mut s = SqliteMarketStore::open(&dir.path().join("c2-expired.sqlite")).unwrap();
        s.issue_authorization_token(&make_issue_req("tok-exp", TEST_INTERNAL_ACC, 10), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("ord-exp", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("tok-exp", "cons-exp", TEST_INTERNAL_ACC),
            "ord-exp",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        let expired_clock = FixedClock::new(base_time() + chrono::Duration::seconds(10));
        match s
            .begin_order_submission("ord-exp", "engine", &expired_clock)
            .unwrap()
        {
            aiges_storage::SubmissionGateOutcome::RejectedBeforeSend { reason_code, .. } => {
                assert_eq!(reason_code, REASON_TOKEN_EXPIRED);
            }
            other => panic!("expected RejectedBeforeSend(token_expired), got {other:?}"),
        }
        assert_eq!(
            s.current_order_state("ord-exp").unwrap(),
            Some(OrderLifecycleState::Rejected)
        );
    }

    assert_eq!(
        server.state.lock().unwrap().post_positions_count,
        0,
        "A5: mock server must receive 0 POST /positions"
    );

    // 2e. Race test: thread A activates kill switch while thread B attempts submit gate.
    for iter in 0..12 {
        let db = dir.path().join(format!("c2-race-{iter}.sqlite"));
        let oid = format!("ord-race-{iter}");
        let tid = format!("tok-race-{iter}");
        {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            s.issue_authorization_token(&make_issue_req(&tid, TEST_INTERNAL_ACC, 60), &clock)
                .unwrap();
            s.create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
                .unwrap();
            s.consume_authorization_token_and_authorize_order(
                &make_consume_req(&tid, &format!("c-{tid}"), TEST_INTERNAL_ACC),
                &oid,
                "auth",
                "authorize",
                &clock,
            )
            .unwrap();
        }
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let db1 = db.clone();
        let b1 = barrier.clone();
        let t_ks = thread::spawn(move || {
            let mut s = SqliteMarketStore::open(&db1).unwrap();
            b1.wait();
            s.activate_kill_switch(
                &KillSwitchScope::Global,
                KillSwitchTriggerSource::Manual,
                "manual",
                "race trip",
                "owner",
                &FixedClock::new(base_time()),
            )
            .unwrap()
        });
        let db2 = db.clone();
        let oid2 = oid.clone();
        let b2 = barrier.clone();
        let t_sub = thread::spawn(move || {
            let mut s = SqliteMarketStore::open(&db2).unwrap();
            b2.wait();
            s.begin_order_submission(&oid2, "engine", &FixedClock::new(base_time()))
                .unwrap()
        });
        t_ks.join().unwrap();
        let sub_res = t_sub.join().unwrap();
        let s = SqliteMarketStore::open(&db).unwrap();
        let events = s.list_order_events(&oid).unwrap();
        let sub_ev = events
            .iter()
            .find(|e| e.to_state == OrderLifecycleState::Submitted);
        if let aiges_storage::SubmissionGateOutcome::RejectedBeforeSend { reason_code, .. } =
            sub_res
        {
            assert!(
                reason_code == REASON_KILL_SWITCH_ACTIVE
                    || reason_code == REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH,
                "unexpected rejection reason: {reason_code}"
            );
            assert!(sub_ev.is_none());
        } else {
            // Submit won the BEGIN IMMEDIATE lock strictly before kill switch committed.
            assert!(sub_ev.is_some());
        }
    }
}

/// Criterion 3 (`P15-01-A6`): inverted audit_p1501_v2.rs A6 + concurrent 2-process submit.
#[test]
fn c3_a6_two_concurrent_orders_allow_exactly_one_submit() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());

    // 3a. Direct sequential check (inverted audit_p1501_v2.rs A6).
    {
        let mut s = SqliteMarketStore::open(&dir.path().join("c3-seq.sqlite")).unwrap();
        for i in ["1", "2"] {
            s.issue_authorization_token(
                &make_issue_req(&format!("t{i}"), TEST_INTERNAL_ACC, 60),
                &clock,
            )
            .unwrap();
            s.create_order_request(&make_order_req(&format!("o{i}"), TEST_INTERNAL_ACC), &clock)
                .unwrap();
            s.consume_authorization_token_and_authorize_order(
                &make_consume_req(&format!("t{i}"), &format!("c{i}"), TEST_INTERNAL_ACC),
                &format!("o{i}"),
                "auth",
                "authorize",
                &clock,
            )
            .unwrap();
        }
        s.record_order_event(
            "o1",
            OrderLifecycleState::Submitted,
            OrderEventKind::Transition,
            None,
            "send",
            "first submitted",
            "engine",
            &clock,
        )
        .unwrap();
        let err = s
            .record_order_event(
                "o2",
                OrderLifecycleState::Submitted,
                OrderEventKind::Transition,
                None,
                "send",
                "second must be blocked",
                "engine",
                &clock,
            )
            .expect_err("A6: second SUBMITTED while first is SUBMITTED must fail");
        assert!(
            err.to_string()
                .contains(REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT),
            "expected {REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT}, got: {err}"
        );
    }

    // 3b. Concurrent 2-OS-process test: both hit submit_manual_order at the same instant.
    let server = MockExnessServer::start(MockState::new());
    let cert = server.write_cert_file(dir.path());
    let db = dir.path().join("c3-concurrent.sqlite");
    let go_file = dir.path().join("go.signal");
    {
        let mut s = SqliteMarketStore::open(&db).unwrap();
        for i in ["1", "2"] {
            s.issue_authorization_token(
                &make_issue_req(&format!("tok-c{i}"), TEST_INTERNAL_ACC, 120),
                &clock,
            )
            .unwrap();
            s.create_order_request(
                &make_order_req(&format!("ord-c{i}"), TEST_INTERNAL_ACC),
                &clock,
            )
            .unwrap();
        }
    }

    let exe = std::env::current_exe().unwrap();
    let mut children = Vec::new();
    let mut readers = Vec::new();
    for i in ["1", "2"] {
        let mut child = Command::new(&exe)
            .args(["--exact", "poc_p2102_child", "--nocapture"])
            .env("AIGES_P2102_CHILD_MODE", "concurrent_submit")
            .env("AIGES_P2102_DB", &db)
            .env("AIGES_P2102_URL", &server.base_url)
            .env("AIGES_P2102_CERT", &cert)
            .env("AIGES_P2102_ORDER_ID", format!("ord-c{i}"))
            .env("AIGES_P2102_TOKEN_ID", format!("tok-c{i}"))
            .env("AIGES_P2102_GO_FILE", &go_file)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            if line.contains("CHILD_READY:") {
                break;
            }
            line.clear();
        }
        readers.push(reader);
        children.push(child);
    }

    // Release both processes simultaneously.
    std::fs::write(&go_file, b"go").unwrap();
    let mut results = Vec::new();
    for (mut child, mut reader) in children.into_iter().zip(readers) {
        let mut out = String::new();
        reader.read_to_string(&mut out).unwrap();
        let _ = child.wait().unwrap();
        let line = out
            .lines()
            .find(|l| l.starts_with("RESULT:"))
            .unwrap_or("")
            .to_string();
        results.push(line);
    }

    let post_count = server.state.lock().unwrap().post_positions_count;
    assert_eq!(
        post_count, 1,
        "exactly 1 order may hit the mock server, got {post_count} (results={results:?})"
    );
    let filled_count = results.iter().filter(|r| *r == "RESULT:FILLED").count();
    assert_eq!(filled_count, 1, "expected 1 FILLED, got {results:?}");
    let blocked_count = results
        .iter()
        .filter(|r| {
            r.contains(REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT)
                || r.contains("unknown_order_blocks_account")
                || r.contains("token_issued_before")
        })
        .count();
    assert_eq!(
        blocked_count, 1,
        "expected 1 blocked before send, got {results:?}"
    );
}

fn mint_test_proof(
    account_id: &str,
    symbol: &str,
    direction: OrderDirection,
    volume: rust_decimal::Decimal,
    worst_price: rust_decimal::Decimal,
    stop_loss: rust_decimal::Decimal,
    origin: AuthorizationOrigin,
) -> aiges_domain::OrderAuthorizationProof {
    let now = base_time();
    let token = IssuedAuthorizationToken {
        token_id: "tok-bind".into(),
        request_hash_sha256: HASH_A.into(),
        account_id: account_id.into(),
        symbol: symbol.into(),
        direction,
        max_volume: volume,
        worst_price,
        stop_loss,
        origin,
        verdict_hash_sha256: HASH_B.into(),
        warnings_hash_sha256: HASH_C.into(),
        actor: "owner".into(),
        issued_at: now,
        expires_at: now + chrono::Duration::seconds(60),
        issued_after_ks_event_seq: 0,
    };
    let req = ConsumeAuthorizationTokenRequest {
        token_id: "tok-bind".into(),
        consumption_id: "cons-bind".into(),
        request_hash_sha256: HASH_A.into(),
        account_id: account_id.into(),
        symbol: symbol.into(),
        direction,
        requested_volume: volume,
        requested_price: worst_price,
        requested_stop_loss: stop_loss,
        origin,
        verdict_hash_sha256: HASH_B.into(),
        warnings_hash_sha256: HASH_C.into(),
        actor: "owner".into(),
    };
    aiges_domain::OrderAuthorizationProof::mint_for_test(&token, &req, now).unwrap()
}

/// Criterion 4 (`FR-RISK-10`): mismatch on ANY of the 6 bound fields (account_id, symbol,
/// direction, volume, stop_loss, worst_price for Buy & Sell) is rejected before network.
#[test]
fn c4_proof_binding_rejects_every_single_field_mismatch_before_network() {
    let server = MockExnessServer::start(MockState::new());
    let adapter = server.adapter();

    let cases: Vec<(
        &str,
        &str,
        aiges_domain::OrderAuthorizationProof,
        OpenPositionRequest,
    )> = vec![
        (
            "account_id",
            "account_id",
            mint_test_proof(
                "other-account",
                "EURUSD",
                OrderDirection::Long,
                dec!(0.01),
                dec!(1.10500),
                dec!(1.09500),
                AuthorizationOrigin::Manual,
            ),
            make_open_req(),
        ),
        (
            "symbol",
            "symbol",
            mint_test_proof(
                TEST_INTERNAL_ACC,
                "GBPUSD",
                OrderDirection::Long,
                dec!(0.01),
                dec!(1.10500),
                dec!(1.09500),
                AuthorizationOrigin::Manual,
            ),
            make_open_req(),
        ),
        (
            "direction",
            "direction",
            mint_test_proof(
                TEST_INTERNAL_ACC,
                "EURUSD",
                OrderDirection::Short,
                dec!(0.01),
                dec!(1.10000),
                dec!(1.11000),
                AuthorizationOrigin::Manual,
            ),
            make_open_req(),
        ),
        (
            "volume",
            "volume",
            mint_test_proof(
                TEST_INTERNAL_ACC,
                "EURUSD",
                OrderDirection::Long,
                dec!(0.02),
                dec!(1.10500),
                dec!(1.09500),
                AuthorizationOrigin::Manual,
            ),
            make_open_req(),
        ),
        (
            "stop_loss",
            "stop_loss",
            mint_test_proof(
                TEST_INTERNAL_ACC,
                "EURUSD",
                OrderDirection::Long,
                dec!(0.01),
                dec!(1.10500),
                dec!(1.09000),
                AuthorizationOrigin::Manual,
            ),
            make_open_req(),
        ),
        (
            "buy_worst_price",
            "worst_price",
            mint_test_proof(
                TEST_INTERNAL_ACC,
                "EURUSD",
                OrderDirection::Long,
                dec!(0.01),
                dec!(1.10300),
                dec!(1.09500),
                AuthorizationOrigin::Manual,
            ),
            OpenPositionRequest::new(
                "EURUSD",
                Side::Buy,
                dec!(0.01),
                dec!(1.09500),
                dec!(1.10400),
                constraints(),
            ),
        ),
        (
            "sell_worst_price",
            "worst_price",
            mint_test_proof(
                TEST_INTERNAL_ACC,
                "EURUSD",
                OrderDirection::Short,
                dec!(0.01),
                dec!(1.10500),
                dec!(1.11500),
                AuthorizationOrigin::Manual,
            ),
            OpenPositionRequest::new(
                "EURUSD",
                Side::Sell,
                dec!(0.01),
                dec!(1.11500),
                dec!(1.10400),
                constraints(),
            ),
        ),
    ];

    for (case, expected_field, proof, req) in cases {
        let err = adapter
            .open_position(req, proof, &format!("idem-bind-{case}"))
            .expect_err(&format!("case '{case}' must fail before network"));
        match err {
            ExecutionError::AuthorizationMismatch { field, .. } => {
                assert_eq!(field, expected_field, "case '{case}' wrong field");
            }
            other => panic!("case '{case}' expected AuthorizationMismatch, got {other:?}"),
        }
    }

    assert_eq!(
        server.state.lock().unwrap().post_positions_count,
        0,
        "mismatch cases must send 0 HTTP requests"
    );
}

/// Criterion 5 (`FR-BOT-13`): dropped response, HTTP 500, and pending op timeout all end in
/// `UNKNOWN`, block subsequent orders on the account, and never retry (`post_positions_count == 1`).
#[test]
fn c5_uncertain_outcomes_stay_unknown_block_account_and_never_retry() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());

    let scenarios = [
        (
            "drop",
            OpenBehavior::DropConnection,
            OpBehavior::ConfirmImmediately,
            REASON_BROKER_OUTCOME_UNKNOWN,
        ),
        (
            "http500",
            OpenBehavior::Http500,
            OpBehavior::ConfirmImmediately,
            REASON_BROKER_OUTCOME_UNKNOWN,
        ),
        (
            "pending",
            OpenBehavior::Accept,
            OpBehavior::StayPending,
            REASON_OPERATION_POLL_TIMEOUT,
        ),
    ];

    for (name, open_beh, op_beh, expected_reason) in scenarios {
        let mut st = MockState::new();
        st.open_behavior = open_beh;
        st.op_behavior = op_beh;
        let server = MockExnessServer::start(st);
        let adapter = server.adapter();
        let mut store =
            SqliteMarketStore::open(&dir.path().join(format!("c5-{name}.sqlite"))).unwrap();

        let oid = format!("ord-{name}");
        let tid = format!("tok-{name}");
        store
            .issue_authorization_token(&make_issue_req(&tid, TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        store
            .create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
            .unwrap();

        let out = submit_manual_order(
            &mut store,
            &adapter,
            &oid,
            &make_consume_req(&tid, &format!("cons-{name}"), TEST_INTERNAL_ACC),
            make_open_req(),
            SubmitOrderConfig::new(StdDuration::from_millis(2), 3, 60),
            "owner",
            &clock,
        )
        .unwrap();
        match out {
            OrderSubmissionOutcome::Unknown { reason_code, .. } => {
                assert_eq!(reason_code, expected_reason, "scenario {name}");
            }
            other => panic!("scenario {name}: expected Unknown, got {other:?}"),
        }
        assert_eq!(
            server.state.lock().unwrap().post_positions_count,
            1,
            "scenario {name}: must NOT retry"
        );
        assert_eq!(
            store.current_order_state(&oid).unwrap(),
            Some(OrderLifecycleState::Unknown)
        );
        // Subsequent token issuance on blocked account must fail.
        let err = store
            .issue_authorization_token(
                &make_issue_req(&format!("tok-{name}-2"), TEST_INTERNAL_ACC, 60),
                &clock,
            )
            .expect_err("account with UNKNOWN order must be blocked");
        assert!(err.to_string().contains("unknown_order_blocks_account"));
    }
}

/// Criterion 6 (`FR-RISK-14`): reconciliation handles 1 exact match -> FILLED, 0 matches ->
/// stays UNKNOWN (never REJECTED), 2 ambiguous matches -> stays UNKNOWN, and ignores older
/// similar positions.
#[test]
fn c6_reconciliation_one_zero_two_and_older_similar_position() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());

    let prepare_unknown = |name: &str| {
        let mut s = SqliteMarketStore::open(&dir.path().join(format!("c6-{name}.sqlite"))).unwrap();
        let oid = format!("ord-{name}");
        let tid = format!("tok-{name}");
        s.issue_authorization_token(&make_issue_req(&tid, TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req(&tid, &format!("cons-{name}"), TEST_INTERNAL_ACC),
            &oid,
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.begin_order_submission(&oid, "engine", &clock).unwrap();
        (s, oid)
    };

    // 6a. Exactly 1 matching position with SL -> FILLED Protected.
    {
        let (mut s, oid) = prepare_unknown("one");
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "2001".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: Some("1.09500".into()),
            create_time: "2027-01-12T03:00:00Z".into(),
            open: true,
        });
        let server = MockExnessServer::start(st);
        let res =
            recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", 60, &clock).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].final_state, OrderLifecycleState::Filled);
        assert_eq!(res[0].protection, Some(ProtectionStatus::Protected));
        assert_eq!(
            s.current_order_state(&oid).unwrap(),
            Some(OrderLifecycleState::Filled)
        );
    }

    // 6b. 0 matches (empty snapshot) -> MUST stay UNKNOWN (never infer "not sent" -> REJECTED).
    {
        let (mut s, oid) = prepare_unknown("zero");
        let server = MockExnessServer::start(MockState::new());
        let res =
            recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", 60, &clock).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].final_state, OrderLifecycleState::Unknown);
        assert_eq!(res[0].reason_code, REASON_RECONCILE_ZERO_MATCHES);
        assert_eq!(
            s.current_order_state(&oid).unwrap(),
            Some(OrderLifecycleState::Unknown)
        );
    }

    // 6c. 2 ambiguous matches -> MUST stay UNKNOWN.
    {
        let (mut s, oid) = prepare_unknown("two");
        let mut st = MockState::new();
        for pid in ["3001", "3002"] {
            st.positions.push(MockPosition {
                position_id: pid.into(),
                instrument: "EURUSD".into(),
                side: "buy".into(),
                volume: "0.01".into(),
                sl_price: Some("1.09500".into()),
                create_time: "2027-01-12T03:00:00Z".into(),
                open: true,
            });
        }
        let server = MockExnessServer::start(st);
        let res =
            recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", 60, &clock).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].final_state, OrderLifecycleState::Unknown);
        assert_eq!(res[0].reason_code, REASON_RECONCILE_AMBIGUOUS_MATCHES);
        assert_eq!(
            s.current_order_state(&oid).unwrap(),
            Some(OrderLifecycleState::Unknown)
        );
    }

    // 6d. Older similar position (10 min before submitted_at) -> NOT matched; stays UNKNOWN.
    {
        let (mut s, oid) = prepare_unknown("older");
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "4001".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: Some("1.09500".into()),
            create_time: "2027-01-12T02:50:00Z".into(),
            open: true,
        });
        let server = MockExnessServer::start(st);
        let res =
            recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", 60, &clock).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].final_state, OrderLifecycleState::Unknown);
        assert_eq!(res[0].reason_code, REASON_RECONCILE_ZERO_MATCHES);
        assert_eq!(
            s.current_order_state(&oid).unwrap(),
            Some(OrderLifecycleState::Unknown)
        );
    }
}

/// Criterion 7 (`FR-RISK-21`): filled position missing stop loss -> `UNPROTECTED`,
/// `PROTECTION_ALARM` recorded, account kill switch activated automatically, subsequent order
/// blocked before send.
#[test]
fn c7_filled_without_sl_marks_unprotected_logs_alarm_and_trips_kill_switch() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());
    let mut st = MockState::new();
    st.omit_sl_in_snapshot = true;
    let server = MockExnessServer::start(st);
    let adapter = server.adapter();
    let mut store = SqliteMarketStore::open(&dir.path().join("c7.sqlite")).unwrap();

    store
        .issue_authorization_token(&make_issue_req("tok-unp", TEST_INTERNAL_ACC, 60), &clock)
        .unwrap();
    store
        .create_order_request(&make_order_req("ord-unp", TEST_INTERNAL_ACC), &clock)
        .unwrap();

    let out = submit_manual_order(
        &mut store,
        &adapter,
        "ord-unp",
        &make_consume_req("tok-unp", "cons-unp", TEST_INTERNAL_ACC),
        make_open_req(),
        default_cfg(),
        "owner",
        &clock,
    )
    .unwrap();
    match out {
        OrderSubmissionOutcome::Filled { protection, .. } => {
            assert_eq!(protection, ProtectionStatus::Unprotected);
        }
        other => panic!("expected Filled(Unprotected), got {other:?}"),
    }

    let updates = store.list_order_broker_updates("ord-unp").unwrap();
    assert!(
        updates.iter().any(|u| {
            u.update_kind == OrderBrokerUpdateKind::ProtectionAlarm
                && u.protection_status == ProtectionStatus::Unprotected
                && u.alarm_code.as_deref() == Some(REASON_UNPROTECTED_POSITION_MISSING_SL)
        }),
        "expected PROTECTION_ALARM in order_broker_updates: {updates:?}"
    );

    let ks = store.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
        TEST_INTERNAL_ACC.to_string(),
    ));
    assert!(
        ks.effective_active,
        "account kill switch must be ACTIVE after missing SL"
    );

    let err = store
        .issue_authorization_token(&make_issue_req("tok-after", TEST_INTERNAL_ACC, 60), &clock)
        .expect_err("subsequent token must be blocked by auto kill switch");
    assert!(err.to_string().contains(REASON_KILL_SWITCH_ACTIVE));
}

/// Criterion 8 (`FR-BOT-29` c): `close_manual_position` succeeds while BOTH global and account
/// kill switch are active; uncertain response -> UNKNOWN; blocked when account has UNKNOWN order.
#[test]
fn c8_close_position_succeeds_under_active_kill_switch_and_handles_unknown() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());

    // 8a. Succeeds with BOTH global and account kill switch active.
    {
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "7001".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: Some("1.09500".into()),
            create_time: "2027-01-12T03:00:00Z".into(),
            open: true,
        });
        let server = MockExnessServer::start(st);
        let adapter = server.adapter();
        let mut store = SqliteMarketStore::open(&dir.path().join("c8-ok.sqlite")).unwrap();

        store
            .activate_kill_switch(
                &KillSwitchScope::Global,
                KillSwitchTriggerSource::Manual,
                "manual",
                "global halt",
                "owner",
                &clock,
            )
            .unwrap();
        store
            .activate_kill_switch(
                &KillSwitchScope::Account(TEST_INTERNAL_ACC.to_string()),
                KillSwitchTriggerSource::Manual,
                "manual",
                "account halt",
                "owner",
                &clock,
            )
            .unwrap();

        let req = PositionCloseRequest {
            close_id: "close-01".into(),
            account_id: TEST_INTERNAL_ACC.into(),
            broker_position_id: "7001".into(),
            requested_volume: None,
            actor: "owner".into(),
        };
        let out = close_manual_position(&mut store, &adapter, &req, default_cfg(), &clock).unwrap();
        assert!(
            matches!(out, PositionCloseOutcome::Closed { .. }),
            "got {out:?}"
        );
        assert_eq!(server.state.lock().unwrap().post_close_count, 1);
        assert_eq!(
            store.current_position_close_state("close-01").unwrap(),
            Some(PositionCloseState::Closed)
        );
    }

    // 8b. Uncertain close (drop) -> UNKNOWN, 1 request.
    {
        let mut st = MockState::new();
        st.open_behavior = OpenBehavior::DropConnection;
        let server = MockExnessServer::start(st);
        let mut store = SqliteMarketStore::open(&dir.path().join("c8-unk.sqlite")).unwrap();
        let req = PositionCloseRequest {
            close_id: "close-02".into(),
            account_id: TEST_INTERNAL_ACC.into(),
            broker_position_id: "7002".into(),
            requested_volume: None,
            actor: "owner".into(),
        };
        let out = close_manual_position(&mut store, &server.adapter(), &req, default_cfg(), &clock)
            .unwrap();
        assert!(
            matches!(out, PositionCloseOutcome::Unknown { .. }),
            "got {out:?}"
        );
        assert_eq!(server.state.lock().unwrap().post_close_count, 1);
        assert_eq!(
            store.current_position_close_state("close-02").unwrap(),
            Some(PositionCloseState::Unknown)
        );
    }

    // 8c. Blocked before send when account has UNKNOWN order (0 HTTP requests).
    {
        let server = MockExnessServer::start(MockState::new());
        let mut store = SqliteMarketStore::open(&dir.path().join("c8-blk.sqlite")).unwrap();
        store
            .issue_authorization_token(&make_issue_req("tok-blk", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        store
            .create_order_request(&make_order_req("ord-blk", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        store
            .consume_authorization_token_and_authorize_order(
                &make_consume_req("tok-blk", "cons-blk", TEST_INTERNAL_ACC),
                "ord-blk",
                "auth",
                "authorize",
                &clock,
            )
            .unwrap();
        store
            .begin_order_submission("ord-blk", "engine", &clock)
            .unwrap();
        store
            .recover_submitted_orders_on_startup("crash", "rec", &clock)
            .unwrap();

        let req = PositionCloseRequest {
            close_id: "close-03".into(),
            account_id: TEST_INTERNAL_ACC.into(),
            broker_position_id: "7003".into(),
            requested_volume: None,
            actor: "owner".into(),
        };
        let out = close_manual_position(&mut store, &server.adapter(), &req, default_cfg(), &clock)
            .unwrap();
        assert!(
            matches!(out, PositionCloseOutcome::RejectedBeforeSend { .. }),
            "got {out:?}"
        );
        assert_eq!(server.state.lock().unwrap().post_close_count, 0);
    }
}

/// Criterion 9 (`FR-BOT-29` e): account flips to `is_demo = false` before send -> 0 POST
/// `/positions`, order ends `REJECTED` with `real_account_rejected`.
#[test]
fn c9_real_account_flip_before_send_rejects_with_zero_mutations() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());
    let server = MockExnessServer::start(MockState::new());
    let adapter = server.adapter();
    // Flip account to real AFTER adapter initialization, right before sending the order.
    server.state.lock().unwrap().is_demo = false;
    let mut store = SqliteMarketStore::open(&dir.path().join("c9.sqlite")).unwrap();

    store
        .issue_authorization_token(&make_issue_req("tok-real", TEST_INTERNAL_ACC, 60), &clock)
        .unwrap();
    store
        .create_order_request(&make_order_req("ord-real", TEST_INTERNAL_ACC), &clock)
        .unwrap();

    let out = submit_manual_order(
        &mut store,
        &adapter,
        "ord-real",
        &make_consume_req("tok-real", "cons-real", TEST_INTERNAL_ACC),
        make_open_req(),
        default_cfg(),
        "owner",
        &clock,
    )
    .unwrap();
    match out {
        OrderSubmissionOutcome::Rejected { reason_code, .. } => {
            assert_eq!(reason_code, REASON_REAL_ACCOUNT_REJECTED);
        }
        other => panic!("expected Rejected(real_account_rejected), got {other:?}"),
    }
    assert_eq!(server.state.lock().unwrap().post_positions_count, 0);
    assert_eq!(
        store.current_order_state("ord-real").unwrap(),
        Some(OrderLifecycleState::Rejected)
    );
}

fn scan_production_order_boundaries(workspace_root: &Path) -> Result<(), Vec<String>> {
    let open_pat = concat!(".open_", "position(");
    let close_pat = concat!(".close_", "position(");
    let tighten_pat = concat!(".tighten_stop_", "loss(");
    let seal_pat = concat!("seal_after_", "storage_commit");
    let feat_pat = concat!("storage-", "mint");
    let audit_fn_pat = concat!("audit_proof_", "mint_boundaries");

    const ALLOWED_MUTATION_CALLERS: &[&str] = &["apps/worker/src/orders.rs"];
    const ALLOWED_SEAL_CALLERS: &[&str] = &[
        "crates/domain/src/execution_safety.rs",
        "crates/storage/src/execution_safety.rs",
    ];
    const ALLOWED_FEAT_REFS: &[&str] = &[
        "crates/domain/Cargo.toml",
        "crates/domain/src/execution_safety.rs",
        "crates/storage/Cargo.toml",
    ];

    fn walk(
        dir: &Path,
        root: &Path,
        pats: (&str, &str, &str, &str, &str, &str),
        out: &mut Vec<String>,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if name == "target" || name == ".git" || name == "tests" || name == "examples" {
                    continue;
                }
                walk(&path, root, pats, out);
                continue;
            }
            let is_rs = path.extension().and_then(|e| e.to_str()) == Some("rs");
            let is_cargo_toml = name == "Cargo.toml";
            if !is_rs && !is_cargo_toml {
                continue;
            }
            let Ok(rel_path) = path.strip_prefix(root) else {
                continue;
            };
            let rel_norm = rel_path
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let Ok(contents) = std::fs::read_to_string(&path) else {
                out.push(format!("{rel_norm}:0: unreadable source file"));
                continue;
            };
            let is_exec_internal = rel_norm.starts_with("crates/execution/");
            let is_test_helper_file = matches!(
                name.as_str(),
                "poc_tests.rs" | "test_support.rs" | "integrity_tests.rs" | "probe_cleanup.rs"
            );
            for (idx, line) in contents.lines().enumerate() {
                let line_no = idx + 1;
                if is_rs && line.contains(pats.5) && !rel_norm.contains("/tests/") {
                    out.push(format!(
                        "{rel_norm}:{line_no}: forbidden production reference to {}",
                        pats.5
                    ));
                }
                if line.contains(pats.3) && !ALLOWED_SEAL_CALLERS.contains(&rel_norm.as_str()) {
                    out.push(format!("{rel_norm}:{line_no}: forbidden {}", pats.3));
                }
                if line.contains(pats.4) && !ALLOWED_FEAT_REFS.contains(&rel_norm.as_str()) {
                    out.push(format!("{rel_norm}:{line_no}: forbidden {}", pats.4));
                }
                if is_rs
                    && !is_exec_internal
                    && !is_test_helper_file
                    && !ALLOWED_MUTATION_CALLERS.contains(&rel_norm.as_str())
                    && (line.contains(pats.0) || line.contains(pats.1) || line.contains(pats.2))
                {
                    out.push(format!(
                        "{rel_norm}:{line_no}: direct adapter mutation call outside orders.rs"
                    ));
                }
            }
        }
    }

    let mut violations = Vec::new();
    for top in ["crates", "apps"] {
        let dir = workspace_root.join(top);
        if dir.is_dir() {
            walk(
                &dir,
                workspace_root,
                (
                    open_pat,
                    close_pat,
                    tighten_pat,
                    seal_pat,
                    feat_pat,
                    audit_fn_pat,
                ),
                &mut violations,
            );
        }
    }
    violations.sort();
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Criterion 10 (`FR-RISK-10`, `P15-01-A7`, `P21-01-A5`): test-only source guard proves no
/// production path bypasses `apps/worker/src/orders.rs`, no `audit_proof_mint_boundaries` remains
/// in production code, and the guard catches synthetic bypasses.
#[test]
fn c10_source_guard_no_bypass_path_and_catches_synthetic_violation() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    scan_production_order_boundaries(ws_root)
        .expect("workspace production code must have zero order-boundary violations");

    let tmp = TempDir::new().unwrap();
    let bad_dir = tmp.path().join("apps").join("demo").join("src");
    std::fs::create_dir_all(&bad_dir).unwrap();
    let open_call = concat!("adapter.open_", "position(req, proof, \"k\")");
    std::fs::write(
        bad_dir.join("main.rs"),
        format!("fn bad() {{ {open_call}; }}\n"),
    )
    .unwrap();
    let errs = scan_production_order_boundaries(tmp.path())
        .expect_err("guard must catch direct open_position call outside orders.rs");
    assert!(
        errs.iter().any(|e| e.contains("apps/demo/src/main.rs")),
        "expected apps/demo/src/main.rs violation, got {errs:?}"
    );
}
