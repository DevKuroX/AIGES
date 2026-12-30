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
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration as StdDuration, Instant};

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::{
    AuthorizationOrigin, Clock, ConsumeAuthorizationTokenRequest, Decimal, FixedClock,
    IssueAuthorizationTokenRequest, IssuedAuthorizationToken, KillSwitchScope,
    KillSwitchTriggerSource, NewOrderRequest, OrderBrokerUpdateKind, OrderDirection,
    OrderEventKind, OrderLifecycleState, PositionCloseRequest, PositionCloseState,
    ProtectionStatus, ResolveUnknownCloseByUserRequest, ResolveUnknownOrderByUserRequest,
    UserUnknownCloseChoice, UserUnknownOrderChoice, REASON_BLOCKING_CLOSE_FOR_POSITION,
    REASON_BROKER_OUTCOME_UNKNOWN, REASON_FORBIDDEN_ORIGIN, REASON_KILL_SWITCH_ACTIVE,
    REASON_MIN_ELAPSED_NOT_MET, REASON_OPERATION_POLL_TIMEOUT, REASON_PRE_SEND_SNAPSHOT_FAILED,
    REASON_REAL_ACCOUNT_REJECTED, REASON_RECONCILE_AMBIGUOUS_MATCHES,
    REASON_RECONCILE_CLOSE_AMBIGUOUS, REASON_RECONCILE_CLOSE_POSITION_GONE,
    REASON_RECONCILE_CLOSE_VOLUME_REDUCED, REASON_RECONCILE_UNPROTECTED_NO_OP_ID,
    REASON_RECONCILE_ZERO_MATCHES, REASON_SNAPSHOT_CONTRADICTS_CHOICE,
    REASON_STALE_POSITION_SNAPSHOT, REASON_STALE_SNAPSHOT, REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT,
    REASON_TOKEN_EXPIRED, REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH,
    REASON_UNPROTECTED_POSITION_MISSING_SL, REASON_UNRESOLVED_CLOSE_BLOCKS_ACCOUNT,
};
use aiges_execution::{
    AccountStateSnapshot, ExecutionAdapter, ExecutionError, ExnessExecutionAdapter,
    InstrumentConstraints, OpenPositionRequest, PositionSnapshot, PositionState, Side,
    TradingSnapshot,
};
use aiges_storage::SqliteMarketStore;
use aiges_worker::orders::{
    close_manual_position, close_manual_position_with_hook, recover_and_reconcile_orders,
    resolve_unknown_by_user, submit_manual_order, submit_manual_order_with_hook, CrashHookPoint,
    OrderSubmissionOutcome, PositionCloseOutcome, ResolveUnknownByUserRequest, SubmissionCrashHook,
    SubmitOrderConfig, UserResolutionOutcome,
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
    SubmitOrderConfig::new(StdDuration::from_millis(5), 10)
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
    closed_volume: Decimal,
    idem_to_op: HashMap<String, String>,
    ops: HashMap<String, MockOp>,
    positions: Vec<MockPosition>,
    next_id: u64,
    next_op: u64,
    delay_ms_on_open: u64,
    snapshot_delay_ms: u64,
    close_gate: Option<Arc<CloseGate>>,
}

#[derive(Default)]
struct CloseGate {
    state: Mutex<(bool, bool)>, // (first_close_arrived, release_first_close)
    cvar: Condvar,
}

impl CloseGate {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn arrive_and_wait_release(&self) {
        let mut st = self.state.lock().unwrap();
        if st.0 {
            return;
        }
        st.0 = true;
        self.cvar.notify_all();
        let deadline = Instant::now() + StdDuration::from_secs(15);
        while !st.1 {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                panic!("CloseGate wait_release timed out");
            }
            let (next, _) = self.cvar.wait_timeout(st, rem).unwrap();
            st = next;
        }
    }

    fn wait_first_close_arrived(&self) {
        let mut st = self.state.lock().unwrap();
        let deadline = Instant::now() + StdDuration::from_secs(15);
        while !st.0 {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                panic!("CloseGate wait_first_close_arrived timed out");
            }
            let (next, _) = self.cvar.wait_timeout(st, rem).unwrap();
            st = next;
        }
    }

    fn release_first_close(&self) {
        let mut st = self.state.lock().unwrap();
        st.1 = true;
        self.cvar.notify_all();
    }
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
                                create_time: "2027-01-12T02:59:57Z".into(),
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
        let req_vol: Option<Decimal> = target.split_once('?').and_then(|(_, q)| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix("volume="))
                .and_then(|v| v.parse::<Decimal>().ok())
        });
        let (behavior, op_id, maybe_gate) = {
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
                let mut closed_delta = Decimal::ZERO;
                if let Some(p) = st
                    .positions
                    .iter_mut()
                    .find(|p| p.position_id == pos_id && p.open)
                {
                    let cur: Decimal = p.volume.parse().unwrap_or(Decimal::ZERO);
                    match req_vol {
                        Some(v) if v < cur => {
                            let rem = cur - v;
                            p.volume = rem.normalize().to_string();
                            closed_delta = v;
                        }
                        _ => {
                            p.open = false;
                            closed_delta = cur;
                        }
                    }
                }
                st.closed_volume += closed_delta;
            }
            (st.open_behavior.clone(), op_id, st.close_gate.clone())
        };
        if let Some(gate) = maybe_gate {
            gate.arrive_and_wait_release();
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
        "AfterCloseSubmittedBeforeSend" => CrashHookPoint::AfterCloseSubmittedBeforeSend,
        "AfterCloseSendBeforeRecordOutcome" => CrashHookPoint::AfterCloseSendBeforeRecordOutcome,
        "AfterCloseAcceptedBeforePoll" => CrashHookPoint::AfterCloseAcceptedBeforePoll,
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
            let issued_token = store
                .issue_authorization_token(
                    &make_issue_req(&token_id, TEST_INTERNAL_ACC, 120),
                    &clock,
                )
                .unwrap();
            let _ = submit_manual_order_with_hook(
                &mut store,
                &adapter,
                &order_id,
                issued_token,
                &format!("cons-{token_id}"),
                make_open_req(),
                default_cfg(),
                "owner",
                &clock,
                &hook,
            );
        }
        "hang_close_at" => {
            let hook_name = std::env::var("AIGES_P2102_HOOK").unwrap();
            let pos_id = std::env::var("AIGES_P2102_POS_ID").unwrap();
            let hook = HangAtHook(parse_hook(&hook_name));
            let _ = close_manual_position_with_hook(
                &mut store,
                &adapter,
                &PositionCloseRequest {
                    close_id: order_id,
                    account_id: TEST_INTERNAL_ACC.into(),
                    broker_position_id: pos_id,
                    requested_volume: Some(dec!(0.50)),
                    actor: "owner".into(),
                },
                default_cfg(),
                &clock,
                &hook,
            );
        }
        "free_run" => {
            let issued_token = store
                .issue_authorization_token(
                    &make_issue_req(&token_id, TEST_INTERNAL_ACC, 120),
                    &clock,
                )
                .unwrap();
            println!("READY_TO_RUN");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let out = submit_manual_order(
                &mut store,
                &adapter,
                &order_id,
                issued_token,
                &format!("cons-{token_id}"),
                make_open_req(),
                default_cfg(),
                "owner",
                &clock,
            );
            println!("FREE_DONE:{out:?}");
        }
        "free_close" => {
            let pos_id = std::env::var("AIGES_P2102_POS_ID").unwrap();
            println!("READY_TO_RUN");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let out = close_manual_position(
                &mut store,
                &adapter,
                &PositionCloseRequest {
                    close_id: order_id,
                    account_id: TEST_INTERNAL_ACC.into(),
                    broker_position_id: pos_id,
                    requested_volume: Some(dec!(0.50)),
                    actor: "owner".into(),
                },
                default_cfg(),
                &clock,
            );
            println!("FREE_CLOSE_DONE:{out:?}");
        }
        "concurrent_submit" => {
            let go_file = PathBuf::from(std::env::var("AIGES_P2102_GO_FILE").unwrap());
            let issued_token = store
                .issue_authorization_token(
                    &make_issue_req(&token_id, TEST_INTERNAL_ACC, 120),
                    &clock,
                )
                .unwrap();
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
                issued_token,
                &format!("cons-{token_id}"),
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
        "concurrent_close_sync" => {
            let pos_id = std::env::var("AIGES_P2102_POS_ID").unwrap();
            let sync_adapter = ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
                TEST_INTERNAL_ACC,
                test_creds(&base_url),
                &cert_pem,
                StdDuration::from_secs(15),
            )
            .unwrap();
            println!("CHILD_READY:{order_id}");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let mut trigger = String::new();
            let _ = std::io::stdin().read_line(&mut trigger);
            let out = close_manual_position(
                &mut store,
                &sync_adapter,
                &PositionCloseRequest {
                    close_id: order_id,
                    account_id: TEST_INTERNAL_ACC.into(),
                    broker_position_id: pos_id,
                    requested_volume: Some(dec!(0.50)),
                    actor: "owner".into(),
                },
                default_cfg(),
                &clock,
            );
            match out {
                Ok(PositionCloseOutcome::Closed { .. }) => println!("RESULT:CLOSED"),
                Ok(PositionCloseOutcome::RejectedBeforeSend { reason_code, .. }) => {
                    println!("RESULT:REJECTED_BEFORE_SEND:{reason_code}")
                }
                Ok(PositionCloseOutcome::Rejected { reason_code, .. }) => {
                    println!("RESULT:REJECTED:{reason_code}")
                }
                Ok(PositionCloseOutcome::Unknown { reason_code, .. }) => {
                    println!("RESULT:UNKNOWN:{reason_code}")
                }
                Err(e) => println!("RESULT:ERR:{e}"),
            }
        }
        "concurrent_close" => {
            let go_file = PathBuf::from(std::env::var("AIGES_P2102_GO_FILE").unwrap());
            let pos_id = std::env::var("AIGES_P2102_POS_ID").unwrap();
            println!("CHILD_READY:{order_id}");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let deadline = Instant::now() + StdDuration::from_secs(10);
            while !go_file.exists() && Instant::now() < deadline {
                thread::sleep(StdDuration::from_millis(2));
            }
            let out = close_manual_position(
                &mut store,
                &adapter,
                &PositionCloseRequest {
                    close_id: order_id,
                    account_id: TEST_INTERNAL_ACC.into(),
                    broker_position_id: pos_id,
                    requested_volume: Some(dec!(0.50)),
                    actor: "owner".into(),
                },
                default_cfg(),
                &clock,
            );
            match out {
                Ok(PositionCloseOutcome::Closed { .. }) => println!("RESULT:CLOSED"),
                Ok(PositionCloseOutcome::RejectedBeforeSend { reason_code, .. }) => {
                    println!("RESULT:REJECTED_BEFORE_SEND:{reason_code}")
                }
                Ok(PositionCloseOutcome::Rejected { reason_code, .. }) => {
                    println!("RESULT:REJECTED:{reason_code}")
                }
                Ok(PositionCloseOutcome::Unknown { reason_code, .. }) => {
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
    expect_unprotected_if_filled: bool,
    server: &MockExnessServer,
    clock: &FixedClock,
) {
    let adapter = server.adapter();
    let mut store = SqliteMarketStore::open(db_path).unwrap();
    let _ = recover_and_reconcile_orders(&mut store, &adapter, "reconciler", clock).unwrap();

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
        // P21-02-FIX invariant: any open AIGES position without SL MUST have account kill switch ACTIVE!
        if expect_unprotected_if_filled {
            let ks = store.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
                TEST_INTERNAL_ACC.to_string(),
            ));
            assert!(
                ks.effective_active,
                "order {order_id}: open position without SL MUST have account kill switch ACTIVE after recovery!"
            );
        }
    }
}

