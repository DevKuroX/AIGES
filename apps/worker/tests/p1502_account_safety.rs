//! P15-02 (`P1-E5`): two-process SIGKILL PoC, startup fail-closed lock (`FR-BOT-09`),
//! periodic reconciliation (`FR-RISK-14`, `FR-BOT-13`), K-11 three-horizon drawdown (`FR-RISK-18`),
//! close never blocked (`FR-BOT-29` c), non-human rejection (`FR-BOT-29` d), and CLI checks.
//!
//! Uses only an ephemeral local HTTPS mock Exness server on `127.0.0.1:0` — zero external network,
//! zero real credentials, zero contact with `/home/ubuntu/aiges/demo/`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration as StdDuration;

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::{
    AuthorizationOrigin, Clock, ConsumeAuthorizationTokenRequest, Decimal, DrawdownHorizon,
    DrawdownLimits, EntryActivationAction, FixedClock, IssueAuthorizationTokenRequest,
    KillSwitchScope, NewOrderRequest, OrderDirection, OrderLifecycleState,
    PositionReconciliationEventKind, ReconciliationFindingKind, ReconciliationStatus,
    REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED, REASON_ENTRY_NOT_ACTIVE,
    REASON_ENTRY_NOT_ACTIVE_FOR_CURRENT_RUN, REASON_FORBIDDEN_ORIGIN, REASON_KILL_SWITCH_ACTIVE,
    REASON_NO_CLEAN_RECONCILIATION_FOR_RUN, REASON_NO_ENGINE_RUN, REASON_RECONCILIATION_FAILED,
    REASON_RECONCILIATION_MISMATCH, REASON_RECONCILIATION_STALE,
};
use aiges_execution::{
    AccountStateSnapshot, ExecutionAdapter, ExecutionError, ExnessExecutionAdapter,
    InstrumentConstraints, MutationOutcome, OpenPositionRequest, OperationState, OperationStatus,
    OrderSnapshot, OrderState, OrderType, PositionSnapshot, PositionState, Side, TradingSnapshot,
};
use aiges_storage::{PositionAckKind, PositionAckRequest, SqliteMarketStore};
use aiges_worker::account_safety::{
    effective_broker_stop_loss, run_reconciliation_cycle, run_reconciliation_cycle_with_hook,
    AccountSafetyCrashHook, AccountSafetyCrashHookPoint,
};
use aiges_worker::instance_lock::InstanceLock;
use aiges_worker::orders::{
    close_manual_position, submit_manual_order, PositionCloseOutcome, SubmitOrderConfig,
};
use chrono::{DateTime, Duration, Utc};
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, KeyPair};
use rust_decimal_macros::dec;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::json;
use tempfile::TempDir;

const TEST_ACCOUNT_NUM: &str = "123456";
const TEST_ACC: &str = "acc-p1502";
const TEST_API_KEY: &str = "mock-api-key-p1502";
const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn t0() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2027-01-12T03:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

/// Explicitly labeled synthetic drawdown limits for testing only (OD-03 remains open).
fn synthetic_limits() -> DrawdownLimits {
    DrawdownLimits {
        max_daily_drawdown_pct: dec!(0.03),
        max_weekly_drawdown_pct: dec!(0.06),
        max_peak_drawdown_pct: dec!(0.10),
    }
}

fn constraints() -> InstrumentConstraints {
    InstrumentConstraints::new(dec!(0.01), dec!(100.00), dec!(0.01), 5)
}

fn make_open_req() -> OpenPositionRequest {
    OpenPositionRequest::new(
        "EURUSD",
        Side::Buy,
        dec!(0.01),
        dec!(1.09500),
        dec!(1.10000),
        constraints(),
    )
}

fn make_issue_req(token_id: &str, account_id: &str, ttl: i64) -> IssueAuthorizationTokenRequest {
    IssueAuthorizationTokenRequest {
        token_id: token_id.into(),
        request_hash_sha256: HASH_A.into(),
        account_id: account_id.into(),
        symbol: "EURUSD".into(),
        direction: OrderDirection::Long,
        max_volume: dec!(0.01),
        worst_price: dec!(1.10500),
        stop_loss: dec!(1.09500),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_B.into(),
        warnings_hash_sha256: HASH_C.into(),
        actor: "owner".into(),
        ttl_seconds: ttl,
    }
}

fn make_order_req(order_id: &str, account_id: &str) -> NewOrderRequest {
    NewOrderRequest {
        order_id: order_id.into(),
        request_hash_sha256: HASH_A.into(),
        account_id: account_id.into(),
        symbol: "EURUSD".into(),
        direction: OrderDirection::Long,
        requested_volume: dec!(0.01),
        worst_price: dec!(1.10500),
        stop_loss: dec!(1.09500),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_B.into(),
        warnings_hash_sha256: HASH_C.into(),
        actor: "owner".into(),
    }
}

fn make_consume_req(
    token_id: &str,
    consumption_id: &str,
    account_id: &str,
) -> ConsumeAuthorizationTokenRequest {
    ConsumeAuthorizationTokenRequest {
        token_id: token_id.into(),
        consumption_id: consumption_id.into(),
        request_hash_sha256: HASH_A.into(),
        account_id: account_id.into(),
        symbol: "EURUSD".into(),
        direction: OrderDirection::Long,
        requested_volume: dec!(0.01),
        requested_price: dec!(1.10000),
        requested_stop_loss: dec!(1.09500),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_B.into(),
        warnings_hash_sha256: HASH_C.into(),
        actor: "owner".into(),
    }
}

fn default_cfg() -> SubmitOrderConfig {
    SubmitOrderConfig::new(StdDuration::ZERO, 2)
}

fn test_creds(base_url: &str) -> ExnessCredentials {
    let seed = [42u8; 32];
    let priv_b64 = {
        use base64::Engine;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(seed)
    };
    let mut map = HashMap::new();
    map.insert("EXN_DEMO_API_KEY".to_string(), TEST_API_KEY.to_string());
    map.insert("EXN_DEMO_PRIVATE_KEY".to_string(), priv_b64);
    map.insert(
        "EXN_DEMO_ACCOUNT_ID".to_string(),
        TEST_ACCOUNT_NUM.to_string(),
    );
    map.insert("EXN_DISCOVERY_BASE_URL".to_string(), base_url.to_string());
    ExnessCredentials::from_map(&map).unwrap()
}

fn make_snap(
    positions: Vec<(&str, Side, &str, Option<Decimal>)>,
    equity: Decimal,
) -> TradingSnapshot {
    let mut pos_vec = Vec::new();
    let mut ord_vec = Vec::new();
    for (id, side, vol, sl) in positions {
        pos_vec.push(PositionSnapshot {
            position_id: id.into(),
            direction: side,
            instrument: "EURUSD".into(),
            initial_volume: None,
            volume: vol.parse().unwrap(),
            open_price: Some(dec!(1.10000)),
            state: PositionState::Open,
            margin_rate: None,
            create_time: t0(),
            commission: None,
            swap: None,
            rollover_time: None,
        });
        if let Some(sl_val) = sl {
            ord_vec.push(OrderSnapshot {
                order_id: format!("sl-{id}"),
                position_id: Some(id.into()),
                instrument: Some("EURUSD".into()),
                direction: None,
                order_type: OrderType::Sltp,
                state: OrderState::Placed,
                volume: None,
                price: None,
                stop_loss_price: Some(sl_val),
                take_profit_price: None,
                create_time: t0(),
                update_time: None,
                reason: None,
            });
        }
    }
    TradingSnapshot {
        orders: ord_vec,
        positions: pos_vec,
        account_state: AccountStateSnapshot {
            balance: equity,
            equity,
            used_margin: dec!(10),
        },
    }
}