fn verify_close_invariant_after_crash(
    db_path: &Path,
    close_id: &str,
    max_requested_volume: Decimal,
    server: &MockExnessServer,
    clock: &FixedClock,
) {
    let adapter = server.adapter();
    let mut store = SqliteMarketStore::open(db_path).unwrap();
    let _ = recover_and_reconcile_orders(&mut store, &adapter, "reconciler", clock).unwrap();

    let (close_count, closed_vol) = {
        let st = server.state.lock().unwrap();
        (st.post_close_count, st.closed_volume)
    };
    assert!(
        close_count <= 1,
        "close {close_id}: server saw {close_count} DELETE /positions (> 1!)"
    );
    assert!(
        closed_vol <= max_requested_volume,
        "close {close_id}: server closed {closed_vol} > requested {max_requested_volume}!"
    );
    if let Some(st) = store.current_position_close_state(close_id).unwrap() {
        if closed_vol == Decimal::ZERO {
            assert_ne!(
                st,
                PositionCloseState::Closed,
                "close {close_id}: AIGES claimed CLOSED when closed_volume == 0!"
            );
        }
    }
}

/// PoC (Section 7 + P21-02-FIX Criterion 2): SIGKILL at every boundary on protected open,
/// unprotected open, AND partial close paths + 30 mixed random-timing SIGKILL rounds.
#[test]
fn poc_p2102_sigkill_every_point_and_30_random_rounds() {
    let started = Instant::now();
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());
    let exe = std::env::current_exe().unwrap();

    // 1a. Deterministic SIGKILL on protected open path (all 5 hooks).
    for hook in [
        "AfterAuthorized",
        "AfterSubmittedBeforeSend",
        "AfterSendBeforeRecordOutcome",
        "AfterOperationAccepted",
        "AfterOperationConfirmedBeforeSnapshot",
    ] {
        let server = MockExnessServer::start(MockState::new());
        let cert = server.write_cert_file(dir.path());
        let db = dir.path().join(format!("poc-prot-{hook}.sqlite"));
        let oid = format!("ord-prot-{hook}");
        let tid = format!("tok-prot-{hook}");
        {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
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
        assert!(reached, "child never reached protected hook {hook}");
        child.kill().unwrap();
        let _ = child.wait();
        verify_invariant_after_crash(&db, &oid, false, &server, &clock);
    }

    // 1b. Deterministic SIGKILL on UNPROTECTED open path (missing SL -> kill switch MUST activate).
    for hook in [
        "AfterSendBeforeRecordOutcome",
        "AfterOperationAccepted",
        "AfterOperationConfirmedBeforeSnapshot",
    ] {
        let mut st = MockState::new();
        st.omit_sl_in_snapshot = true;
        let server = MockExnessServer::start(st);
        let cert = server.write_cert_file(dir.path());
        let db = dir.path().join(format!("poc-unp-{hook}.sqlite"));
        let oid = format!("ord-unp-{hook}");
        let tid = format!("tok-unp-{hook}");
        {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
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
        assert!(reached, "child never reached unprotected hook {hook}");
        child.kill().unwrap();
        let _ = child.wait();
        verify_invariant_after_crash(&db, &oid, true, &server, &clock);
    }

    // 1c. Deterministic SIGKILL on partial close path (0.50 of 1.00).
    for hook in [
        "AfterCloseSubmittedBeforeSend",
        "AfterCloseSendBeforeRecordOutcome",
        "AfterCloseAcceptedBeforePoll",
    ] {
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "9001".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "1.00".into(),
            sl_price: Some("1.09500".into()),
            create_time: "2027-01-12T02:55:00Z".into(),
            open: true,
        });
        let server = MockExnessServer::start(st);
        let cert = server.write_cert_file(dir.path());
        let db = dir.path().join(format!("poc-close-{hook}.sqlite"));
        let cid = format!("cls-{hook}");
        let mut child = Command::new(&exe)
            .args(["--exact", "poc_p2102_child", "--nocapture"])
            .env("AIGES_P2102_CHILD_MODE", "hang_close_at")
            .env("AIGES_P2102_DB", &db)
            .env("AIGES_P2102_URL", &server.base_url)
            .env("AIGES_P2102_CERT", &cert)
            .env("AIGES_P2102_ORDER_ID", &cid)
            .env("AIGES_P2102_TOKEN_ID", "unused")
            .env("AIGES_P2102_POS_ID", "9001")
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
        assert!(reached, "child never reached close hook {hook}");
        child.kill().unwrap();
        let _ = child.wait();
        verify_close_invariant_after_crash(&db, &cid, dec!(0.50), &server, &clock);
    }

    // 2. 30 mixed random-timing SIGKILL rounds (protected, unprotected, partial close).
    let mut rng: u64 = 0x517c_c1b7_2722_0a95;
    let mut next_u64 = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut random_with_pos = 0usize;
    let mut random_zero_pos = 0usize;
    let mut random_close_rounds = 0usize;
    for round in 0..30usize {
        let mut st = MockState::new();
        st.delay_ms_on_open = 15 + (next_u64() % 40);
        st.snapshot_delay_ms = 10 + (next_u64() % 30);
        let is_close = round >= 23;
        let is_unp = (15..23).contains(&round);
        st.omit_sl_in_snapshot = is_unp;
        if is_close {
            st.positions.push(MockPosition {
                position_id: "9100".into(),
                instrument: "EURUSD".into(),
                side: "buy".into(),
                volume: "1.00".into(),
                sl_price: Some("1.09500".into()),
                create_time: "2027-01-12T02:55:00Z".into(),
                open: true,
            });
        }
        let server = MockExnessServer::start(st);
        let cert = server.write_cert_file(dir.path());
        let db = dir.path().join(format!("poc-rand-{round:02}.sqlite"));
        let oid = format!("ord-rand-{round:02}");
        let tid = format!("tok-rand-{round:02}");
        if !is_close {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
                .unwrap();
            s.create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
                .unwrap();
        }
        let mut cmd = Command::new(&exe);
        cmd.args(["--exact", "poc_p2102_child", "--nocapture"])
            .env(
                "AIGES_P2102_CHILD_MODE",
                if is_close { "free_close" } else { "free_run" },
            )
            .env("AIGES_P2102_DB", &db)
            .env("AIGES_P2102_URL", &server.base_url)
            .env("AIGES_P2102_CERT", &cert)
            .env("AIGES_P2102_ORDER_ID", &oid)
            .env("AIGES_P2102_TOKEN_ID", &tid)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if is_close {
            cmd.env("AIGES_P2102_POS_ID", "9100");
        }
        let mut child = cmd.spawn().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            if line.contains("READY_TO_RUN") {
                break;
            }
            line.clear();
        }
        let sleep_ms = if round % 3 == 0 {
            next_u64() % 25
        } else {
            90 + (next_u64() % 280)
        };
        thread::sleep(StdDuration::from_millis(sleep_ms));
        let _ = child.kill();
        let _ = child.wait();

        if is_close {
            random_close_rounds += 1;
            verify_close_invariant_after_crash(&db, &oid, dec!(0.50), &server, &clock);
        } else {
            verify_invariant_after_crash(&db, &oid, is_unp, &server, &clock);
            if server.state.lock().unwrap().unique_open_positions() == 1 {
                random_with_pos += 1;
            } else {
                random_zero_pos += 1;
            }
        }
    }

    let elapsed = started.elapsed();
    println!(
        "POC_P2102_SUMMARY deterministic_hooks=11 random_rounds=30 random_with_pos={random_with_pos} random_zero_pos={random_zero_pos} random_close_rounds={random_close_rounds} elapsed_ms={}",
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
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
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
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        let token_ks1 = s
            .issue_authorization_token(&make_issue_req("tok-ks1", TEST_INTERNAL_ACC, 60), &clock)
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
            token_ks1,
            "cons-ks1",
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
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        let token_ks2 = s
            .issue_authorization_token(&make_issue_req("tok-ks2", TEST_INTERNAL_ACC, 60), &clock)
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
            token_ks2,
            "cons-ks2",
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
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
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
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
                .unwrap();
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
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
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
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        for i in ["1", "2"] {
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
            .seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        let issued_token = store
            .issue_authorization_token(&make_issue_req(&tid, TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        store
            .create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
            .unwrap();

        let out = submit_manual_order(
            &mut store,
            &adapter,
            &oid,
            issued_token,
            &format!("cons-{name}"),
            make_open_req(),
            SubmitOrderConfig::new(StdDuration::from_millis(2), 3),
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
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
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
        let res = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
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
        let res = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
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
        let res = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].final_state, OrderLifecycleState::Unknown);
        assert_eq!(res[0].reason_code, REASON_RECONCILE_AMBIGUOUS_MATCHES);
        assert_eq!(
            s.current_order_state(&oid).unwrap(),
            Some(OrderLifecycleState::Unknown)
        );
    }

    // 6d. Pre-existing older similar position in baseline -> NOT matched; stays UNKNOWN.
    {
        let (mut s, oid) = {
            let mut s = SqliteMarketStore::open(&dir.path().join("c6-older.sqlite")).unwrap();
            let oid = "ord-older".to_string();
            let tid = "tok-older".to_string();
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
                .unwrap();
            s.issue_authorization_token(&make_issue_req(&tid, TEST_INTERNAL_ACC, 60), &clock)
                .unwrap();
            s.create_order_request(&make_order_req(&oid, TEST_INTERNAL_ACC), &clock)
                .unwrap();
            s.consume_authorization_token_and_authorize_order(
                &make_consume_req(&tid, "cons-older", TEST_INTERNAL_ACC),
                &oid,
                "auth",
                "authorize",
                &clock,
            )
            .unwrap();
            s.begin_order_submission_with_baseline(&oid, &["4001".to_string()], "engine", &clock)
                .unwrap();
            (s, oid)
        };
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
        let res = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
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
        .seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
        .unwrap();
    let issued_token = store
        .issue_authorization_token(&make_issue_req("tok-unp", TEST_INTERNAL_ACC, 60), &clock)
        .unwrap();
    store
        .create_order_request(&make_order_req("ord-unp", TEST_INTERNAL_ACC), &clock)
        .unwrap();

    let out = submit_manual_order(
        &mut store,
        &adapter,
        "ord-unp",
        issued_token,
        "cons-unp",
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
        st.positions.push(MockPosition {
            position_id: "7002".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: Some("1.09500".into()),
            create_time: "2027-01-12T03:00:00Z".into(),
            open: true,
        });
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
            .seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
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
        .seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
        .unwrap();
    let issued_token = store
        .issue_authorization_token(&make_issue_req("tok-real", TEST_INTERNAL_ACC, 60), &clock)
        .unwrap();
    store
        .create_order_request(&make_order_req("ord-real", TEST_INTERNAL_ACC), &clock)
        .unwrap();

    let out = submit_manual_order(
        &mut store,
        &adapter,
        "ord-real",
        issued_token,
        "cons-real",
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

    // P21-02-A6: verify `begin_order_submission` (without baseline) is strictly gated behind
    // `#[cfg(any(test, feature = "test-support"))]` in crates/storage/src/execution_safety.rs.
    let storage_src =
        std::fs::read_to_string(ws_root.join("crates/storage/src/execution_safety.rs")).unwrap();
    let sig_needle = concat!("pub fn begin_order_", "submission(");
    let lines: Vec<&str> = storage_src.lines().collect();
    let sig_idx = lines
        .iter()
        .position(|l| l.contains(sig_needle))
        .expect("begin_order_submission definition must exist");
    let prev_non_comment = lines[..sig_idx]
        .iter()
        .rev()
        .find(|l| !l.trim().is_empty() && !l.trim().starts_with("//"))
        .copied()
        .unwrap_or("");
    assert_eq!(
        prev_non_comment.trim(),
        "#[cfg(any(test, feature = \"test-support\"))]",
        "P21-02-A6: begin_order_submission MUST be gated behind test-support; found: {prev_non_comment}"
    );
}

// ---------------------------------------------------------------------------
// P21-02-FIX: Inverted audit B1/B2/B3, concurrent close, and user resolution
// ---------------------------------------------------------------------------

struct FailingSnapshotAdapter {
    inner: ExnessExecutionAdapter,
}

impl ExecutionAdapter for FailingSnapshotAdapter {
    fn internal_account_id(&self) -> &str {
        self.inner.internal_account_id()
    }
    fn open_position(
        &self,
        req: OpenPositionRequest,
        auth: aiges_domain::OrderAuthorizationProof,
        key: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        self.inner.open_position(req, auth, key)
    }
    fn tighten_stop_loss(
        &self,
        order_id: &str,
        new_sl: Decimal,
        side: Side,
        cur_sl: Decimal,
        key: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        self.inner
            .tighten_stop_loss(order_id, new_sl, side, cur_sl, key)
    }
    fn close_position(
        &self,
        pos_id: &str,
        vol: Option<Decimal>,
        key: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        self.inner.close_position(pos_id, vol, key)
    }
    fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
        Err(ExecutionError::ReadRequest("mock snapshot down".into()))
    }
    fn operation_status(
        &self,
        op_id: &str,
    ) -> Result<aiges_execution::OperationStatus, ExecutionError> {
        self.inner.operation_status(op_id)
    }
}

fn empty_snapshot_with(positions: Vec<PositionSnapshot>) -> TradingSnapshot {
    TradingSnapshot {
        orders: Vec::new(),
        positions,
        account_state: AccountStateSnapshot {
            balance: dec!(10000),
            equity: dec!(10000),
            used_margin: dec!(10),
        },
    }
}

/// P21-02-FIX Criterion 1: Inverted proofs from lead's `audit_p2102.rs` (B1, B2, B3) +
/// atomic mid-transaction abort test proving alarm & kill switch share ONE transaction.
#[test]
fn fix_c1_inverted_audit_b1_b2_b3() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());

    // B1a: legacy/interrupted row where PROTECTION_ALARM exists without kill switch ->
    // recovery does NOT exclude self-claim, resolves FILLED (Unprotected), and activates KS!
    {
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "1001".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: None,
            create_time: "2027-01-12T03:00:00Z".into(),
            open: true,
        });
        st.ops.insert(
            "77".into(),
            MockOp {
                status: "confirmed".into(),
            },
        );
        let server = MockExnessServer::start(st);
        let mut s = SqliteMarketStore::open(&dir.path().join("fix-b1a.sqlite")).unwrap();
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("t1", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("o1", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("t1", "c1", TEST_INTERNAL_ACC),
            "o1",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.begin_order_submission("o1", "e", &clock).unwrap();
        s.record_order_accepted_atomically("o1", "77", "req-77", "e", &clock)
            .unwrap();
        // Inject orphan PROTECTION_ALARM row with NO kill switch.
        s.record_order_broker_update(
            "o1",
            OrderBrokerUpdateKind::ProtectionAlarm,
            Some("77"),
            None,
            Some("1001"),
            None,
            ProtectionStatus::Unprotected,
            Some(REASON_UNPROTECTED_POSITION_MISSING_SL),
            "orphan alarm",
            &clock,
        )
        .unwrap();
        let res = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
        assert_eq!(res[0].final_state, OrderLifecycleState::Filled, "{res:?}");
        assert_eq!(res[0].protection, Some(ProtectionStatus::Unprotected));
        assert!(
            s.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
                TEST_INTERNAL_ACC.into()
            ))
            .effective_active,
            "B1: account kill switch MUST be active after recovery"
        );
    }

    // B1b: atomic mid-tx abort test (kills M11 if alarm and KS are split into separate txs).
    {
        let db = dir.path().join("fix-b1b-atomic.sqlite");
        let mut s = SqliteMarketStore::open(&db).unwrap();
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("t-ab", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("o-ab", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("t-ab", "c-ab", TEST_INTERNAL_ACC),
            "o-ab",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.begin_order_submission("o-ab", "e", &clock).unwrap();
        s.record_order_accepted_atomically("o-ab", "78", "req-78", "e", &clock)
            .unwrap();

        let raw_conn = rusqlite::Connection::open(&db).unwrap();
        raw_conn
            .execute_batch(
                "CREATE TRIGGER trg_abort_filled BEFORE INSERT ON order_events
                 WHEN NEW.to_state = 'FILLED'
                 BEGIN SELECT RAISE(ABORT, 'inject mid-tx abort'); END;",
            )
            .unwrap();

        let err = s.finalize_order_filled_unprotected_atomically(
            "o-ab",
            TEST_INTERNAL_ACC,
            Some("78"),
            "p-ab",
            None,
            OrderEventKind::Transition,
            REASON_UNPROTECTED_POSITION_MISSING_SL,
            "atomic abort test",
            "e",
            &clock,
        );
        assert!(err.is_err(), "injected trigger must abort the tx");

        let alarm_count: i64 = raw_conn
            .query_row(
                "SELECT COUNT(*) FROM order_broker_updates WHERE update_kind = 'PROTECTION_ALARM'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let ks_count: i64 = raw_conn
            .query_row("SELECT COUNT(*) FROM kill_switch_events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(alarm_count, 0, "M11: alarm MUST roll back with FILLED");
        assert_eq!(ks_count, 0, "M11: kill switch MUST roll back with FILLED");
    }

    // B2: partial close UNKNOWN blocks same position & new account tokens, allows OTHER position,
    // is recovered by recover_and_reconcile_orders (volume unchanged -> stays UNKNOWN, NEVER
    // REJECTED; volume reduced -> CLOSED; full gone -> CLOSED).
    {
        let mut st = MockState::new();
        st.open_behavior = OpenBehavior::DropConnection;
        for pid in ["2001", "2002"] {
            st.positions.push(MockPosition {
                position_id: pid.into(),
                instrument: "EURUSD".into(),
                side: "buy".into(),
                volume: "1.00".into(),
                sl_price: Some("1.09500".into()),
                create_time: "2027-01-12T02:55:00Z".into(),
                open: true,
            });
        }
        let server = MockExnessServer::start(st);
        let adapter = server.adapter();
        let mut s = SqliteMarketStore::open(&dir.path().join("fix-b2.sqlite")).unwrap();

        let o1 = close_manual_position(
            &mut s,
            &adapter,
            &PositionCloseRequest {
                close_id: "k1".into(),
                account_id: TEST_INTERNAL_ACC.into(),
                broker_position_id: "2001".into(),
                requested_volume: Some(dec!(0.50)),
                actor: "owner".into(),
            },
            default_cfg(),
            &clock,
        )
        .unwrap();
        assert!(matches!(o1, PositionCloseOutcome::Unknown { .. }));

        // Second close on SAME position 2001 MUST be rejected before send!
        let o2 = close_manual_position(
            &mut s,
            &adapter,
            &PositionCloseRequest {
                close_id: "k2".into(),
                account_id: TEST_INTERNAL_ACC.into(),
                broker_position_id: "2001".into(),
                requested_volume: Some(dec!(0.50)),
                actor: "owner".into(),
            },
            default_cfg(),
            &clock,
        )
        .unwrap();
        match o2 {
            PositionCloseOutcome::RejectedBeforeSend { reason_code, .. } => {
                assert_eq!(reason_code, REASON_BLOCKING_CLOSE_FOR_POSITION);
            }
            other => panic!("expected RejectedBeforeSend for same pos, got {other:?}"),
        }
        assert_eq!(server.state.lock().unwrap().post_close_count, 1);

        // Issuing a new order token while close k1 is UNKNOWN MUST fail!
        let tok_err = s
            .issue_authorization_token(&make_issue_req("tok-b2", TEST_INTERNAL_ACC, 60), &clock)
            .expect_err("token must be blocked while close is UNKNOWN");
        assert!(
            tok_err
                .to_string()
                .contains(REASON_UNRESOLVED_CLOSE_BLOCKS_ACCOUNT),
            "got {tok_err}"
        );

        // Closing DIFFERENT position 2002 IS allowed!
        server.state.lock().unwrap().open_behavior = OpenBehavior::Accept;
        let o_other = close_manual_position(
            &mut s,
            &adapter,
            &PositionCloseRequest {
                close_id: "k-other".into(),
                account_id: TEST_INTERNAL_ACC.into(),
                broker_position_id: "2002".into(),
                requested_volume: None,
                actor: "owner".into(),
            },
            default_cfg(),
            &clock,
        )
        .unwrap();
        assert!(matches!(o_other, PositionCloseOutcome::Closed { .. }));

        // Recovery with unchanged volume (1.00) MUST keep k1 UNKNOWN (never REJECTED).
        let rec1 = recover_and_reconcile_orders(&mut s, &adapter, "rec", &clock).unwrap();
        let entry1 = rec1
            .iter()
            .find(|e| e.order_id == "k1")
            .expect("recovery must touch k1");
        assert_eq!(entry1.close_state, Some(PositionCloseState::Unknown));
        assert_eq!(entry1.reason_code, REASON_RECONCILE_CLOSE_AMBIGUOUS);
        assert_eq!(
            s.current_position_close_state("k1").unwrap(),
            Some(PositionCloseState::Unknown)
        );

        // Now reduce 2001 volume by EXACTLY 0.50 -> recovery resolves k1 as CLOSED!
        server
            .state
            .lock()
            .unwrap()
            .positions
            .iter_mut()
            .find(|p| p.position_id == "2001")
            .unwrap()
            .volume = "0.50".into();
        let rec2 = recover_and_reconcile_orders(&mut s, &adapter, "rec", &clock).unwrap();
        let entry2 = rec2
            .iter()
            .find(|e| e.order_id == "k1")
            .expect("recovery must resolve k1");
        assert_eq!(entry2.close_state, Some(PositionCloseState::Closed));
        assert_eq!(entry2.reason_code, REASON_RECONCILE_CLOSE_VOLUME_REDUCED);
        assert_eq!(
            s.current_position_close_state("k1").unwrap(),
            Some(PositionCloseState::Closed)
        );

        // Full close UNKNOWN resolved by position disappearing.
        server.state.lock().unwrap().open_behavior = OpenBehavior::DropConnection;
        let o_full = close_manual_position(
            &mut s,
            &adapter,
            &PositionCloseRequest {
                close_id: "k-full".into(),
                account_id: TEST_INTERNAL_ACC.into(),
                broker_position_id: "2001".into(),
                requested_volume: None,
                actor: "owner".into(),
            },
            default_cfg(),
            &clock,
        )
        .unwrap();
        assert!(matches!(o_full, PositionCloseOutcome::Unknown { .. }));
        server
            .state
            .lock()
            .unwrap()
            .positions
            .iter_mut()
            .find(|p| p.position_id == "2001")
            .unwrap()
            .open = false;
        let rec3 = recover_and_reconcile_orders(&mut s, &adapter, "rec", &clock).unwrap();
        let entry3 = rec3
            .iter()
            .find(|e| e.order_id == "k-full")
            .expect("full close gone");
        assert_eq!(entry3.close_state, Some(PositionCloseState::Closed));
        assert_eq!(entry3.reason_code, REASON_RECONCILE_CLOSE_POSITION_GONE);
    }

    // B3a: hand-opened position 50s before order AND baseline position at same timestamp are
    // NEVER matched as belonging to the order!
    {
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "3010".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: Some("1.09500".into()),
            create_time: "2027-01-12T02:59:10Z".into(),
            open: true,
        });
        st.positions.push(MockPosition {
            position_id: "3020".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: Some("1.09500".into()),
            create_time: "2027-01-12T03:00:00Z".into(),
            open: true,
        });
        let server = MockExnessServer::start(st);
        let mut s = SqliteMarketStore::open(&dir.path().join("fix-b3a.sqlite")).unwrap();
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("t-b3", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("o-b3", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("t-b3", "c-b3", TEST_INTERNAL_ACC),
            "o-b3",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.begin_order_submission_with_baseline(
            "o-b3",
            &["3010".to_string(), "3020".to_string()],
            "e",
            &clock,
        )
        .unwrap();
        let rec = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
        assert_eq!(rec[0].final_state, OrderLifecycleState::Unknown);
        assert_eq!(rec[0].reason_code, REASON_RECONCILE_ZERO_MATCHES);
    }

    // B3b: pre-send snapshot failure rejects order with 0 POST /positions.
    {
        let server = MockExnessServer::start(MockState::new());
        let bad_adapter = FailingSnapshotAdapter {
            inner: server.adapter(),
        };
        let mut s = SqliteMarketStore::open(&dir.path().join("fix-b3b.sqlite")).unwrap();
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        let token_snap = s
            .issue_authorization_token(&make_issue_req("t-snap", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("o-snap", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        let out = submit_manual_order(
            &mut s,
            &bad_adapter,
            "o-snap",
            token_snap,
            "c-snap",
            make_open_req(),
            default_cfg(),
            "owner",
            &clock,
        )
        .unwrap();
        match out {
            OrderSubmissionOutcome::RejectedBeforeSend { reason_code, .. } => {
                assert_eq!(reason_code, REASON_PRE_SEND_SNAPSHOT_FAILED);
            }
            other => panic!("expected RejectedBeforeSend(pre_send_snapshot_failed), got {other:?}"),
        }
        assert_eq!(server.state.lock().unwrap().post_positions_count, 0);
    }

    // B3c: genuine NEW position WITHOUT SL when operation_id is missing -> stays UNKNOWN
    // (NOT FILLED!) while atomically triggering PROTECTION_ALARM + account kill switch!
    {
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "4050".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: None,
            create_time: "2027-01-12T03:00:01Z".into(),
            open: true,
        });
        let server = MockExnessServer::start(st);
        let mut s = SqliteMarketStore::open(&dir.path().join("fix-b3c.sqlite")).unwrap();
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("t-nosl", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("o-nosl", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("t-nosl", "c-nosl", TEST_INTERNAL_ACC),
            "o-nosl",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.begin_order_submission_with_baseline("o-nosl", &[], "e", &clock)
            .unwrap();
        let rec = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
        assert_eq!(rec[0].final_state, OrderLifecycleState::Unknown);
        assert_eq!(rec[0].reason_code, REASON_RECONCILE_UNPROTECTED_NO_OP_ID);
        assert_eq!(rec[0].protection, Some(ProtectionStatus::Unprotected));
        assert!(
            s.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
                TEST_INTERNAL_ACC.into()
            ))
            .effective_active
        );
    }
}

/// P21-02-FIX Criterion 3 & P21-02-A9: two overlapping OS processes closing 0.50 of 1.00
/// on the SAME position with deterministic synchronization (`CloseGate` + stdin trigger,
/// zero `sleep`) send EXACTLY 1 close request (`closed_volume == 0.50`).
#[test]
fn fix_c3_two_concurrent_closes_same_position_one_request() {
    let dir = TempDir::new().unwrap();
    let gate = CloseGate::new();
    let mut st = MockState::new();
    st.close_gate = Some(gate.clone());
    st.positions.push(MockPosition {
        position_id: "5555".into(),
        instrument: "EURUSD".into(),
        side: "buy".into(),
        volume: "1.00".into(),
        sl_price: Some("1.09500".into()),
        create_time: "2027-01-12T02:55:00Z".into(),
        open: true,
    });
    let server = MockExnessServer::start(st);
    let cert = server.write_cert_file(dir.path());
    let db = dir.path().join("fix-c3-close.sqlite");
    let _ = SqliteMarketStore::open(&db).unwrap();

    let exe = std::env::current_exe().unwrap();
    let spawn_child = |cid: &str| {
        let mut child = Command::new(&exe)
            .args(["--exact", "poc_p2102_child", "--nocapture"])
            .env("AIGES_P2102_CHILD_MODE", "concurrent_close_sync")
            .env("AIGES_P2102_DB", &db)
            .env("AIGES_P2102_URL", &server.base_url)
            .env("AIGES_P2102_CERT", &cert)
            .env("AIGES_P2102_ORDER_ID", cid)
            .env("AIGES_P2102_TOKEN_ID", "unused")
            .env("AIGES_P2102_POS_ID", "5555")
            .stdin(Stdio::piped())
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
        (child, reader)
    };

    let (mut c1, mut r1) = spawn_child("cls-c1");
    let (mut c2, mut r2) = spawn_child("cls-c2");

    // 1. Trigger cls-c1 and wait until it is durably SUBMITTED and inside DELETE /positions/5555.
    c1.stdin.as_mut().unwrap().write_all(b"go\n").unwrap();
    c1.stdin.as_mut().unwrap().flush().unwrap();
    gate.wait_first_close_arrived();

    // 2. While cls-c1 is guaranteed in-flight, trigger cls-c2 and wait for it to finish.
    c2.stdin.as_mut().unwrap().write_all(b"go\n").unwrap();
    c2.stdin.as_mut().unwrap().flush().unwrap();
    let mut out2 = String::new();
    r2.read_to_string(&mut out2).unwrap();
    let status2 = c2.wait().unwrap();
    assert!(status2.success(), "cls-c2 exit={status2}, out={out2}");
    let res2 = out2
        .lines()
        .find(|l| l.starts_with("RESULT:"))
        .unwrap_or("")
        .to_string();

    // 3. Release cls-c1 so its DELETE /positions/5555 completes.
    gate.release_first_close();
    let mut out1 = String::new();
    r1.read_to_string(&mut out1).unwrap();
    let status1 = c1.wait().unwrap();
    assert!(status1.success(), "cls-c1 exit={status1}, out={out1}");
    let res1 = out1
        .lines()
        .find(|l| l.starts_with("RESULT:"))
        .unwrap_or("")
        .to_string();

    let (close_count, closed_vol) = {
        let st = server.state.lock().unwrap();
        (st.post_close_count, st.closed_volume)
    };
    assert_eq!(
        res2,
        format!("RESULT:REJECTED_BEFORE_SEND:{REASON_BLOCKING_CLOSE_FOR_POSITION}"),
        "cls-c2 must be deterministically rejected while cls-c1 is in-flight; got {res2} (c1={res1})"
    );
    assert_eq!(res1, "RESULT:CLOSED", "cls-c1 must succeed; got {res1}");
    assert_eq!(
        close_count, 1,
        "expected exact 1 close request, got {close_count} (c1={res1}, c2={res2})"
    );
    assert_eq!(
        closed_vol,
        dec!(0.50),
        "expected total closed volume 0.50, got {closed_vol}"
    );
}

/// P21-02-FIX Criterion 4: `resolve_unknown_by_user` validation (actor/origin, reason, elapsed,
/// snapshot freshness, contradictions), unblocking account, and missing-SL alarm+kill switch.
#[test]
fn fix_c4_resolve_unknown_by_user_rules_and_unblock() {
    let dir = TempDir::new().unwrap();
    let t0 = base_time();
    let c0 = FixedClock::new(t0);
    let c_after = FixedClock::new(t0 + chrono::Duration::seconds(45));

    // Order UNKNOWN setup (no matching position).
    let mut s = SqliteMarketStore::open(&dir.path().join("fix-c4.sqlite")).unwrap();
    s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &c0)
        .unwrap();
    s.issue_authorization_token(&make_issue_req("t-u1", TEST_INTERNAL_ACC, 60), &c0)
        .unwrap();
    s.create_order_request(&make_order_req("o-u1", TEST_INTERNAL_ACC), &c0)
        .unwrap();
    s.consume_authorization_token_and_authorize_order(
        &make_consume_req("t-u1", "c-u1", TEST_INTERNAL_ACC),
        "o-u1",
        "auth",
        "authorize",
        &c0,
    )
    .unwrap();
    s.begin_order_submission_with_baseline("o-u1", &[], "e", &c0)
        .unwrap();
    s.recover_submitted_orders_on_startup("crash", "rec", &c0)
        .unwrap();

    let empty_snap = empty_snapshot_with(Vec::new());
    let matching_pos_snap = empty_snapshot_with(vec![PositionSnapshot {
        position_id: "pos-new-1".into(),
        direction: Side::Buy,
        instrument: "EURUSD".into(),
        initial_volume: None,
        volume: dec!(0.01),
        open_price: None,
        state: PositionState::Open,
        margin_rate: None,
        create_time: t0 + chrono::Duration::seconds(1),
        commission: None,
        swap: None,
        rollover_time: None,
    }]);

    // 1. Forbidden origins & actor labels rejected.
    for origin in [
        AuthorizationOrigin::Bot,
        AuthorizationOrigin::Worker,
        AuthorizationOrigin::Ai,
        AuthorizationOrigin::Mcp,
        AuthorizationOrigin::L2Approval,
    ] {
        let req = ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "checked".into(),
            actor: "owner".into(),
            actor_origin: origin,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        });
        let err = resolve_unknown_by_user(&mut s, &req, &empty_snap, &c_after).unwrap_err();
        assert!(err.to_string().contains(REASON_FORBIDDEN_ORIGIN), "{err}");
    }
    for actor in ["bot", "worker-1", "ai:helper", "mcp/agent"] {
        let req = ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "checked".into(),
            actor: actor.into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        });
        let err = resolve_unknown_by_user(&mut s, &req, &empty_snap, &c_after).unwrap_err();
        assert!(err.to_string().contains(REASON_FORBIDDEN_ORIGIN), "{err}");
    }

    // 2. Empty reason, min_elapsed <= 0, elapsed not met, stale/future snapshot.
    let err = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "   ".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        }),
        &empty_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(err.to_string().contains("reason_detail"), "{err}");

    let err = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "checked".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 0,
        }),
        &empty_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(
        err.to_string().contains(REASON_MIN_ELAPSED_NOT_MET),
        "{err}"
    );

    let err = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "checked".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 60,
        }),
        &empty_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(
        err.to_string().contains(REASON_MIN_ELAPSED_NOT_MET),
        "{err}"
    );

    let err = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "checked".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now() - chrono::Duration::seconds(31),
            min_elapsed_since_submit_secs: 30,
        }),
        &empty_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(err.to_string().contains(REASON_STALE_SNAPSHOT), "{err}");

    let err = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "checked".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now() + chrono::Duration::seconds(2),
            min_elapsed_since_submit_secs: 30,
        }),
        &empty_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(err.to_string().contains(REASON_STALE_SNAPSHOT), "{err}");

    // 3. Contradictions rejected (kills M17 if snapshot check is skipped).
    let err = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::Filled {
                broker_position_id: "pos-missing".into(),
            },
            reason_detail: "checked".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        }),
        &empty_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(
        err.to_string().contains(REASON_SNAPSHOT_CONTRADICTS_CHOICE),
        "{err}"
    );

    let err = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "checked".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        }),
        &matching_pos_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(
        err.to_string().contains(REASON_SNAPSHOT_CONTRADICTS_CHOICE),
        "{err}"
    );

    // 4. Valid NOT_FILLED resolution unblocks the account!
    let res = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u1".into(),
            choice: UserUnknownOrderChoice::NotFilled,
            reason_detail: "confirmed absent in Exness terminal".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        }),
        &empty_snap,
        &c_after,
    )
    .unwrap();
    assert_eq!(
        res,
        UserResolutionOutcome::OrderRejected {
            order_id: "o-u1".into()
        }
    );
    assert_eq!(
        s.current_order_state("o-u1").unwrap(),
        Some(OrderLifecycleState::Rejected)
    );
    // Account is now unblocked: new token issuance succeeds!
    s.issue_authorization_token(&make_issue_req("t-u2", TEST_INTERNAL_ACC, 60), &c_after)
        .unwrap();

    // 5. Valid FILLED resolution WITHOUT SL -> UNPROTECTED + PROTECTION_ALARM + account kill switch ON!
    s.create_order_request(&make_order_req("o-u2", TEST_INTERNAL_ACC), &c_after)
        .unwrap();
    s.consume_authorization_token_and_authorize_order(
        &make_consume_req("t-u2", "c-u2", TEST_INTERNAL_ACC),
        "o-u2",
        "auth",
        "authorize",
        &c_after,
    )
    .unwrap();
    s.begin_order_submission_with_baseline("o-u2", &[], "e", &c_after)
        .unwrap();
    s.recover_submitted_orders_on_startup("crash", "rec", &c_after)
        .unwrap();
    let c_later = FixedClock::new(c_after.now() + chrono::Duration::seconds(45));
    let res2 = resolve_unknown_by_user(
        &mut s,
        &ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
            order_id: "o-u2".into(),
            choice: UserUnknownOrderChoice::Filled {
                broker_position_id: "pos-new-1".into(),
            },
            reason_detail: "seen open without SL".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_later.now(),
            min_elapsed_since_submit_secs: 30,
        }),
        &matching_pos_snap,
        &c_later,
    )
    .unwrap();
    assert_eq!(
        res2,
        UserResolutionOutcome::OrderFilled {
            order_id: "o-u2".into(),
            broker_position_id: "pos-new-1".into(),
            protection: ProtectionStatus::Unprotected,
        }
    );
    assert!(
        s.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(TEST_INTERNAL_ACC.into()))
            .effective_active
    );

    // 6. Close UNKNOWN resolution: contradicts -> rejected; valid NOT_CLOSED -> unblocks!
    let mut s_cls = SqliteMarketStore::open(&dir.path().join("fix-c4-close.sqlite")).unwrap();
    s_cls
        .begin_position_close(
            &PositionCloseRequest {
                close_id: "cls-u1".into(),
                account_id: TEST_INTERNAL_ACC.into(),
                broker_position_id: "pos-c1".into(),
                requested_volume: Some(dec!(0.50)),
                actor: "owner".into(),
            },
            dec!(1.00),
            0,
            &c0,
        )
        .unwrap();
    s_cls
        .recover_in_flight_closes_on_startup(TEST_INTERNAL_ACC, "crash", "rec", &c0)
        .unwrap();
    let unchanged_snap = empty_snapshot_with(vec![PositionSnapshot {
        position_id: "pos-c1".into(),
        direction: Side::Buy,
        instrument: "EURUSD".into(),
        initial_volume: None,
        volume: dec!(1.00),
        open_price: None,
        state: PositionState::Open,
        margin_rate: None,
        create_time: t0,
        commission: None,
        swap: None,
        rollover_time: None,
    }]);
    let err = resolve_unknown_by_user(
        &mut s_cls,
        &ResolveUnknownByUserRequest::Close(ResolveUnknownCloseByUserRequest {
            close_id: "cls-u1".into(),
            choice: UserUnknownCloseChoice::Closed,
            reason_detail: "claim closed".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        }),
        &unchanged_snap,
        &c_after,
    )
    .unwrap_err();
    assert!(
        err.to_string().contains(REASON_SNAPSHOT_CONTRADICTS_CHOICE),
        "{err}"
    );

    let res_cls = resolve_unknown_by_user(
        &mut s_cls,
        &ResolveUnknownByUserRequest::Close(ResolveUnknownCloseByUserRequest {
            close_id: "cls-u1".into(),
            choice: UserUnknownCloseChoice::NotClosed,
            reason_detail: "still 1.00 open in terminal".into(),
            actor: "owner".into(),
            actor_origin: AuthorizationOrigin::Manual,
            snapshot_observed_at: c_after.now(),
            min_elapsed_since_submit_secs: 30,
        }),
        &unchanged_snap,
        &c_after,
    )
    .unwrap();
    assert_eq!(
        res_cls,
        UserResolutionOutcome::CloseRejected {
            close_id: "cls-u1".into()
        }
    );
    assert_eq!(
        s_cls.current_position_close_state("cls-u1").unwrap(),
        Some(PositionCloseState::Rejected)
    );
    assert!(s_cls
        .has_blocking_state_for_close(TEST_INTERNAL_ACC, "pos-c1")
        .unwrap()
        .is_none());
}

// ---------------------------------------------------------------------------
// P21-02-FIX2: Clock-independent matching (P21-02-A5) and baseline gate (P21-02-A6)
// ---------------------------------------------------------------------------

/// P21-02-FIX2 Criterion 1 (inverted audit B5): broker clock skews of 0ms, -1ms, -400ms,
/// -2s, -10min, and +10min MUST still recognize genuine new positions, BOTH with SL (FILLED
/// Protected) and without SL (alarm + account kill switch ACTIVE, with and without operation_id).
#[test]
fn fix2_c1_b5_clock_skew_protected_and_unprotected() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());
    let skews_ms: [i64; 6] = [0, -1, -400, -2_000, -600_000, 600_000];

    for (idx, skew_ms) in skews_ms.iter().enumerate() {
        let create_ts = (base_time() + chrono::Duration::milliseconds(*skew_ms))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

        // (a) With SL + operation_id -> FILLED Protected.
        {
            let mut st = MockState::new();
            st.positions.push(MockPosition {
                position_id: format!("{}", 6000 + idx),
                instrument: "EURUSD".into(),
                side: "buy".into(),
                volume: "0.01".into(),
                sl_price: Some("1.09500".into()),
                create_time: create_ts.clone(),
                open: true,
            });
            st.ops.insert(
                "77".into(),
                MockOp {
                    status: "confirmed".into(),
                },
            );
            let server = MockExnessServer::start(st);
            let mut s = SqliteMarketStore::open(&dir.path().join(format!("b5-sl-op-{idx}.sqlite")))
                .unwrap();
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
                .unwrap();
            s.issue_authorization_token(&make_issue_req("t1", TEST_INTERNAL_ACC, 60), &clock)
                .unwrap();
            s.create_order_request(&make_order_req("o1", TEST_INTERNAL_ACC), &clock)
                .unwrap();
            s.consume_authorization_token_and_authorize_order(
                &make_consume_req("t1", "c1", TEST_INTERNAL_ACC),
                "o1",
                "auth",
                "authorize",
                &clock,
            )
            .unwrap();
            s.begin_order_submission_with_baseline("o1", &[], "e", &clock)
                .unwrap();
            s.record_order_accepted_atomically("o1", "77", "r-77", "e", &clock)
                .unwrap();
            let res =
                recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
            assert_eq!(
                res[0].final_state,
                OrderLifecycleState::Filled,
                "skew={skew_ms}ms"
            );
            assert_eq!(
                res[0].protection,
                Some(ProtectionStatus::Protected),
                "skew={skew_ms}ms"
            );
            if skew_ms.abs() > 60_000 {
                assert!(
                    res[0].detail.contains("clock_skew_note")
                        || s.list_order_broker_updates("o1")
                            .unwrap()
                            .iter()
                            .any(|u| u.detail.contains("clock_skew_note")),
                    "expected clock_skew_note diagnostic for skew={skew_ms}ms"
                );
            }
        }

        // (b) Without SL + operation_id -> FILLED Unprotected + alarm + kill switch ACTIVE.
        {
            let mut st = MockState::new();
            st.positions.push(MockPosition {
                position_id: format!("{}", 6100 + idx),
                instrument: "EURUSD".into(),
                side: "buy".into(),
                volume: "0.01".into(),
                sl_price: None,
                create_time: create_ts.clone(),
                open: true,
            });
            st.ops.insert(
                "77".into(),
                MockOp {
                    status: "confirmed".into(),
                },
            );
            let server = MockExnessServer::start(st);
            let mut s =
                SqliteMarketStore::open(&dir.path().join(format!("b5-nosl-op-{idx}.sqlite")))
                    .unwrap();
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
                .unwrap();
            s.issue_authorization_token(&make_issue_req("t1", TEST_INTERNAL_ACC, 60), &clock)
                .unwrap();
            s.create_order_request(&make_order_req("o1", TEST_INTERNAL_ACC), &clock)
                .unwrap();
            s.consume_authorization_token_and_authorize_order(
                &make_consume_req("t1", "c1", TEST_INTERNAL_ACC),
                "o1",
                "auth",
                "authorize",
                &clock,
            )
            .unwrap();
            s.begin_order_submission_with_baseline("o1", &[], "e", &clock)
                .unwrap();
            s.record_order_accepted_atomically("o1", "77", "r-77", "e", &clock)
                .unwrap();
            let res =
                recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
            assert_eq!(
                res[0].final_state,
                OrderLifecycleState::Filled,
                "skew={skew_ms}ms"
            );
            assert_eq!(
                res[0].protection,
                Some(ProtectionStatus::Unprotected),
                "skew={skew_ms}ms"
            );
            assert!(
                s.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
                    TEST_INTERNAL_ACC.into()
                ))
                .effective_active,
                "skew={skew_ms}ms: unprotected MUST activate kill switch!"
            );
        }

        // (c) Without SL + NO operation_id -> stays UNKNOWN + alarm + kill switch ACTIVE.
        {
            let mut st = MockState::new();
            st.positions.push(MockPosition {
                position_id: format!("{}", 6200 + idx),
                instrument: "EURUSD".into(),
                side: "buy".into(),
                volume: "0.01".into(),
                sl_price: None,
                create_time: create_ts,
                open: true,
            });
            let server = MockExnessServer::start(st);
            let mut s =
                SqliteMarketStore::open(&dir.path().join(format!("b5-nosl-noop-{idx}.sqlite")))
                    .unwrap();
            s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
                .unwrap();
            s.issue_authorization_token(&make_issue_req("t1", TEST_INTERNAL_ACC, 60), &clock)
                .unwrap();
            s.create_order_request(&make_order_req("o1", TEST_INTERNAL_ACC), &clock)
                .unwrap();
            s.consume_authorization_token_and_authorize_order(
                &make_consume_req("t1", "c1", TEST_INTERNAL_ACC),
                "o1",
                "auth",
                "authorize",
                &clock,
            )
            .unwrap();
            s.begin_order_submission_with_baseline("o1", &[], "e", &clock)
                .unwrap();
            let res =
                recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
            assert_eq!(
                res[0].final_state,
                OrderLifecycleState::Unknown,
                "skew={skew_ms}ms"
            );
            assert_eq!(
                res[0].protection,
                Some(ProtectionStatus::Unprotected),
                "skew={skew_ms}ms"
            );
            assert!(
                s.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
                    TEST_INTERNAL_ACC.into()
                ))
                .effective_active,
                "skew={skew_ms}ms: no-op unprotected MUST activate kill switch!"
            );
        }
    }
}