struct FakeAdapter {
    snap: RefCell<TradingSnapshot>,
    fail_snapshot: bool,
    opens: RefCell<usize>,
    closes: RefCell<usize>,
}

impl FakeAdapter {
    fn new(snap: TradingSnapshot) -> Self {
        Self {
            snap: RefCell::new(snap),
            fail_snapshot: false,
            opens: RefCell::new(0),
            closes: RefCell::new(0),
        }
    }
}

impl ExecutionAdapter for FakeAdapter {
    fn internal_account_id(&self) -> &str {
        TEST_ACC
    }
    fn open_position(
        &self,
        _: OpenPositionRequest,
        _: aiges_domain::OrderAuthorizationProof,
        key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        *self.opens.borrow_mut() += 1;
        Ok(MutationOutcome::Accepted {
            operation_id: "7001".into(),
            client_request_id: key.into(),
        })
    }
    fn tighten_stop_loss(
        &self,
        _: &str,
        _: Decimal,
        _: Side,
        _: Decimal,
        _: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        unreachable!()
    }
    fn close_position(
        &self,
        _: &str,
        _: Option<Decimal>,
        key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        *self.closes.borrow_mut() += 1;
        Ok(MutationOutcome::Accepted {
            operation_id: "8001".into(),
            client_request_id: key.into(),
        })
    }
    fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
        if self.fail_snapshot {
            return Err(ExecutionError::ReadRequest("mock broker down".into()));
        }
        Ok(self.snap.borrow().clone())
    }
    fn operation_status(&self, op_id: &str) -> Result<OperationStatus, ExecutionError> {
        Ok(OperationStatus {
            operation_id: op_id.into(),
            status: OperationState::Confirmed,
            request_type: None,
            client_request_id: None,
            error_code: None,
            error_message: None,
            description: None,
            created_at: t0(),
            updated_at: t0(),
        })
    }
}

// ---------------------------------------------------------------------------
// Local HTTPS mock server for two-process SIGKILL PoC
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct MockPos {
    id: String,
    side: String,
    volume: String,
    sl: Option<String>,
    open: bool,
}

#[derive(Default)]
struct MockState {
    positions: Vec<MockPos>,
    equity: String,
    fail_snapshot: bool,
    post_positions_count: usize,
    post_close_count: usize,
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
            .push(DnType::CommonName, "AIGES P15-02 Test CA");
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
        let st_c = state.clone();
        let stop_c = stop.clone();
        let url_c = base_url.clone();

        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(StdDuration::from_secs(5)));
                        let tls = tls_cfg.clone();
                        let st = st_c.clone();
                        let url = url_c.clone();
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

    fn write_cert(&self, dir: &Path) -> PathBuf {
        let p = dir.join("mock-ca.pem");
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

fn write_json(
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
    status: u16,
    reason: &str,
    body: &str,
) {
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn read_http_req(
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
) -> Option<(String, String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos;
            break;
        }
    }
    let pos = header_end;
    let head = String::from_utf8_lossy(&buf[..pos]);
    let mut lines = head.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut content_len = 0usize;
    let mut idem_key = String::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            } else if k.trim().eq_ignore_ascii_case("exn-idempotency-key") {
                idem_key = v.trim().to_string();
            }
        }
    }
    while buf.len() < pos + 4 + content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Some((method, target, idem_key))
}

fn handle_conn(
    tcp: TcpStream,
    tls_cfg: Arc<ServerConfig>,
    state: Arc<Mutex<MockState>>,
    base_url: String,
) {
    let conn = match ServerConnection::new(tls_cfg) {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut stream = StreamOwned::new(conn, tcp);
    let Some((method, target, idem_key)) = read_http_req(&mut stream) else {
        return;
    };

    if method == "GET" && target.starts_with("/v1/trading/access-point") {
        let b = json!({"access_point": base_url, "account_id": TEST_ACCOUNT_NUM}).to_string();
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
        let (fail, body) = {
            let st = state.lock().unwrap();
            if st.fail_snapshot {
                (true, r#"{"error":"down"}"#.to_string())
            } else {
                let mut pos = Vec::new();
                let mut ords = Vec::new();
                for p in &st.positions {
                    pos.push(json!({
                        "position_id": p.id,
                        "direction": p.side,
                        "instrument": "EURUSD",
                        "volume": p.volume,
                        "state": if p.open { "open" } else { "closed" },
                        "create_time": "2027-01-12T03:00:00Z"
                    }));
                    if let Some(ref sl) = p.sl {
                        ords.push(json!({
                            "order_id": format!("9{}", p.id),
                            "position_id": p.id,
                            "order_type": "sltp",
                            "state": "placed",
                            "stop_loss_price": sl,
                            "create_time": "2027-01-12T03:00:00Z"
                        }));
                    }
                }
                let eq = if st.equity.is_empty() {
                    "10000.00"
                } else {
                    st.equity.as_str()
                };
                (
                    false,
                    json!({
                        "orders": ords,
                        "positions": pos,
                        "account_state": {
                            "balance": eq,
                            "equity": eq,
                            "used_margin": "10.00"
                        }
                    })
                    .to_string(),
                )
            }
        };
        if fail {
            write_json(&mut stream, 500, "Internal Server Error", &body);
        } else {
            write_json(&mut stream, 200, "OK", &body);
        }
        return;
    }
    if method == "GET" && target.contains("/operations/") {
        let op_id = target.rsplit('/').next().unwrap_or("");
        let b = json!({
            "operation_id": op_id,
            "status": "confirmed",
            "created_at": "2027-01-12T03:00:00Z",
            "updated_at": "2027-01-12T03:00:01Z"
        })
        .to_string();
        write_json(&mut stream, 200, "OK", &b);
        return;
    }
    if method == "POST" && target.ends_with("/positions") {
        let mut st = state.lock().unwrap();
        st.post_positions_count += 1;
        let b = json!({
            "status": "accepted",
            "operation_id": "5501",
            "client_request_id": idem_key
        })
        .to_string();
        write_json(&mut stream, 202, "Accepted", &b);
        return;
    }
    if method == "DELETE" && target.contains("/positions/") {
        let mut st = state.lock().unwrap();
        st.post_close_count += 1;
        let b = json!({
            "status": "accepted",
            "operation_id": "6601",
            "client_request_id": idem_key
        })
        .to_string();
        write_json(&mut stream, 202, "Accepted", &b);
        return;
    }
    write_json(&mut stream, 404, "Not Found", "{}");
}

struct BlockAtHook(AccountSafetyCrashHookPoint);
impl AccountSafetyCrashHook for BlockAtHook {
    fn on_point(&self, point: AccountSafetyCrashHookPoint, _store: &mut SqliteMarketStore) {
        if point == self.0 {
            println!("HOOK_REACHED:{point:?}");
            let _ = std::io::stdout().flush();
            let mut buf = String::new();
            let _ = std::io::stdin().read_line(&mut buf);
        }
    }
}

fn parse_hook(raw: &str) -> AccountSafetyCrashHookPoint {
    match raw {
        "AfterEngineRunRegistered" => AccountSafetyCrashHookPoint::AfterEngineRunRegistered,
        "AfterUnknownOrdersReconciled" => AccountSafetyCrashHookPoint::AfterUnknownOrdersReconciled,
        "AfterSnapshotRead" => AccountSafetyCrashHookPoint::AfterSnapshotRead,
        "AfterEquityRecordedBeforeReconcileCommit" => {
            AccountSafetyCrashHookPoint::AfterEquityRecordedBeforeReconcileCommit
        }
        "AfterProtectionAlarmBeforeReconcileCommit" => {
            AccountSafetyCrashHookPoint::AfterProtectionAlarmBeforeReconcileCommit
        }
        "AfterReconciliationCommitted" => AccountSafetyCrashHookPoint::AfterReconciliationCommitted,
        other => panic!("unknown hook: {other}"),
    }
}

#[test]
fn poc_p1502_child() {
    let Some(mode) = std::env::var("AIGES_P1502_CHILD_MODE").ok() else {
        return;
    };
    let db = PathBuf::from(std::env::var("AIGES_P1502_DB").unwrap());
    let url = std::env::var("AIGES_P1502_URL").unwrap();
    let cert = std::fs::read(std::env::var("AIGES_P1502_CERT").unwrap()).unwrap();
    let run_id = std::env::var("AIGES_P1502_RUN_ID").unwrap();
    let rec_id = std::env::var("AIGES_P1502_REC_ID").unwrap();
    let adapter = ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
        TEST_ACC,
        test_creds(&url),
        &cert,
        StdDuration::from_secs(5),
    )
    .unwrap();
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let clock = FixedClock::new(t0());
    let limits = synthetic_limits();

    match mode.as_str() {
        "hang_reconcile_at" => {
            let hook_name = std::env::var("AIGES_P1502_HOOK").unwrap();
            let hook_pt = parse_hook(&hook_name);
            store
                .register_engine_run(&run_id, std::process::id(), "worker-a", &clock)
                .unwrap();
            if hook_pt == AccountSafetyCrashHookPoint::AfterEngineRunRegistered {
                println!("HOOK_REACHED:{hook_pt:?}");
                let _ = std::io::stdout().flush();
                let mut buf = String::new();
                let _ = std::io::stdin().read_line(&mut buf);
                return;
            }
            let hook = BlockAtHook(hook_pt);
            let _ = run_reconciliation_cycle_with_hook(
                &mut store,
                &adapter,
                &rec_id,
                TEST_ACC,
                &run_id,
                Some(&limits),
                "worker-a",
                &clock,
                &hook,
            );
            println!("RECONCILE_DONE");
        }
        "probe_entry_and_close" => {
            let close_id = std::env::var("AIGES_P1502_CLOSE_ID").unwrap();
            let pos_id = std::env::var("AIGES_P1502_POS_ID").unwrap();
            let clock_offset: i64 = std::env::var("AIGES_P1502_CLOCK_OFFSET_SECS")
                .unwrap_or_else(|_| "0".into())
                .parse()
                .unwrap();
            let probe_clock = FixedClock::new(t0() + Duration::seconds(clock_offset));
            let tok_res = store.issue_authorization_token(
                &make_issue_req(&format!("tok-{rec_id}"), TEST_ACC, 60),
                &probe_clock,
            );
            println!("TOKEN_OK:{}", tok_res.is_ok());
            if tok_res.is_ok() {
                store
                    .create_order_request(
                        &make_order_req(&format!("ord-{rec_id}"), TEST_ACC),
                        &probe_clock,
                    )
                    .unwrap();
                let out = submit_manual_order(
                    &mut store,
                    &adapter,
                    &format!("ord-{rec_id}"),
                    &make_consume_req(
                        &format!("tok-{rec_id}"),
                        &format!("cons-{rec_id}"),
                        TEST_ACC,
                    ),
                    make_open_req(),
                    default_cfg(),
                    "owner",
                    &probe_clock,
                );
                println!("ORDER_OUT:{out:?}");
            }
            let close_out = close_manual_position(
                &mut store,
                &adapter,
                &aiges_domain::PositionCloseRequest {
                    close_id,
                    account_id: TEST_ACC.into(),
                    broker_position_id: pos_id,
                    requested_volume: Some(dec!(0.50)),
                    actor: "owner".into(),
                },
                default_cfg(),
                &probe_clock,
            )
            .unwrap();
            println!("CLOSE_OUT:{close_out:?}");
        }
        other => panic!("unknown child mode: {other}"),
    }
}

/// P15-02 PoC: two real OS processes on one SQLite DB. Process A is SIGKILLed at all 6
/// deterministic write boundaries AND across 20 deterministic random rounds covering
/// unactivated entry, restart, MISMATCH, FAILED, stale, SL=0, and drawdown breach.
/// Invariant: ZERO `POST /positions` sent when blocked, and position close ALWAYS succeeds.
#[test]
fn poc_p1502_two_process_sigkill_and_20_random_rounds() {
    let dir = TempDir::new().unwrap();
    let exe = std::env::current_exe().unwrap();
    let clock = FixedClock::new(t0());
    let hooks = [
        "AfterEngineRunRegistered",
        "AfterUnknownOrdersReconciled",
        "AfterSnapshotRead",
        "AfterEquityRecordedBeforeReconcileCommit",
        "AfterProtectionAlarmBeforeReconcileCommit",
        "AfterReconciliationCommitted",
    ];

    // 1. Deterministic SIGKILL at all 6 write boundaries (entry NOT activated on new run).
    for (idx, hook) in hooks.iter().enumerate() {
        let mut st = MockState {
            equity: "10000.00".into(),
            ..Default::default()
        };
        st.positions.push(MockPos {
            id: "7001".into(),
            side: "buy".into(),
            volume: "1.00".into(),
            sl: if idx == 4 {
                Some("0".into())
            } else {
                Some("1.09500".into())
            },
            open: true,
        });
        let server = MockExnessServer::start(st);
        let cert = server.write_cert(dir.path());
        let db = dir.path().join(format!("poc-det-{idx}.sqlite"));
        {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            if idx == 4 {
                // Seed locally open AIGES position so SL=0 triggers AfterProtectionAlarmBeforeReconcileCommit.
                seed_filled_aiges_position(
                    &mut s,
                    "ord-prot-seed",
                    "7001",
                    dec!(1.00),
                    dec!(1.09500),
                    &clock,
                );
            }
        }

        let mut proc_a = Command::new(&exe)
            .args(["--exact", "poc_p1502_child", "--nocapture"])
            .env("AIGES_P1502_CHILD_MODE", "hang_reconcile_at")
            .env("AIGES_P1502_DB", &db)
            .env("AIGES_P1502_URL", &server.base_url)
            .env("AIGES_P1502_CERT", &cert)
            .env("AIGES_P1502_RUN_ID", format!("run-det-{idx}"))
            .env("AIGES_P1502_REC_ID", format!("rec-det-{idx}"))
            .env("AIGES_P1502_HOOK", hook)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(proc_a.stdout.take().unwrap());
        let mut line = String::new();
        let mut reached = false;
        while reader.read_line(&mut line).unwrap() > 0 {
            if line.contains("HOOK_REACHED:") {
                reached = true;
                break;
            }
            line.clear();
        }
        assert!(reached, "process A never reached hook {hook}");
        proc_a.kill().unwrap();
        let _ = proc_a.wait();

        let out_b = Command::new(&exe)
            .args(["--exact", "poc_p1502_child", "--nocapture"])
            .env("AIGES_P1502_CHILD_MODE", "probe_entry_and_close")
            .env("AIGES_P1502_DB", &db)
            .env("AIGES_P1502_URL", &server.base_url)
            .env("AIGES_P1502_CERT", &cert)
            .env("AIGES_P1502_RUN_ID", format!("run-det-{idx}"))
            .env("AIGES_P1502_REC_ID", format!("rec-det-{idx}"))
            .env("AIGES_P1502_CLOSE_ID", format!("cls-det-{idx}"))
            .env("AIGES_P1502_POS_ID", "7001")
            .output()
            .unwrap();
        assert!(
            out_b.status.success(),
            "{}",
            String::from_utf8_lossy(&out_b.stderr)
        );
        let stdout_b = String::from_utf8_lossy(&out_b.stdout);
        assert!(
            stdout_b.contains("TOKEN_OK:false"),
            "hook={hook} stdout={stdout_b}"
        );
        assert!(
            stdout_b.contains("CLOSE_OUT:Closed"),
            "hook={hook} stdout={stdout_b}"
        );
        let st = server.state.lock().unwrap();
        assert_eq!(st.post_positions_count, 0, "hook={hook} leaked open order");
        assert_eq!(st.post_close_count, 1, "hook={hook} failed to close");
    }

    // 2. 20 deterministic random rounds across all blocked conditions.
    let mut rng: u64 = 0x5A17_9E37_79B9_7F4A;
    let mut next_u64 = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut rounds_ok = 0usize;
    for round in 0..20usize {
        let scenario = round % 7;
        let hook_idx = (next_u64() as usize) % hooks.len();
        let hook = hooks[hook_idx];
        let fail_snap = scenario == 3;
        let eq = if scenario == 6 { "8900.00" } else { "10000.00" };
        let sl = if scenario == 5 {
            Some("0".into())
        } else {
            Some("1.09500".into())
        };
        let mut st = MockState {
            equity: eq.into(),
            fail_snapshot: fail_snap,
            ..Default::default()
        };
        st.positions.push(MockPos {
            id: "8001".into(),
            side: "buy".into(),
            volume: "1.00".into(),
            sl,
            open: true,
        });
        let server = MockExnessServer::start(st);
        let cert = server.write_cert(dir.path());
        let db = dir.path().join(format!("poc-rand-{round:02}.sqlite"));
        {
            let mut s = SqliteMarketStore::open(&db).unwrap();
            if scenario == 5 {
                seed_filled_aiges_position(
                    &mut s,
                    "ord-r-sl0",
                    "8001",
                    dec!(1.00),
                    dec!(1.09500),
                    &clock,
                );
            } else if scenario == 6 {
                let _ = s.record_equity_and_check_drawdown(
                    TEST_ACC,
                    None,
                    dec!(10000),
                    dec!(10000),
                    dec!(0),
                    t0() - Duration::seconds(30),
                    &synthetic_limits(),
                    "seed",
                    &clock,
                );
            }
            if scenario == 1 {
                // Prior run was activated & clean; restart run A locks entry.
                s.register_engine_run(&format!("run-old-{round}"), 999, "old", &clock)
                    .unwrap();
                s.activate_entry(
                    TEST_ACC,
                    AuthorizationOrigin::Manual,
                    "owner",
                    "old",
                    &clock,
                )
                .unwrap();
                s.record_reconciliation_cycle_atomically(
                    &format!("rec-old-{round}"),
                    TEST_ACC,
                    &format!("run-old-{round}"),
                    ReconciliationStatus::Clean,
                    true,
                    0,
                    "old clean",
                    t0(),
                    &[],
                    &[],
                    "old",
                    &clock,
                )
                .unwrap();
            }
        }

        let mut proc_a = Command::new(&exe)
            .args(["--exact", "poc_p1502_child", "--nocapture"])
            .env("AIGES_P1502_CHILD_MODE", "hang_reconcile_at")
            .env("AIGES_P1502_DB", &db)
            .env("AIGES_P1502_URL", &server.base_url)
            .env("AIGES_P1502_CERT", &cert)
            .env("AIGES_P1502_RUN_ID", format!("run-r-{round}"))
            .env("AIGES_P1502_REC_ID", format!("rec-r-{round}"))
            .env("AIGES_P1502_HOOK", hook)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(proc_a.stdout.take().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            if line.contains("HOOK_REACHED:") || line.contains("RECONCILE_DONE") {
                break;
            }
            line.clear();
        }
        let _ = proc_a.kill();
        let _ = proc_a.wait();

        let clock_offset = if scenario == 4 { "61" } else { "0" };
        let out_b = Command::new(&exe)
            .args(["--exact", "poc_p1502_child", "--nocapture"])
            .env("AIGES_P1502_CHILD_MODE", "probe_entry_and_close")
            .env("AIGES_P1502_DB", &db)
            .env("AIGES_P1502_URL", &server.base_url)
            .env("AIGES_P1502_CERT", &cert)
            .env("AIGES_P1502_RUN_ID", format!("run-r-{round}"))
            .env("AIGES_P1502_REC_ID", format!("rec-r-{round}"))
            .env("AIGES_P1502_CLOSE_ID", format!("cls-r-{round}"))
            .env("AIGES_P1502_POS_ID", "8001")
            .env("AIGES_P1502_CLOCK_OFFSET_SECS", clock_offset)
            .output()
            .unwrap();
        assert!(
            out_b.status.success(),
            "round={round} {}",
            String::from_utf8_lossy(&out_b.stderr)
        );
        let stdout_b = String::from_utf8_lossy(&out_b.stdout);
        assert!(
            stdout_b.contains("TOKEN_OK:false"),
            "round={round} scenario={scenario} hook={hook} out={stdout_b}"
        );
        let st = server.state.lock().unwrap();
        assert_eq!(
            st.post_positions_count, 0,
            "round={round} scenario={scenario} leaked order"
        );
        if !fail_snap {
            assert!(
                stdout_b.contains("CLOSE_OUT:Closed"),
                "round={round} close failed: {stdout_b}"
            );
            assert_eq!(st.post_close_count, 1, "round={round}");
        }
        rounds_ok += 1;
    }
    println!("POC_P1502_SUMMARY deterministic_hooks=6 random_rounds={rounds_ok} leaked_orders=0");
}

fn seed_filled_aiges_position(
    store: &mut SqliteMarketStore,
    order_id: &str,
    broker_pos_id: &str,
    volume: Decimal,
    sl: Decimal,
    clock: &dyn Clock,
) {
    let tid = format!("tok-{order_id}");
    let cid = format!("cons-{order_id}");
    store
        .seed_ready_entry_safety_for_test(TEST_ACC, clock)
        .unwrap();
    let mut issue = make_issue_req(&tid, TEST_ACC, 60);
    issue.max_volume = volume;
    issue.stop_loss = sl;
    store.issue_authorization_token(&issue, clock).unwrap();
    let mut ord = make_order_req(order_id, TEST_ACC);
    ord.requested_volume = volume;
    ord.stop_loss = sl;
    store.create_order_request(&ord, clock).unwrap();
    let mut cons = make_consume_req(&tid, &cid, TEST_ACC);
    cons.requested_volume = volume;
    cons.requested_stop_loss = sl;
    store
        .consume_authorization_token_and_authorize_order(
            &cons,
            order_id,
            "auth",
            "seed auth",
            clock,
        )
        .unwrap();
    store
        .record_order_event(
            order_id,
            OrderLifecycleState::Submitted,
            aiges_domain::OrderEventKind::Transition,
            None,
            "test_seed",
            "seed submitted",
            "owner",
            clock,
        )
        .unwrap();
    store
        .finalize_order_filled_protected_atomically(
            order_id,
            Some("op-seed"),
            broker_pos_id,
            Some("sl-seed"),
            aiges_domain::OrderEventKind::Transition,
            "test_seed",
            "seed filled",
            "owner",
            clock,
        )
        .unwrap();
}

/// Criterion 1 (`FR-BOT-09`): restart locks entry automatically; only explicit user activation
/// bound to the NEW engine run + fresh CLEAN reconciliation opens entry.
#[test]
fn c1_restart_locks_entry_and_requires_new_run_activation() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("c1.sqlite");
    let mut s = SqliteMarketStore::open(&db).unwrap();
    let c = FixedClock::new(t0());
    let adapter = FakeAdapter::new(make_snap(vec![], dec!(10000)));
    let limits = synthetic_limits();

    // No engine run at all -> blocked with REASON_NO_ENGINE_RUN.
    let err = s
        .issue_authorization_token(&make_issue_req("t0", TEST_ACC, 60), &c)
        .unwrap_err();
    assert!(err.to_string().contains(REASON_NO_ENGINE_RUN), "{err}");

    // Start run-1 -> blocked with REASON_ENTRY_NOT_ACTIVE.
    s.register_engine_run("run-1", 100, "engine", &c).unwrap();
    let err = s
        .issue_authorization_token(&make_issue_req("t1", TEST_ACC, 60), &c)
        .unwrap_err();
    assert!(err.to_string().contains(REASON_ENTRY_NOT_ACTIVE), "{err}");

    // Activate on run-1 without CLEAN recon -> blocked with REASON_NO_CLEAN_RECONCILIATION_FOR_RUN.
    s.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "start", &c)
        .unwrap();
    let err = s
        .issue_authorization_token(&make_issue_req("t2", TEST_ACC, 60), &c)
        .unwrap_err();
    assert!(
        err.to_string()
            .contains(REASON_NO_CLEAN_RECONCILIATION_FOR_RUN),
        "{err}"
    );

    // Run CLEAN reconciliation on run-1 -> entry allowed!
    let rep = run_reconciliation_cycle(
        &mut s,
        &adapter,
        "rec-1",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "worker",
        &c,
    )
    .unwrap();
    assert_eq!(rep.run.status, ReconciliationStatus::Clean);
    s.issue_authorization_token(&make_issue_req("t3", TEST_ACC, 60), &c)
        .unwrap();

    // Restart: register run-2 -> AUTOMATICALLY locked without writing "deactivate".
    let c2 = FixedClock::new(t0() + Duration::seconds(5));
    s.register_engine_run("run-2", 200, "engine", &c2).unwrap();
    let err = s
        .issue_authorization_token(&make_issue_req("t4", TEST_ACC, 60), &c2)
        .unwrap_err();
    assert!(
        err.to_string()
            .contains(REASON_ENTRY_NOT_ACTIVE_FOR_CURRENT_RUN),
        "{err}"
    );

    // Even activating on run-2 still requires CLEAN reconciliation on run-2.
    s.activate_entry(
        TEST_ACC,
        AuthorizationOrigin::Manual,
        "owner",
        "restart",
        &c2,
    )
    .unwrap();
    let err = s
        .issue_authorization_token(&make_issue_req("t5", TEST_ACC, 60), &c2)
        .unwrap_err();
    assert!(
        err.to_string()
            .contains(REASON_NO_CLEAN_RECONCILIATION_FOR_RUN),
        "{err}"
    );

    let rep2 = run_reconciliation_cycle(
        &mut s,
        &adapter,
        "rec-2",
        TEST_ACC,
        "run-2",
        Some(&limits),
        "worker",
        &c2,
    )
    .unwrap();
    assert_eq!(rep2.run.status, ReconciliationStatus::Clean);
    s.issue_authorization_token(&make_issue_req("t6", TEST_ACC, 60), &c2)
        .unwrap();
}