/// P21-02-FIX2 Criterion 2: a pre-existing position in `baseline_position_ids` is NEVER matched
/// regardless of its `create_time` (-10m, -50s, 0s, +1s, +10m).
#[test]
fn fix2_c2_b3_baseline_position_never_matched_any_create_time() {
    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());
    for (idx, skew_secs) in [-600i64, -50, 0, 1, 600].iter().enumerate() {
        let create_ts = (base_time() + chrono::Duration::seconds(*skew_secs))
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let mut st = MockState::new();
        st.positions.push(MockPosition {
            position_id: "7777".into(),
            instrument: "EURUSD".into(),
            side: "buy".into(),
            volume: "0.01".into(),
            sl_price: None,
            create_time: create_ts,
            open: true,
        });
        let server = MockExnessServer::start(st);
        let mut s =
            SqliteMarketStore::open(&dir.path().join(format!("b3-base-{idx}.sqlite"))).unwrap();
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("t1", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("o1", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("t1", "c1", TEST_INTERNAL_ACC),
            "o1",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.begin_order_submission_with_baseline("o1", &["7777".to_string()], "e", &clock)
            .unwrap();
        let res = recover_and_reconcile_orders(&mut s, &server.adapter(), "rec", &clock).unwrap();
        assert_eq!(
            res[0].final_state,
            OrderLifecycleState::Unknown,
            "skew_secs={skew_secs}"
        );
        assert_eq!(
            res[0].reason_code, REASON_RECONCILE_ZERO_MATCHES,
            "skew_secs={skew_secs}"
        );
        assert!(
            !s.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
                TEST_INTERNAL_ACC.into()
            ))
            .effective_active,
            "baseline position must NOT trip kill switch (skew_secs={skew_secs})"
        );
    }
}

// ---------------------------------------------------------------------------
// P21-02-FIX3: close sequence guard (A7), atomic fast-path reject (A8),
// order-opening race safety check, and cross-position isolation
// ---------------------------------------------------------------------------

struct Fix3FakeAdapter {
    snap: std::cell::RefCell<TradingSnapshot>,
    closes: std::cell::RefCell<Vec<Option<Decimal>>>,
    opens: std::cell::RefCell<usize>,
    open_unknown: bool,
    close_unknown: bool,
    on_snapshot: std::cell::RefCell<Option<Box<dyn FnMut()>>>,
}

impl Fix3FakeAdapter {
    fn new(positions: Vec<(&str, &str)>) -> Self {
        Self {
            snap: std::cell::RefCell::new(fix3_snap(positions)),
            closes: std::cell::RefCell::new(Vec::new()),
            opens: std::cell::RefCell::new(0),
            open_unknown: false,
            close_unknown: false,
            on_snapshot: std::cell::RefCell::new(None),
        }
    }
}

fn fix3_snap(ps: Vec<(&str, &str)>) -> TradingSnapshot {
    TradingSnapshot {
        orders: vec![],
        positions: ps
            .into_iter()
            .map(|(id, v)| PositionSnapshot {
                position_id: id.into(),
                direction: Side::Buy,
                instrument: "EURUSD".into(),
                initial_volume: None,
                volume: v.parse().unwrap(),
                open_price: None,
                state: PositionState::Open,
                margin_rate: None,
                create_time: base_time(),
                commission: None,
                swap: None,
                rollover_time: None,
            })
            .collect(),
        account_state: AccountStateSnapshot {
            balance: dec!(10000),
            equity: dec!(10000),
            used_margin: dec!(10),
        },
    }
}