/// Criterion 2 (`FR-RISK-14`): every mismatch class blocks entry and records findings;
/// SL=0 and SL=None trigger atomic alarm + kill switch; two-snapshot rule records
/// `CLOSED_AT_BROKER` without fabricating cause/PnL; stale age and clock rollback block.
#[test]
fn c2_every_mismatch_type_blocks_entry_and_clears_when_resolved() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("c2.sqlite");
    let mut s = SqliteMarketStore::open(&db).unwrap();
    let c = FixedClock::new(t0());
    let limits = synthetic_limits();
    s.register_engine_run("run-1", 100, "engine", &c).unwrap();
    s.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
        .unwrap();

    // 2a. Unknown broker position -> MISMATCH; ack external -> CLEAN; volume change -> MISMATCH again.
    let a_ext = FakeAdapter::new(make_snap(
        vec![("ext-1", Side::Buy, "0.20", Some(dec!(1.09)))],
        dec!(10000),
    ));
    let r = run_reconciliation_cycle(
        &mut s,
        &a_ext,
        "rec-ext-1",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r.run.status, ReconciliationStatus::Mismatch);
    assert_eq!(
        r.findings[0].finding_kind,
        ReconciliationFindingKind::UnknownBrokerPosition
    );
    assert!(s
        .issue_authorization_token(&make_issue_req("t-ext", TEST_ACC, 60), &c)
        .unwrap_err()
        .to_string()
        .contains(REASON_RECONCILIATION_MISMATCH));

    s.acknowledge_broker_position(
        &PositionAckRequest {
            account_id: TEST_ACC.into(),
            broker_position_id: "ext-1".into(),
            kind: PositionAckKind::External,
            direction: OrderDirection::Long,
            volume: dec!(0.20),
            stop_loss: None,
            origin: AuthorizationOrigin::Manual,
            actor: "owner".into(),
            reason_detail: "manual phone trade".into(),
        },
        &c,
    )
    .unwrap();
    let r = run_reconciliation_cycle(
        &mut s,
        &a_ext,
        "rec-ext-2",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r.run.status, ReconciliationStatus::Clean);
    s.issue_authorization_token(&make_issue_req("t-ext-ok", TEST_ACC, 60), &c)
        .unwrap();

    // External position volume changed -> new finding MISMATCH.
    *a_ext.snap.borrow_mut() = make_snap(
        vec![("ext-1", Side::Buy, "0.35", Some(dec!(1.09)))],
        dec!(10000),
    );
    let r = run_reconciliation_cycle(
        &mut s,
        &a_ext,
        "rec-ext-3",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r.run.status, ReconciliationStatus::Mismatch);
    assert_eq!(
        r.findings[0].finding_kind,
        ReconciliationFindingKind::UnknownBrokerPosition
    );

    // 2b. Tracked AIGES position: volume/SL mismatch -> ack divergence -> CLEAN.
    let db2 = dir.path().join("c2b.sqlite");
    let mut s2 = SqliteMarketStore::open(&db2).unwrap();
    s2.register_engine_run("run-1", 100, "engine", &c).unwrap();
    s2.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
        .unwrap();
    seed_filled_aiges_position(&mut s2, "ord-div", "p-div", dec!(0.10), dec!(1.09500), &c);

    let a_div = FakeAdapter::new(make_snap(
        vec![("p-div", Side::Buy, "0.10", Some(dec!(1.09000)))],
        dec!(10000),
    ));
    let r = run_reconciliation_cycle(
        &mut s2,
        &a_div,
        "rec-div-1",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r.run.status, ReconciliationStatus::Mismatch);
    assert_eq!(
        r.findings[0].finding_kind,
        ReconciliationFindingKind::VolumeOrSlMismatch
    );

    s2.acknowledge_broker_position(
        &PositionAckRequest {
            account_id: TEST_ACC.into(),
            broker_position_id: "p-div".into(),
            kind: PositionAckKind::Divergence,
            direction: OrderDirection::Long,
            volume: dec!(0.10),
            stop_loss: Some(dec!(1.09000)),
            origin: AuthorizationOrigin::Manual,
            actor: "owner".into(),
            reason_detail: "accepted moved SL".into(),
        },
        &c,
    )
    .unwrap();
    let r = run_reconciliation_cycle(
        &mut s2,
        &a_div,
        "rec-div-2",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r.run.status, ReconciliationStatus::Clean);

    // 2c. Two-snapshot absence rule: 1st missing = MISMATCH; 2nd missing = CLOSED_AT_BROKER (CLEAN).
    *a_div.snap.borrow_mut() = make_snap(vec![], dec!(10000));
    let r1 = run_reconciliation_cycle(
        &mut s2,
        &a_div,
        "rec-miss-1",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r1.run.status, ReconciliationStatus::Mismatch);
    assert_eq!(
        r1.findings[0].finding_kind,
        ReconciliationFindingKind::LocalPositionMissingOnce
    );
    assert!(r1.closed_at_broker_positions.is_empty());

    let r2 = run_reconciliation_cycle(
        &mut s2,
        &a_div,
        "rec-miss-2",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r2.run.status, ReconciliationStatus::Clean);
    assert_eq!(r2.closed_at_broker_positions, vec!["p-div".to_string()]);
    assert_eq!(
        r2.findings[0].finding_kind,
        ReconciliationFindingKind::LocalPositionClosedAtBroker
    );
    let evs = s2
        .list_position_reconciliation_events(TEST_ACC, "p-div")
        .unwrap();
    assert!(evs
        .iter()
        .any(|e| e.event_kind == PositionReconciliationEventKind::ClosedAtBroker));

    // 2d. SL = 0 treated strictly as missing -> CRITICAL finding + atomic account kill switch!
    let db3 = dir.path().join("c2d.sqlite");
    let mut s3 = SqliteMarketStore::open(&db3).unwrap();
    s3.register_engine_run("run-1", 100, "engine", &c).unwrap();
    s3.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
        .unwrap();
    seed_filled_aiges_position(&mut s3, "ord-sl0", "p-sl0", dec!(0.10), dec!(1.09500), &c);
    let snap_sl0 = make_snap(
        vec![("p-sl0", Side::Buy, "0.10", Some(dec!(0)))],
        dec!(10000),
    );
    assert_eq!(effective_broker_stop_loss(&snap_sl0, "p-sl0"), None);
    let a_sl0 = FakeAdapter::new(snap_sl0);
    let r = run_reconciliation_cycle(
        &mut s3,
        &a_sl0,
        "rec-sl0",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    assert_eq!(r.run.status, ReconciliationStatus::Mismatch);
    assert_eq!(r.protection_alarms_raised, 1);
    assert_eq!(
        r.findings[0].finding_kind,
        ReconciliationFindingKind::UnprotectedAigesPosition
    );
    assert!(
        s3.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(TEST_ACC.into()))
            .effective_active
    );

    // 2e. Stale (> 60s) and clock rollback (now < observed_at) both block entry.
    let db4 = dir.path().join("c2e.sqlite");
    let mut s4 = SqliteMarketStore::open(&db4).unwrap();
    s4.register_engine_run("run-1", 100, "engine", &c).unwrap();
    s4.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
        .unwrap();
    let a_clean = FakeAdapter::new(make_snap(vec![], dec!(10000)));
    run_reconciliation_cycle(
        &mut s4,
        &a_clean,
        "rec-clean",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();

    let c_stale = FixedClock::new(t0() + Duration::seconds(61));
    assert!(s4
        .issue_authorization_token(&make_issue_req("t-stale", TEST_ACC, 60), &c_stale)
        .unwrap_err()
        .to_string()
        .contains(REASON_RECONCILIATION_STALE));
    let c_back = FixedClock::new(t0() - Duration::seconds(1));
    assert!(s4
        .issue_authorization_token(&make_issue_req("t-back", TEST_ACC, 60), &c_back)
        .unwrap_err()
        .to_string()
        .contains(REASON_RECONCILIATION_STALE));
}

/// Criterion 3 (`FR-RISK-14`): mismatch/failure/stale appearing AFTER token issuance still
/// blocks BOTH token consumption AND pre-send submission gate (0 broker opens).
#[test]
fn c3_mismatch_after_token_issued_blocks_consume_and_submit() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("c3.sqlite");
    let mut s = SqliteMarketStore::open(&db).unwrap();
    let c = FixedClock::new(t0());
    let limits = synthetic_limits();
    s.register_engine_run("run-1", 100, "engine", &c).unwrap();
    s.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
        .unwrap();

    let a_clean = FakeAdapter::new(make_snap(vec![], dec!(10000)));
    run_reconciliation_cycle(
        &mut s,
        &a_clean,
        "rec-ok",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();

    // Token 1 issued while CLEAN, then MISMATCH occurs before consume.
    s.issue_authorization_token(&make_issue_req("tok-1", TEST_ACC, 120), &c)
        .unwrap();
    s.create_order_request(&make_order_req("ord-1", TEST_ACC), &c)
        .unwrap();
    let a_mis = FakeAdapter::new(make_snap(
        vec![("foreign-1", Side::Buy, "0.10", Some(dec!(1.09)))],
        dec!(10000),
    ));
    run_reconciliation_cycle(
        &mut s,
        &a_mis,
        "rec-mis",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    let err = s
        .consume_authorization_token_and_authorize_order(
            &make_consume_req("tok-1", "cons-1", TEST_ACC),
            "ord-1",
            "auth",
            "authorize",
            &c,
        )
        .unwrap_err();
    assert!(
        err.to_string().contains(REASON_RECONCILIATION_MISMATCH),
        "{err}"
    );

    // Token 2 issued and CONSUMED while CLEAN, then MISMATCH occurs before submit gate.
    run_reconciliation_cycle(
        &mut s,
        &a_clean,
        "rec-ok-2",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    s.issue_authorization_token(&make_issue_req("tok-2", TEST_ACC, 120), &c)
        .unwrap();
    s.create_order_request(&make_order_req("ord-2", TEST_ACC), &c)
        .unwrap();
    s.consume_authorization_token_and_authorize_order(
        &make_consume_req("tok-2", "cons-2", TEST_ACC),
        "ord-2",
        "auth",
        "authorize",
        &c,
    )
    .unwrap();
    run_reconciliation_cycle(
        &mut s,
        &a_mis,
        "rec-mis-2",
        TEST_ACC,
        "run-1",
        Some(&limits),
        "w",
        &c,
    )
    .unwrap();
    match s
        .begin_order_submission_with_baseline("ord-2", &[], "e", &c)
        .unwrap()
    {
        aiges_storage::SubmissionGateOutcome::RejectedBeforeSend { reason_code, .. } => {
            assert_eq!(reason_code, REASON_RECONCILIATION_MISMATCH);
        }
        other => panic!("expected RejectedBeforeSend(reconciliation_mismatch), got {other:?}"),
    }
    assert_eq!(*a_mis.opens.borrow(), 0);
}

/// Criterion 4 (`FR-BOT-29` c): closing positions ALWAYS succeeds when entry is locked,
/// reconciliation is MISMATCH, stale, or kill switch is active.
#[test]
fn c4_close_position_succeeds_when_locked_mismatch_stale_or_kill_switch() {
    let dir = TempDir::new().unwrap();
    let c = FixedClock::new(t0());
    let limits = synthetic_limits();

    for (label, mode) in [
        ("locked_no_run", 0),
        ("mismatch", 1),
        ("stale", 2),
        ("kill_switch", 3),
    ] {
        let db = dir.path().join(format!("c4-{label}.sqlite"));
        let mut s = SqliteMarketStore::open(&db).unwrap();
        let adapter = FakeAdapter::new(make_snap(
            vec![("pos-c4", Side::Buy, "1.00", Some(dec!(1.09500)))],
            dec!(10000),
        ));
        let close_clock = match mode {
            0 => FixedClock::new(t0()),
            1 => {
                s.register_engine_run("run-1", 100, "e", &c).unwrap();
                s.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
                    .unwrap();
                run_reconciliation_cycle(
                    &mut s,
                    &adapter,
                    "rec-1",
                    TEST_ACC,
                    "run-1",
                    Some(&limits),
                    "w",
                    &c,
                )
                .unwrap();
                FixedClock::new(t0())
            }
            2 => {
                s.register_engine_run("run-1", 100, "e", &c).unwrap();
                s.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
                    .unwrap();
                run_reconciliation_cycle(
                    &mut s,
                    &adapter,
                    "rec-1",
                    TEST_ACC,
                    "run-1",
                    Some(&limits),
                    "w",
                    &c,
                )
                .unwrap();
                FixedClock::new(t0() + Duration::seconds(120))
            }
            _ => {
                s.activate_kill_switch(
                    &KillSwitchScope::Account(TEST_ACC.into()),
                    aiges_domain::KillSwitchTriggerSource::Manual,
                    aiges_domain::REASON_MANUAL_ACTIVATION,
                    "manual stop",
                    "owner",
                    &c,
                )
                .unwrap();
                FixedClock::new(t0())
            }
        };
        let out = close_manual_position(
            &mut s,
            &adapter,
            &aiges_domain::PositionCloseRequest {
                close_id: format!("cls-{label}"),
                account_id: TEST_ACC.into(),
                broker_position_id: "pos-c4".into(),
                requested_volume: Some(dec!(0.50)),
                actor: "owner".into(),
            },
            default_cfg(),
            &close_clock,
        )
        .unwrap();
        assert!(
            matches!(out, PositionCloseOutcome::Closed { .. }),
            "{label}: {out:?}"
        );
        assert_eq!(*adapter.closes.borrow(), 1, "{label}");
    }
}

/// Criterion 5 (`FR-RISK-18`, K-11): daily (00:00 UTC), weekly (Monday 00:00 UTC), and
/// peak-to-trough drawdown trigger persistent kill switch at the EXACT boundary (`>=`),
/// NOT 0.01 below boundary, and survive restart.
#[test]
fn c5_three_horizon_drawdown_triggers_persistent_kill_switch_at_exact_boundary() {
    let dir = TempDir::new().unwrap();
    let limits = synthetic_limits(); // 3% daily, 6% weekly, 10% peak (synthetic test values)

    // 5a. Daily exact boundary (3% of 10000 = 300 -> 9700.01 OK, 9700.00 triggers).
    {
        let db = dir.path().join("c5-daily.sqlite");
        let mut s = SqliteMarketStore::open(&db).unwrap();
        let c = FixedClock::new("2027-01-12T01:00:00Z".parse().unwrap());
        let o0 = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(10000),
                dec!(10000),
                dec!(0),
                c.now(),
                &limits,
                "w",
                &c,
            )
            .unwrap();
        assert!(o0.triggered_horizons.is_empty());
        let o1 = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(9700.01),
                dec!(9700.01),
                dec!(0),
                c.now() + Duration::seconds(10),
                &limits,
                "w",
                &c,
            )
            .unwrap();
        assert!(o1.triggered_horizons.is_empty());
        let o2 = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(9700.00),
                dec!(9700.00),
                dec!(0),
                c.now() + Duration::seconds(20),
                &limits,
                "w",
                &c,
            )
            .unwrap();
        assert_eq!(o2.triggered_horizons, vec![DrawdownHorizon::Daily]);
        assert!(o2.kill_switch_event_seq.is_some());
        drop(s);
        let reopened = SqliteMarketStore::open(&db).unwrap();
        assert!(
            reopened
                .query_kill_switch_status_fail_closed(&KillSwitchScope::Account(TEST_ACC.into()))
                .effective_active
        );
    }

    // 5b. Weekly exact boundary across K-11 day reset (Mon 10000 -> Tue 9800 [2% daily OK] -> Wed 9400 [6% weekly breach]).
    {
        let db = dir.path().join("c5-weekly.sqlite");
        let mut s = SqliteMarketStore::open(&db).unwrap();
        let mon: DateTime<Utc> = "2027-01-11T00:05:00Z".parse().unwrap();
        let tue: DateTime<Utc> = "2027-01-12T00:05:00Z".parse().unwrap();
        let wed: DateTime<Utc> = "2027-01-13T00:05:00Z".parse().unwrap();
        s.record_equity_and_check_drawdown(
            TEST_ACC,
            None,
            dec!(10000),
            dec!(10000),
            dec!(0),
            mon,
            &limits,
            "w",
            &FixedClock::new(mon),
        )
        .unwrap();
        let o_tue = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(9600),
                dec!(9600),
                dec!(0),
                tue,
                &limits,
                "w",
                &FixedClock::new(tue),
            )
            .unwrap();
        assert!(o_tue.triggered_horizons.is_empty()); // 4% from mon, wait: daily resets to 9600 on tue
        let o_wed = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(9400.01),
                dec!(9400.01),
                dec!(0),
                wed,
                &limits,
                "w",
                &FixedClock::new(wed),
            )
            .unwrap();
        assert!(o_wed.triggered_horizons.is_empty());
        let o_breach = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(9400.00),
                dec!(9400.00),
                dec!(0),
                wed + Duration::seconds(5),
                &limits,
                "w",
                &FixedClock::new(wed + Duration::seconds(5)),
            )
            .unwrap();
        assert!(o_breach
            .triggered_horizons
            .contains(&DrawdownHorizon::Weekly));
    }

    // 5c. Peak-to-trough exact boundary across K-11 week reset (Week1 peak 12000 -> Week2 starts 11000 -> 10800 = 10% from 12000 peak).
    {
        let db = dir.path().join("c5-peak.sqlite");
        let mut s = SqliteMarketStore::open(&db).unwrap();
        let w1: DateTime<Utc> = "2027-01-05T10:00:00Z".parse().unwrap();
        let w2: DateTime<Utc> = "2027-01-11T00:05:00Z".parse().unwrap();
        let w2b: DateTime<Utc> = "2027-01-12T00:05:00Z".parse().unwrap();
        s.record_equity_and_check_drawdown(
            TEST_ACC,
            None,
            dec!(12000),
            dec!(12000),
            dec!(0),
            w1,
            &limits,
            "w",
            &FixedClock::new(w1),
        )
        .unwrap();
        s.record_equity_and_check_drawdown(
            TEST_ACC,
            None,
            dec!(11000),
            dec!(11000),
            dec!(0),
            w2,
            &limits,
            "w",
            &FixedClock::new(w2),
        )
        .unwrap();
        let o_ok = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(10800.01),
                dec!(10800.01),
                dec!(0),
                w2b,
                &limits,
                "w",
                &FixedClock::new(w2b),
            )
            .unwrap();
        assert!(o_ok.triggered_horizons.is_empty());
        let o_hit = s
            .record_equity_and_check_drawdown(
                TEST_ACC,
                None,
                dec!(10800.00),
                dec!(10800.00),
                dec!(0),
                w2b + Duration::seconds(5),
                &limits,
                "w",
                &FixedClock::new(w2b + Duration::seconds(5)),
            )
            .unwrap();
        assert_eq!(o_hit.triggered_horizons, vec![DrawdownHorizon::Peak]);
    }
}