impl ExecutionAdapter for Fix3FakeAdapter {
    fn internal_account_id(&self) -> &str {
        TEST_INTERNAL_ACC
    }
    fn open_position(
        &self,
        _: OpenPositionRequest,
        _: aiges_domain::OrderAuthorizationProof,
        key: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        *self.opens.borrow_mut() += 1;
        if self.open_unknown {
            Ok(aiges_execution::MutationOutcome::Unknown {
                reason: "timeout".into(),
            })
        } else {
            Ok(aiges_execution::MutationOutcome::Accepted {
                operation_id: "op-open-77".into(),
                client_request_id: key.into(),
            })
        }
    }
    fn tighten_stop_loss(
        &self,
        _: &str,
        _: Decimal,
        _: Side,
        _: Decimal,
        _: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        unreachable!()
    }
    fn close_position(
        &self,
        _: &str,
        vol: Option<Decimal>,
        key: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        self.closes.borrow_mut().push(vol);
        if self.close_unknown {
            Ok(aiges_execution::MutationOutcome::Unknown {
                reason: "timeout".into(),
            })
        } else {
            Ok(aiges_execution::MutationOutcome::Accepted {
                operation_id: "op-close-88".into(),
                client_request_id: key.into(),
            })
        }
    }
    fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
        let out = self.snap.borrow().clone();
        if let Some(mut cb) = self.on_snapshot.borrow_mut().take() {
            cb();
        }
        Ok(out)
    }
    fn operation_status(
        &self,
        op_id: &str,
    ) -> Result<aiges_execution::OperationStatus, ExecutionError> {
        Ok(aiges_execution::OperationStatus {
            operation_id: op_id.into(),
            status: aiges_execution::OperationState::Confirmed,
            request_type: None,
            client_request_id: None,
            error_code: None,
            error_message: None,
            description: None,
            created_at: base_time(),
            updated_at: base_time(),
        })
    }
}

fn fix3_close_req(close_id: &str, pos_id: &str, vol: Option<Decimal>) -> PositionCloseRequest {
    PositionCloseRequest {
        close_id: close_id.into(),
        account_id: TEST_INTERNAL_ACC.into(),
        broker_position_id: pos_id.into(),
        requested_volume: vol,
        actor: "owner".into(),
    }
}