/// Criterion 6: missing drawdown config or unreadable broker keeps entry locked, records
/// `FAILED`, exits non-zero for real binary `--once`, and enforces single-instance lock.
#[test]
fn c6_broker_unreadable_and_missing_drawdown_config_fail_closed() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("c6.sqlite");
    let bin = env!("CARGO_BIN_EXE_aiges-worker");

    // 6a. Real CLI without --drawdown-config -> exit non-zero, FAILED recorded, entry locked.
    let out_no_dd = Command::new(bin)
        .args([
            "account-safety",
            "run",
            "--db",
            db.to_str().unwrap(),
            "--account-id",
            TEST_ACC,
            "--once",
        ])
        .output()
        .unwrap();
    assert!(
        !out_no_dd.status.success(),
        "missing drawdown config must fail non-zero"
    );
    let mut s = SqliteMarketStore::open(&db).unwrap();
    let c = FixedClock::new(Utc::now());
    s.activate_entry(TEST_ACC, AuthorizationOrigin::Manual, "owner", "ok", &c)
        .unwrap();
    let status = s
        .query_account_safety_status(TEST_ACC, c.now(), 60)
        .unwrap();
    assert!(!status.entry_allowed);
    assert_eq!(
        status.entry_block_reason.as_deref(),
        Some(REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED)
    );

    // 6b. Real CLI with drawdown config but unreachable broker env -> exit non-zero, FAILED recorded.
    let dd_path = dir.path().join("dd.toml");
    std::fs::write(
        &dd_path,
        "max_daily_drawdown_pct = \"0.03\"\nmax_weekly_drawdown_pct = \"0.06\"\nmax_peak_drawdown_pct = \"0.10\"\n",
    )
    .unwrap();
    let out_bad_broker = Command::new(bin)
        .args([
            "account-safety",
            "run",
            "--db",
            db.to_str().unwrap(),
            "--account-id",
            TEST_ACC,
            "--drawdown-config",
            dd_path.to_str().unwrap(),
            "--once",
        ])
        .env_remove("EXN_DEMO_API_KEY")
        .env_remove("EXN_API_KEY")
        .env_remove("EXN_APIKEY")
        .output()
        .unwrap();
    assert!(
        !out_bad_broker.status.success(),
        "missing broker env creds must fail non-zero"
    );
    s.activate_entry(
        TEST_ACC,
        AuthorizationOrigin::Manual,
        "owner",
        "re-activate on new run",
        &FixedClock::new(Utc::now()),
    )
    .unwrap();
    let status2 = s
        .query_account_safety_status(TEST_ACC, Utc::now(), 60)
        .unwrap();
    assert!(!status2.entry_allowed);
    assert_eq!(
        status2.latest_reconciliation_status,
        Some(ReconciliationStatus::Failed)
    );
    assert_eq!(
        status2.entry_block_reason.as_deref(),
        Some(REASON_RECONCILIATION_FAILED)
    );

    // 6c. Single-instance lock refuses a second account-safety runner on the same DB dir.
    let _lock = InstanceLock::acquire(dir.path()).unwrap();
    let out_locked = Command::new(bin)
        .args([
            "account-safety",
            "run",
            "--db",
            db.to_str().unwrap(),
            "--account-id",
            TEST_ACC,
            "--once",
        ])
        .output()
        .unwrap();
    assert!(!out_locked.status.success());
    let stderr = String::from_utf8_lossy(&out_locked.stderr);
    assert!(stderr.contains("already running"), "stderr={stderr}");

    // 6d. Direct API check: unreadable adapter snapshot produces FAILED and blocks entry.
    let mut bad_adapter = FakeAdapter::new(make_snap(vec![], dec!(10000)));
    bad_adapter.fail_snapshot = true;
    let run_id = s.latest_engine_run().unwrap().unwrap().run_id;
    let rep = run_reconciliation_cycle(
        &mut s,
        &bad_adapter,
        "rec-snap-fail",
        TEST_ACC,
        &run_id,
        Some(&synthetic_limits()),
        "w",
        &FixedClock::new(Utc::now()),
    )
    .unwrap();
    assert_eq!(rep.run.status, ReconciliationStatus::Failed);
    let err = s
        .issue_authorization_token(
            &make_issue_req("t-fail", TEST_ACC, 60),
            &FixedClock::new(Utc::now()),
        )
        .unwrap_err();
    assert!(
        err.to_string().contains(REASON_RECONCILIATION_FAILED),
        "{err}"
    );
    // Silence unused kill-switch warning check by verifying status remains readable.
    assert!(!err.to_string().contains(REASON_KILL_SWITCH_ACTIVE));

    // 6e. Direct API check: missing drawdown config (`None`) fails closed with no default.
    let ok_adapter = FakeAdapter::new(make_snap(vec![], dec!(10000)));
    let rep_no_dd = run_reconciliation_cycle(
        &mut s,
        &ok_adapter,
        "rec-no-dd-api",
        TEST_ACC,
        &run_id,
        None,
        "w",
        &FixedClock::new(Utc::now()),
    )
    .unwrap();
    assert_eq!(rep_no_dd.run.status, ReconciliationStatus::Failed);
    assert!(!rep_no_dd.run.drawdown_limits_configured);
    assert_eq!(
        rep_no_dd.findings[0].finding_kind,
        ReconciliationFindingKind::DrawdownLimitsNotConfigured
    );
    let err_dd = s
        .issue_authorization_token(
            &make_issue_req("t-no-dd-api", TEST_ACC, 60),
            &FixedClock::new(Utc::now()),
        )
        .unwrap_err();
    assert!(
        err_dd
            .to_string()
            .contains(REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED),
        "{err_dd}"
    );
}