/// P21-02-FIX3 Criterion 1 (converted from audit_p2102_b7.rs):
/// When close A completes between B's snapshot and B's gate, B is rejected with
/// `stale_position_snapshot`, sends 0 broker requests, and is NEVER `Closed`.
/// A subsequent manual retry with a new `close_id` uses the fresh `0.50` baseline.
#[test]
fn fix3_c1_b7_stale_snapshot_when_close_completes_before_gate() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("fix3-c1.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(base_time());

    let db_inner = db.clone();
    // Update snapshot only after A completes, inside B's snapshot hook.
    let snap_ref = std::rc::Rc::new(std::cell::RefCell::new(fix3_snap(vec![("p1", "1.00")])));
    let snap_for_cb = snap_ref.clone();
    struct B7HookAdapter {
        snap: std::rc::Rc<std::cell::RefCell<TradingSnapshot>>,
        closes: std::cell::RefCell<Vec<Option<Decimal>>>,
        db: PathBuf,
        once: std::cell::Cell<bool>,
    }
    impl ExecutionAdapter for B7HookAdapter {
        fn internal_account_id(&self) -> &str {
            TEST_INTERNAL_ACC
        }
        fn open_position(
            &self,
            _: OpenPositionRequest,
            _: aiges_domain::OrderAuthorizationProof,
            _: &str,
        ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
            unreachable!()
        }
        fn tighten_stop_loss(
            &self,
            _: &str,
            _: Decimal,
            _: Side,
            _: Decimal,
            _: &str,
        ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
            unreachable!()
        }
        fn close_position(
            &self,
            _: &str,
            v: Option<Decimal>,
            _: &str,
        ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
            self.closes.borrow_mut().push(v);
            Ok(aiges_execution::MutationOutcome::Unknown {
                reason: "timeout".into(),
            })
        }
        fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
            let s = self.snap.borrow().clone();
            if !self.once.replace(true) {
                let mut other = SqliteMarketStore::open(&self.db).unwrap();
                let a_adapter = Fix3FakeAdapter::new(vec![("p1", "1.00")]);
                let out_a = close_manual_position(
                    &mut other,
                    &a_adapter,
                    &fix3_close_req("A", "p1", Some(dec!(0.50))),
                    default_cfg(),
                    &FixedClock::new(base_time()),
                )
                .unwrap();
                assert!(matches!(out_a, PositionCloseOutcome::Closed { .. }));
                assert_eq!(a_adapter.closes.borrow().len(), 1);
                *self.snap.borrow_mut() = fix3_snap(vec![("p1", "0.50")]);
            }
            Ok(s)
        }
        fn operation_status(
            &self,
            op_id: &str,
        ) -> Result<aiges_execution::OperationStatus, ExecutionError> {
            Ok(aiges_execution::OperationStatus {
                operation_id: op_id.into(),
                status: aiges_execution::OperationState::Confirmed,
                request_type: None,
                client_request_id: None,
                error_code: None,
                error_message: None,
                description: None,
                created_at: base_time(),
                updated_at: base_time(),
            })
        }
    }

    let b_adapter = B7HookAdapter {
        snap: snap_for_cb,
        closes: std::cell::RefCell::new(Vec::new()),
        db: db_inner,
        once: std::cell::Cell::new(false),
    };
    let out_b = close_manual_position(
        &mut store,
        &b_adapter,
        &fix3_close_req("B", "p1", Some(dec!(0.50))),
        default_cfg(),
        &clock,
    )
    .unwrap();
    match out_b {
        PositionCloseOutcome::RejectedBeforeSend { reason_code, .. } => {
            assert_eq!(reason_code, REASON_STALE_POSITION_SNAPSHOT);
        }
        other => panic!("expected RejectedBeforeSend(stale_position_snapshot), got {other:?}"),
    }
    assert_eq!(b_adapter.closes.borrow().len(), 0);
    assert_eq!(
        store.current_position_close_state("B").unwrap(),
        Some(PositionCloseState::Rejected)
    );

    // Reconciliation 5 minutes later must keep B Rejected (never Closed).
    let later = FixedClock::new(base_time() + chrono::Duration::minutes(5));
    let rec = recover_and_reconcile_orders(&mut store, &b_adapter, "rec", &later).unwrap();
    assert!(
        rec.is_empty(),
        "expected no reconciliation for Rejected B, got {rec:?}"
    );
    assert_eq!(
        store.current_position_close_state("B").unwrap(),
        Some(PositionCloseState::Rejected)
    );

    // Manual retry with a NEW close_id succeeds using the fresh 0.50 baseline.
    let retry_adapter = Fix3FakeAdapter::new(vec![("p1", "0.50")]);
    let out_retry = close_manual_position(
        &mut store,
        &retry_adapter,
        &fix3_close_req("B-retry", "p1", Some(dec!(0.50))),
        default_cfg(),
        &later,
    )
    .unwrap();
    assert!(matches!(out_retry, PositionCloseOutcome::Closed { .. }));
    assert_eq!(
        store
            .get_position_close_request("B-retry")
            .unwrap()
            .unwrap()
            .baseline_position_volume,
        dec!(0.50)
    );
    assert_eq!(retry_adapter.closes.borrow().len(), 1);
    drop(snap_ref);
}

/// P21-02-FIX3 Criterion 2: when close A starts after B's snapshot and is still in-flight
/// at B's gate, B is rejected with `blocking_close_for_position` (not `stale_position_snapshot`)
/// and sends 0 broker requests.
#[test]
fn fix3_c2_blocking_close_in_flight_after_snapshot_rejects_with_blocking_reason() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("fix3-c2.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(base_time());

    let adapter = Fix3FakeAdapter::new(vec![("p1", "1.00")]);
    let db_cb = db.clone();
    *adapter.on_snapshot.borrow_mut() = Some(Box::new(move || {
        let mut other = SqliteMarketStore::open(&db_cb).unwrap();
        let seq_a = other
            .latest_close_event_seq_for_position(TEST_INTERNAL_ACC, "p1")
            .unwrap();
        let gate_a = other
            .begin_position_close(
                &fix3_close_req("A-inflight", "p1", Some(dec!(0.50))),
                dec!(1.00),
                seq_a,
                &FixedClock::new(base_time()),
            )
            .unwrap();
        assert!(matches!(
            gate_a,
            aiges_storage::PositionCloseGateOutcome::ReadyToSend { .. }
        ));
    }));

    let out_b = close_manual_position(
        &mut store,
        &adapter,
        &fix3_close_req("B", "p1", Some(dec!(0.50))),
        default_cfg(),
        &clock,
    )
    .unwrap();
    match out_b {
        PositionCloseOutcome::RejectedBeforeSend { reason_code, .. } => {
            assert_eq!(reason_code, REASON_BLOCKING_CLOSE_FOR_POSITION);
        }
        other => {
            panic!("expected RejectedBeforeSend(blocking_close_for_position), got {other:?}")
        }
    }
    assert_eq!(adapter.closes.borrow().len(), 0);
}

/// P21-02-FIX3 Criterion 3: when close A finishes BEFORE B's snapshot, B runs with fresh
/// baseline `0.50`; if B's outcome is `Unknown` and broker stays at `0.50`, reconciliation
/// keeps B `Unknown` (`reconcile_close_ambiguous_requires_user`) and NEVER `Closed`.
#[test]
fn fix3_c3_sequential_close_after_a_uses_fresh_baseline_and_unknown_not_closed() {
    for (label, vol_b) in [("full_rem", dec!(0.50)), ("partial_rem", dec!(0.25))] {
        let dir = TempDir::new().unwrap();
        let db = dir.path().join(format!("fix3-c3-{label}.sqlite"));
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let clock = FixedClock::new(base_time());

        let a_adapter = Fix3FakeAdapter::new(vec![("p1", "1.00")]);
        let out_a = close_manual_position(
            &mut store,
            &a_adapter,
            &fix3_close_req("A", "p1", Some(dec!(0.50))),
            default_cfg(),
            &clock,
        )
        .unwrap();
        assert!(matches!(out_a, PositionCloseOutcome::Closed { .. }));

        let mut b_adapter = Fix3FakeAdapter::new(vec![("p1", "0.50")]);
        b_adapter.close_unknown = true;
        let out_b = close_manual_position(
            &mut store,
            &b_adapter,
            &fix3_close_req("B", "p1", Some(vol_b)),
            default_cfg(),
            &clock,
        )
        .unwrap();
        assert!(matches!(out_b, PositionCloseOutcome::Unknown { .. }));
        assert_eq!(
            store
                .get_position_close_request("B")
                .unwrap()
                .unwrap()
                .baseline_position_volume,
            dec!(0.50),
            "{label}"
        );
        assert_eq!(b_adapter.closes.borrow().len(), 1, "{label}");

        let later = FixedClock::new(base_time() + chrono::Duration::minutes(5));
        let rec = recover_and_reconcile_orders(&mut store, &b_adapter, "rec", &later).unwrap();
        assert_eq!(rec.len(), 1, "{label}");
        assert_eq!(
            rec[0].close_state,
            Some(PositionCloseState::Unknown),
            "{label}"
        );
        assert_eq!(
            rec[0].reason_code, REASON_RECONCILE_CLOSE_AMBIGUOUS,
            "{label}"
        );
        assert_eq!(
            store.current_position_close_state("B").unwrap(),
            Some(PositionCloseState::Unknown),
            "{label}"
        );
    }
}

/// P21-02-FIX3 Criterion 4 (`P21-02-A8`): fast-path rejection check runs inside ONE
/// `BEGIN IMMEDIATE` transaction and NEVER leaves an unsent `SUBMITTED` row with baseline 0,
/// whether the blocker was a close OR an order.
#[test]
fn fix3_c4_a8_fast_path_race_never_leaves_unsent_submitted() {
    let clock = FixedClock::new(base_time());

    // 4a: unblocked fast path writes zero rows and returns Ok(None).
    {
        let dir = TempDir::new().unwrap();
        let db = dir.path().join("fix3-c4a.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let res = store
            .record_position_close_rejection_if_blocked(
                &fix3_close_req("B-none", "p1", Some(dec!(0.50))),
                &clock,
            )
            .unwrap();
        assert!(res.is_none());
        assert!(store
            .get_position_close_request("B-none")
            .unwrap()
            .is_none());
        assert!(store
            .current_position_close_state("B-none")
            .unwrap()
            .is_none());
    }

    // 4b: close blocker finishes inside uncommitted BEGIN IMMEDIATE while B enters close.
    {
        let dir = TempDir::new().unwrap();
        let db = dir.path().join("fix3-c4b.sqlite");
        let mut s = SqliteMarketStore::open(&db).unwrap();
        let _ = s
            .begin_position_close(
                &fix3_close_req("A", "p1", Some(dec!(0.50))),
                dec!(1.00),
                0,
                &clock,
            )
            .unwrap();
        let mut sb = SqliteMarketStore::open(&db).unwrap();

        let holder = rusqlite::Connection::open(&db).unwrap();
        holder
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000; BEGIN IMMEDIATE;")
            .unwrap();
        holder
            .execute(
                "INSERT INTO position_close_events
                 (close_id, from_state, to_state, event_kind, operation_id,
                  reason_code, reason_detail, actor, recorded_at)
                 VALUES ('A', 'SUBMITTED', 'CLOSED', 'TRANSITION', 'op-a',
                         'close_confirmed', 'done', 'owner', '2027-01-12T03:00:00Z')",
                [],
            )
            .unwrap();

        let barrier = Arc::new(std::sync::Barrier::new(2));
        let b_bar = barrier.clone();
        let close_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let close_calls_b = close_calls.clone();
        let handle = thread::spawn(move || {
            let adapter = Fix3AtomicCloseAdapter {
                vol: dec!(0.50),
                closes: close_calls_b,
            };
            b_bar.wait();
            close_manual_position(
                &mut sb,
                &adapter,
                &fix3_close_req("B", "p1", Some(dec!(0.50))),
                default_cfg(),
                &FixedClock::new(base_time()),
            )
        });
        barrier.wait();
        thread::sleep(StdDuration::from_millis(80));
        holder.execute_batch("COMMIT;").unwrap();

        let out = handle
            .join()
            .unwrap()
            .expect("must never error with append-only");
        assert_ne!(
            s.current_position_close_state("B").unwrap(),
            Some(PositionCloseState::Submitted)
        );
        match out {
            PositionCloseOutcome::RejectedBeforeSend { reason_code, .. } => {
                assert_eq!(reason_code, REASON_STALE_POSITION_SNAPSHOT);
                assert_eq!(close_calls.load(Ordering::SeqCst), 0);
            }
            PositionCloseOutcome::Closed { .. } => {
                // Allowed only if B entered completely after COMMIT with fresh baseline 0.50.
                assert_eq!(
                    s.get_position_close_request("B")
                        .unwrap()
                        .unwrap()
                        .baseline_position_volume,
                    dec!(0.50)
                );
                assert_eq!(close_calls.load(Ordering::SeqCst), 1);
            }
            other => panic!("unexpected outcome in 4b: {other:?}"),
        }
    }

    // 4c: order blocker finishes inside uncommitted BEGIN IMMEDIATE while B enters close.
    {
        let dir = TempDir::new().unwrap();
        let db = dir.path().join("fix3-c4c.sqlite");
        let mut s = SqliteMarketStore::open(&db).unwrap();
        s.seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("t1", TEST_INTERNAL_ACC, 60), &clock)
            .unwrap();
        s.create_order_request(&make_order_req("o1", TEST_INTERNAL_ACC), &clock)
            .unwrap();
        s.consume_authorization_token_and_authorize_order(
            &make_consume_req("t1", "c1", TEST_INTERNAL_ACC),
            "o1",
            "auth",
            "authorize",
            &clock,
        )
        .unwrap();
        s.begin_order_submission_with_baseline("o1", &[], "e", &clock)
            .unwrap();
        let mut sb = SqliteMarketStore::open(&db).unwrap();

        let holder = rusqlite::Connection::open(&db).unwrap();
        holder
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000; BEGIN IMMEDIATE;")
            .unwrap();
        holder
            .execute(
                "INSERT INTO order_events
                 (order_id, from_state, to_state, event_kind, token_id,
                  reason_code, reason_detail, actor, recorded_at)
                 VALUES ('o1', 'SUBMITTED', 'REJECTED', 'TRANSITION', NULL,
                         'broker_rejected', 'nope', 'owner', '2027-01-12T03:00:00Z')",
                [],
            )
            .unwrap();

        let barrier = Arc::new(std::sync::Barrier::new(2));
        let b_bar = barrier.clone();
        let close_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let close_calls_b = close_calls.clone();
        let handle = thread::spawn(move || {
            let adapter = Fix3AtomicCloseAdapter {
                vol: dec!(1.00),
                closes: close_calls_b,
            };
            b_bar.wait();
            close_manual_position(
                &mut sb,
                &adapter,
                &fix3_close_req("B-ord", "p1", Some(dec!(0.50))),
                default_cfg(),
                &FixedClock::new(base_time()),
            )
        });
        barrier.wait();
        thread::sleep(StdDuration::from_millis(80));
        holder.execute_batch("COMMIT;").unwrap();

        let out = handle
            .join()
            .unwrap()
            .expect("must never error with append-only");
        assert!(
            matches!(out, PositionCloseOutcome::Closed { .. }),
            "{out:?}"
        );
        assert_eq!(
            s.get_position_close_request("B-ord")
                .unwrap()
                .unwrap()
                .baseline_position_volume,
            dec!(1.00)
        );
        assert_eq!(close_calls.load(Ordering::SeqCst), 1);
    }
}