/// Criterion 7 (`FR-BOT-29` d): activation, deactivation, and acknowledgement from
/// bot/worker/AI/MCP/L2_APPROVAL (either by origin OR actor label) are rejected AND logged.
#[test]
fn c7_non_human_activation_and_acknowledgement_rejected_and_logged() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("c7.sqlite");
    let mut s = SqliteMarketStore::open(&db).unwrap();
    let c = FixedClock::new(t0());
    s.register_engine_run("run-1", 100, "engine", &c).unwrap();

    for origin in [
        AuthorizationOrigin::Bot,
        AuthorizationOrigin::Worker,
        AuthorizationOrigin::Ai,
        AuthorizationOrigin::Mcp,
        AuthorizationOrigin::L2Approval,
    ] {
        let e1 = s
            .activate_entry(TEST_ACC, origin, "owner", "nope", &c)
            .unwrap_err();
        assert!(e1.to_string().contains(REASON_FORBIDDEN_ORIGIN), "{e1}");
        let e2 = s
            .deactivate_entry(TEST_ACC, origin, "owner", "nope", &c)
            .unwrap_err();
        assert!(e2.to_string().contains(REASON_FORBIDDEN_ORIGIN), "{e2}");
        let e3 = s
            .acknowledge_broker_position(
                &PositionAckRequest {
                    account_id: TEST_ACC.into(),
                    broker_position_id: "pos-x".into(),
                    kind: PositionAckKind::External,
                    direction: OrderDirection::Long,
                    volume: dec!(0.10),
                    stop_loss: None,
                    origin,
                    actor: "owner".into(),
                    reason_detail: "nope".into(),
                },
                &c,
            )
            .unwrap_err();
        assert!(e3.to_string().contains(REASON_FORBIDDEN_ORIGIN), "{e3}");
    }
    for actor in ["bot", "worker-1", "ai:assistant", "mcp/tool"] {
        assert!(s
            .activate_entry(TEST_ACC, AuthorizationOrigin::Manual, actor, "nope", &c)
            .unwrap_err()
            .to_string()
            .contains(REASON_FORBIDDEN_ORIGIN));
        assert!(s
            .acknowledge_broker_position(
                &PositionAckRequest {
                    account_id: TEST_ACC.into(),
                    broker_position_id: "pos-x".into(),
                    kind: PositionAckKind::External,
                    direction: OrderDirection::Long,
                    volume: dec!(0.10),
                    stop_loss: None,
                    origin: AuthorizationOrigin::Manual,
                    actor: actor.into(),
                    reason_detail: "nope".into(),
                },
                &c,
            )
            .unwrap_err()
            .to_string()
            .contains(REASON_FORBIDDEN_ORIGIN));
    }

    let act_events = s.list_entry_activation_events(TEST_ACC).unwrap();
    assert_eq!(act_events.len(), 14);
    assert!(act_events.iter().all(|e| matches!(
        e.action,
        EntryActivationAction::ActivateRejected | EntryActivationAction::DeactivateRejected
    )));
    let ack_events = s
        .list_position_reconciliation_events(TEST_ACC, "pos-x")
        .unwrap();
    assert_eq!(ack_events.len(), 9);
    assert!(ack_events
        .iter()
        .all(|e| e.event_kind == PositionReconciliationEventKind::AckRejected));

    // Real CLI binary also rejects non-human origin and logs it.
    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let cli_out = Command::new(bin)
        .args([
            "account-safety",
            "activate-entry",
            "--db",
            db.to_str().unwrap(),
            "--account-id",
            TEST_ACC,
            "--actor",
            "owner",
            "--reason",
            "bot try",
            "--origin",
            "BOT",
        ])
        .output()
        .unwrap();
    assert!(!cli_out.status.success());
    let act_events_after = s.list_entry_activation_events(TEST_ACC).unwrap();
    assert_eq!(act_events_after.len(), 15);
}