struct Fix3AtomicCloseAdapter {
    vol: Decimal,
    closes: Arc<std::sync::atomic::AtomicUsize>,
}

impl ExecutionAdapter for Fix3AtomicCloseAdapter {
    fn internal_account_id(&self) -> &str {
        TEST_INTERNAL_ACC
    }
    fn open_position(
        &self,
        _: OpenPositionRequest,
        _: aiges_domain::OrderAuthorizationProof,
        _: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        unreachable!()
    }
    fn tighten_stop_loss(
        &self,
        _: &str,
        _: Decimal,
        _: Side,
        _: Decimal,
        _: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        unreachable!()
    }
    fn close_position(
        &self,
        _: &str,
        _: Option<Decimal>,
        key: &str,
    ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
        self.closes.fetch_add(1, Ordering::SeqCst);
        Ok(aiges_execution::MutationOutcome::Accepted {
            operation_id: "op-c4".into(),
            client_request_id: key.into(),
        })
    }
    fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
        Ok(fix3_snap(vec![("p1", &self.vol.to_string())]))
    }
    fn operation_status(
        &self,
        op_id: &str,
    ) -> Result<aiges_execution::OperationStatus, ExecutionError> {
        Ok(aiges_execution::OperationStatus {
            operation_id: op_id.into(),
            status: aiges_execution::OperationState::Confirmed,
            request_type: None,
            client_request_id: None,
            error_code: None,
            error_message: None,
            description: None,
            created_at: base_time(),
            updated_at: base_time(),
        })
    }
}

/// P21-02-FIX3 Criterion 5 (`FR-BOT-29` c): closing a DIFFERENT position on the same account
/// between B's snapshot and gate must NOT invalidate B's sequence check.
#[test]
fn fix3_c5_other_position_close_does_not_invalidate_sequence() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("fix3-c5.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(base_time());

    let adapter = Fix3FakeAdapter::new(vec![("p1", "1.00"), ("p2", "1.00")]);
    let db_cb = db.clone();
    *adapter.on_snapshot.borrow_mut() = Some(Box::new(move || {
        let mut other = SqliteMarketStore::open(&db_cb).unwrap();
        let c_adapter = Fix3FakeAdapter::new(vec![("p1", "1.00"), ("p2", "1.00")]);
        let out_c = close_manual_position(
            &mut other,
            &c_adapter,
            &fix3_close_req("C-p2", "p2", Some(dec!(0.50))),
            default_cfg(),
            &FixedClock::new(base_time()),
        )
        .unwrap();
        assert!(matches!(out_c, PositionCloseOutcome::Closed { .. }));
    }));

    let out_b = close_manual_position(
        &mut store,
        &adapter,
        &fix3_close_req("B-p1", "p1", Some(dec!(0.50))),
        default_cfg(),
        &clock,
    )
    .unwrap();
    assert!(
        matches!(out_b, PositionCloseOutcome::Closed { .. }),
        "{out_b:?}"
    );
    assert_eq!(adapter.closes.borrow().len(), 1);
}

/// P21-02-FIX3 Prompt item 4: verifies order-opening `baseline_position_ids` is safe when
/// another AIGES order fills between B's snapshot and B's gate, because reconciliation always
/// excludes `claimed_broker_position_ids_excluding_order(&order_id)`.
#[test]
fn fix3_c6_open_order_safe_when_other_aiges_order_fills_between_snapshot_and_gate() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("fix3-c6.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(base_time());

    store
        .seed_ready_entry_safety_for_test(TEST_INTERNAL_ACC, &clock)
        .unwrap();
    store
        .create_order_request(&make_order_req("o-a", TEST_INTERNAL_ACC), &clock)
        .unwrap();
    let token_b = store
        .issue_authorization_token(&make_issue_req("t-b", TEST_INTERNAL_ACC, 60), &clock)
        .unwrap();
    store
        .create_order_request(&make_order_req("o-b", TEST_INTERNAL_ACC), &clock)
        .unwrap();

    let mut st_a = MockState::new();
    st_a.positions.clear();
    let server_a = MockExnessServer::start(st_a);
    let url_a = server_a.base_url.clone();
    let cert_a = server_a.cert_pem.clone();
    let db_cb = db.clone();

    struct OpenOrderRaceAdapter {
        url_a: String,
        cert_a: Vec<u8>,
        db: PathBuf,
        a_filled_pos: Arc<Mutex<Option<String>>>,
        once: std::cell::Cell<bool>,
    }
    impl ExecutionAdapter for OpenOrderRaceAdapter {
        fn internal_account_id(&self) -> &str {
            TEST_INTERNAL_ACC
        }
        fn open_position(
            &self,
            _: OpenPositionRequest,
            _: aiges_domain::OrderAuthorizationProof,
            _: &str,
        ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
            // Broker never executed order B.
            Ok(aiges_execution::MutationOutcome::Unknown {
                reason: "timeout".into(),
            })
        }
        fn tighten_stop_loss(
            &self,
            _: &str,
            _: Decimal,
            _: Side,
            _: Decimal,
            _: &str,
        ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
            unreachable!()
        }
        fn close_position(
            &self,
            _: &str,
            _: Option<Decimal>,
            _: &str,
        ) -> Result<aiges_execution::MutationOutcome, ExecutionError> {
            unreachable!()
        }
        fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
            if !self.once.replace(true) {
                // Before B's gate, snapshot is empty, then order A submits and fills `pos-a`.
                let adapter_a = ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
                    TEST_INTERNAL_ACC,
                    test_creds(&self.url_a),
                    &self.cert_a,
                    StdDuration::from_secs(5),
                )
                .unwrap();
                let mut s_a = SqliteMarketStore::open(&self.db).unwrap();
                let token_a = s_a
                    .issue_authorization_token(
                        &make_issue_req("t-a", TEST_INTERNAL_ACC, 60),
                        &FixedClock::new(base_time()),
                    )
                    .unwrap();
                let out_a = submit_manual_order(
                    &mut s_a,
                    &adapter_a,
                    "o-a",
                    token_a,
                    "c-a",
                    make_open_req(),
                    default_cfg(),
                    "owner",
                    &FixedClock::new(base_time()),
                )
                .unwrap();
                match out_a {
                    OrderSubmissionOutcome::Filled {
                        broker_position_id,
                        protection: ProtectionStatus::Protected,
                        ..
                    } => {
                        *self.a_filled_pos.lock().unwrap() = Some(broker_position_id);
                    }
                    other => panic!("expected order A Filled(Protected), got {other:?}"),
                }
                return Ok(empty_snapshot_with(Vec::new()));
            }
            // During reconciliation, only order A's filled position exists.
            let adapter_a = ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
                TEST_INTERNAL_ACC,
                test_creds(&self.url_a),
                &self.cert_a,
                StdDuration::from_secs(5),
            )
            .unwrap();
            adapter_a.snapshot()
        }
        fn operation_status(
            &self,
            _: &str,
        ) -> Result<aiges_execution::OperationStatus, ExecutionError> {
            unreachable!()
        }
    }

    let a_filled_pos = Arc::new(Mutex::new(None));
    let b_adapter = OpenOrderRaceAdapter {
        url_a,
        cert_a,
        db: db_cb,
        a_filled_pos: a_filled_pos.clone(),
        once: std::cell::Cell::new(false),
    };
    let out_b = submit_manual_order(
        &mut store,
        &b_adapter,
        "o-b",
        token_b,
        "c-b",
        make_open_req(),
        default_cfg(),
        "owner",
        &clock,
    )
    .unwrap();
    assert!(matches!(out_b, OrderSubmissionOutcome::Unknown { .. }));
    assert!(a_filled_pos.lock().unwrap().is_some());

    let rec = recover_and_reconcile_orders(&mut store, &b_adapter, "rec", &clock).unwrap();
    let entry_b = rec.iter().find(|e| e.order_id == "o-b").unwrap();
    assert_eq!(entry_b.final_state, OrderLifecycleState::Unknown);
    assert_eq!(entry_b.reason_code, REASON_RECONCILE_ZERO_MATCHES);
    assert_eq!(
        store.current_order_state("o-b").unwrap(),
        Some(OrderLifecycleState::Unknown)
    );
}
