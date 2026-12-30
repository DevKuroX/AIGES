//! P21-04-FIX permanent acceptance tests (A1..A5 + disconnect PoC matrix).

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::config::{load_tier1_master_rules_v2, GapProfileAccessMode};
use aiges_domain::{
    load_cost_model, load_gap_profile_v2, Clock, Decimal, DrawdownLimits, OrderDirection,
};
use aiges_execution::{
    AccountStateSnapshot, ExecutionAdapter, ExecutionError, MutationOutcome, OpenPositionRequest,
    OperationState, OperationStatus, OrderSnapshot, OrderState, OrderType, PositionSnapshot,
    PositionState, Side, TradingRequestType, TradingSnapshot,
};
use aiges_storage::{
    add_api_device, hash_api_device_token, list_api_command_events, SqliteMarketStore,
    StopLossChangeState,
};
use aiges_worker::api::orders::{start_trading_server, RunningTradingServer};
use aiges_worker::manual_ticket::{
    default_unknown_event_context, derive_close_id_from_key, derive_order_id_from_key,
    load_cost_models_for_instruments, load_instrument_specs_toml,
    load_instrument_volume_limits_toml, LiveQuote, ManualStage, ManualStageHook,
    ManualTradingConfig, SpreadLimitsConfig, PROPOSED_MANUAL_HOLDING_HORIZON_SECS,
    PROPOSED_MANUAL_TOKEN_TTL_SECS, PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS,
    PROPOSED_MAX_BROKER_LATENCY_MS, PROPOSED_MAX_QUOTE_AGE_SECS,
    PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS, PROPOSED_PREVIEW_TTL_SECS,
};
use aiges_worker::orders::SubmitOrderConfig;
use base64::Engine as _;
use chrono::{DateTime, Utc};
use rust_decimal_macros::dec;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const TEST_ACCOUNT_ID: &str = "demo-p2104-fix";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn fake_creds() -> ExnessCredentials {
    let priv_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([7u8; 32]);
    let mut map = HashMap::new();
    map.insert(
        "EXN_DEMO_API_KEY".to_string(),
        "test-api-key-not-real".to_string(),
    );
    map.insert("EXN_DEMO_PRIVATE_KEY".to_string(), priv_b64);
    map.insert("EXN_DEMO_ACCOUNT_ID".to_string(), "900000001".to_string());
    map.insert(
        "EXN_DISCOVERY_BASE_URL".to_string(),
        "https://127.0.0.1:1".to_string(),
    );
    ExnessCredentials::from_map(&map).expect("valid fake creds")
}

#[derive(Clone)]
struct TestClock {
    now: Arc<Mutex<DateTime<Utc>>>,
}

impl TestClock {
    fn new(iso: &str) -> Self {
        let dt = DateTime::parse_from_rfc3339(iso)
            .expect("valid RFC3339")
            .with_timezone(&Utc);
        Self {
            now: Arc::new(Mutex::new(dt)),
        }
    }

    fn advance(&self, secs: i64) {
        let mut g = self.now.lock().unwrap();
        *g += chrono::Duration::seconds(secs);
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.now.lock().unwrap()
    }
}

/// Blocking gate used both by mock broker operations and manual stage hooks.
struct Gate {
    active: AtomicBool,
    entered: Mutex<bool>,
    entered_cv: Condvar,
    release: Mutex<bool>,
    release_cv: Condvar,
}

impl Gate {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            entered: Mutex::new(false),
            entered_cv: Condvar::new(),
            release: Mutex::new(false),
            release_cv: Condvar::new(),
        }
    }

    fn activate(&self) {
        self.active.store(true, Ordering::SeqCst);
    }

    fn enter_if_active(&self) {
        if !self.active.load(Ordering::SeqCst) {
            return;
        }
        {
            let mut g = self.entered.lock().unwrap();
            *g = true;
            self.entered_cv.notify_all();
        }
        let mut g = self.release.lock().unwrap();
        while !*g {
            g = self.release_cv.wait(g).unwrap();
        }
    }

    fn wait_entered(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut g = self.entered.lock().unwrap();
        while !*g {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!("gate was never entered within timeout");
            }
            let (next, _) = self.entered_cv.wait_timeout(g, left).unwrap();
            g = next;
        }
    }

    fn release(&self) {
        let mut g = self.release.lock().unwrap();
        *g = true;
        self.release_cv.notify_all();
    }
}

struct StageHook {
    target: ManualStage,
    gate: Arc<Gate>,
}

impl ManualStageHook for StageHook {
    fn on_stage(&self, stage: ManualStage) {
        if stage == self.target {
            self.gate.enter_if_active();
        }
    }
}

struct PanicHook {
    target: ManualStage,
}

impl ManualStageHook for PanicHook {
    fn on_stage(&self, stage: ManualStage) {
        if stage == self.target {
            panic!("simulated leader panic at {stage:?}");
        }
    }
}

#[derive(Clone)]
struct MockBroker {
    state: Arc<Mutex<MockBrokerInner>>,
    next_id: Arc<AtomicU64>,
    open_calls: Arc<AtomicUsize>,
    close_calls: Arc<AtomicUsize>,
    tighten_calls: Arc<AtomicUsize>,
    open_gate: Arc<Gate>,
    close_gate: Arc<Gate>,
    tighten_gate: Arc<Gate>,
    clock: TestClock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TightenMode {
    Normal,
    UnknownNoApply,
    UnknownApplied,
}

struct MockBrokerInner {
    tighten_mode: TightenMode,
    equity: Decimal,
    balance: Decimal,
    used_margin: Decimal,
    positions: Vec<PositionSnapshot>,
    orders: Vec<OrderSnapshot>,
    ops: HashMap<String, OperationState>,
    recorded_opens: Vec<RecordedOpen>,
    recorded_closes: Vec<RecordedClose>,
    recorded_tightens: Vec<RecordedTighten>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct RecordedOpen {
    instrument: String,
    side: Side,
    volume: Decimal,
    stop_loss: Decimal,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct RecordedClose {
    position_id: String,
    volume: Option<Decimal>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct RecordedTighten {
    order_id: String,
    new_stop_loss: Decimal,
    side: Side,
    current_stop_loss: Decimal,
}

impl MockBroker {
    fn new(clock: TestClock, equity: Decimal) -> Self {
        Self {
            state: Arc::new(Mutex::new(MockBrokerInner {
                tighten_mode: TightenMode::Normal,
                equity,
                balance: equity,
                used_margin: Decimal::ZERO,
                positions: Vec::new(),
                orders: Vec::new(),
                ops: HashMap::new(),
                recorded_opens: Vec::new(),
                recorded_closes: Vec::new(),
                recorded_tightens: Vec::new(),
            })),
            next_id: Arc::new(AtomicU64::new(90_000)),
            open_calls: Arc::new(AtomicUsize::new(0)),
            close_calls: Arc::new(AtomicUsize::new(0)),
            tighten_calls: Arc::new(AtomicUsize::new(0)),
            open_gate: Arc::new(Gate::new()),
            close_gate: Arc::new(Gate::new()),
            tighten_gate: Arc::new(Gate::new()),
            clock,
        }
    }

    fn set_tighten_mode(&self, mode: TightenMode) {
        self.state.lock().unwrap().tighten_mode = mode;
    }

    fn set_equity(&self, equity: Decimal) {
        let mut g = self.state.lock().unwrap();
        g.equity = equity;
        g.balance = equity;
    }

    #[allow(clippy::too_many_arguments)]
    fn seed_open_position(
        &self,
        pos_id: &str,
        sl_order_id: &str,
        instrument: &str,
        side: Side,
        volume: Decimal,
        open_price: Decimal,
        stop_loss: Option<Decimal>,
    ) {
        let mut g = self.state.lock().unwrap();
        let now = self.clock.now();
        g.positions.push(PositionSnapshot {
            position_id: pos_id.to_string(),
            direction: side,
            instrument: instrument.to_string(),
            initial_volume: Some(volume),
            volume,
            open_price: Some(open_price),
            state: PositionState::Open,
            margin_rate: Some(dec!(0.01)),
            create_time: now,
            commission: Some(Decimal::ZERO),
            swap: Some(Decimal::ZERO),
            rollover_time: None,
        });
        if let Some(sl) = stop_loss {
            g.orders.push(OrderSnapshot {
                order_id: sl_order_id.to_string(),
                position_id: Some(pos_id.to_string()),
                order_type: OrderType::Sltp,
                state: OrderState::Placed,
                direction: Some(side),
                instrument: Some(instrument.to_string()),
                price: None,
                stop_loss_price: Some(sl),
                take_profit_price: None,
                create_time: now,
                update_time: None,
                volume: Some(volume),
                reason: None,
            });
        }
    }

    fn set_external_stop_loss(&self, pos_id: &str, sl: Option<Decimal>) {
        let mut g = self.state.lock().unwrap();
        for ord in g
            .orders
            .iter_mut()
            .filter(|o| o.order_type == OrderType::Sltp && o.position_id.as_deref() == Some(pos_id))
        {
            match sl {
                Some(v) => {
                    ord.stop_loss_price = Some(v);
                    ord.state = OrderState::Placed;
                }
                None => {
                    ord.stop_loss_price = None;
                    ord.state = OrderState::Cancelled;
                }
            }
        }
    }

    fn recorded_opens(&self) -> Vec<RecordedOpen> {
        self.state.lock().unwrap().recorded_opens.clone()
    }

    fn recorded_closes(&self) -> Vec<RecordedClose> {
        self.state.lock().unwrap().recorded_closes.clone()
    }

    fn recorded_tightens(&self) -> Vec<RecordedTighten> {
        self.state.lock().unwrap().recorded_tightens.clone()
    }
}

impl ExecutionAdapter for MockBroker {
    fn internal_account_id(&self) -> &str {
        TEST_ACCOUNT_ID
    }

    fn open_position(
        &self,
        request: OpenPositionRequest,
        _authorization: aiges_domain::OrderAuthorizationProof,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        self.open_gate.enter_if_active();
        let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let pos_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let sl_ord_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let mut g = self.state.lock().unwrap();
        g.recorded_opens.push(RecordedOpen {
            instrument: request.instrument().to_string(),
            side: request.side(),
            volume: request.volume(),
            stop_loss: request.stop_loss_price(),
        });
        let now = self.clock.now();
        g.positions.push(PositionSnapshot {
            position_id: pos_id.clone(),
            direction: request.side(),
            instrument: request.instrument().to_string(),
            initial_volume: Some(request.volume()),
            volume: request.volume(),
            open_price: Some(request.reference_price()),
            state: PositionState::Open,
            margin_rate: Some(dec!(0.01)),
            create_time: now,
            commission: Some(Decimal::ZERO),
            swap: Some(Decimal::ZERO),
            rollover_time: None,
        });
        g.orders.push(OrderSnapshot {
            order_id: sl_ord_id,
            position_id: Some(pos_id),
            order_type: OrderType::Sltp,
            state: OrderState::Placed,
            direction: Some(request.side()),
            instrument: Some(request.instrument().to_string()),
            price: None,
            stop_loss_price: Some(request.stop_loss_price()),
            take_profit_price: request.take_profit_price(),
            create_time: now,
            update_time: None,
            volume: Some(request.volume()),
            reason: None,
        });
        g.ops.insert(op_id.clone(), OperationState::Confirmed);
        Ok(MutationOutcome::Accepted {
            operation_id: op_id,
            client_request_id: idempotency_key.to_string(),
        })
    }

    fn tighten_stop_loss(
        &self,
        order_id: &str,
        new_stop_loss: Decimal,
        side: Side,
        current_stop_loss: Decimal,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        self.tighten_calls.fetch_add(1, Ordering::SeqCst);
        self.tighten_gate.enter_if_active();
        let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let mut g = self.state.lock().unwrap();
        g.recorded_tightens.push(RecordedTighten {
            order_id: order_id.to_string(),
            new_stop_loss,
            side,
            current_stop_loss,
        });
        match g.tighten_mode {
            TightenMode::Normal => {
                if let Some(ord) = g.orders.iter_mut().find(|o| o.order_id == order_id) {
                    ord.stop_loss_price = Some(new_stop_loss);
                }
                g.ops.insert(op_id.clone(), OperationState::Confirmed);
                Ok(MutationOutcome::Accepted {
                    operation_id: op_id,
                    client_request_id: idempotency_key.to_string(),
                })
            }
            TightenMode::UnknownNoApply => Ok(MutationOutcome::Unknown {
                reason: "timeout before broker applied the change".to_string(),
            }),
            TightenMode::UnknownApplied => {
                if let Some(ord) = g.orders.iter_mut().find(|o| o.order_id == order_id) {
                    ord.stop_loss_price = Some(new_stop_loss);
                }
                Ok(MutationOutcome::Unknown {
                    reason: "timeout after broker applied the change".to_string(),
                })
            }
        }
    }

    fn close_position(
        &self,
        position_id: &str,
        volume: Option<Decimal>,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        self.close_calls.fetch_add(1, Ordering::SeqCst);
        self.close_gate.enter_if_active();
        let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let mut g = self.state.lock().unwrap();
        g.recorded_closes.push(RecordedClose {
            position_id: position_id.to_string(),
            volume,
        });
        if let Some(idx) = g
            .positions
            .iter()
            .position(|p| p.position_id == position_id)
        {
            match volume {
                Some(v) if v < g.positions[idx].volume => {
                    g.positions[idx].volume -= v;
                }
                _ => g.positions[idx].state = PositionState::Closed,
            }
        }
        g.ops.insert(op_id.clone(), OperationState::Confirmed);
        Ok(MutationOutcome::Accepted {
            operation_id: op_id,
            client_request_id: idempotency_key.to_string(),
        })
    }

    fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
        let g = self.state.lock().unwrap();
        Ok(TradingSnapshot {
            orders: g.orders.clone(),
            positions: g.positions.clone(),
            account_state: AccountStateSnapshot {
                balance: g.balance,
                equity: g.equity,
                used_margin: g.used_margin,
            },
        })
    }

    fn operation_status(&self, operation_id: &str) -> Result<OperationStatus, ExecutionError> {
        let g = self.state.lock().unwrap();
        let st = g
            .ops
            .get(operation_id)
            .copied()
            .unwrap_or(OperationState::Pending);
        let now = self.clock.now();
        Ok(OperationStatus {
            operation_id: operation_id.to_string(),
            status: st,
            request_type: Some(TradingRequestType::OpenPosition),
            client_request_id: None,
            error_code: None,
            error_message: None,
            description: None,
            created_at: now,
            updated_at: now,
        })
    }
}

#[derive(Debug, Clone)]
struct HttpResp {
    status: u16,
    headers: HashMap<String, String>,
    body: String,
}

impl HttpResp {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("invalid JSON body ({}): {e}\n{}", self.status, self.body))
    }
}

async fn http_raw(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(&str, String)>,
    body: Option<&[u8]>,
) -> HttpResp {
    let mut stream = TcpStream::connect(addr).await.expect("connect HTTP");
    let body_bytes = body.unwrap_or(&[]);
    let mut req = format!("{method} {path} HTTP/1.1\r\n");
    let has_host = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host"));
    if !has_host {
        req.push_str(&format!("Host: 127.0.0.1:{}\r\n", addr.port()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    req.push_str("Connection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).await.unwrap();
    }
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let raw = String::from_utf8_lossy(&buf);
    let (head, body_part) = raw.split_once("\r\n\r\n").expect("valid HTTP response");
    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("numeric status");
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

async fn send_request_and_leave_open(
    addr: SocketAddr,
    path: &str,
    sess: &SessionCreds,
    body: &Value,
) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.expect("connect HTTP");
    let origin = format!("http://127.0.0.1:{}", addr.port());
    let payload = serde_json::to_vec(body).unwrap();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nCookie: {}\r\nX-CSRF-Token: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        addr.port(),
        sess.cookie,
        sess.csrf,
        payload.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.write_all(&payload).await.unwrap();
    stream
}

struct SessionCreds {
    cookie: String,
    csrf: String,
}

async fn login(addr: SocketAddr, device_token: &str) -> SessionCreds {
    let origin = format!("http://127.0.0.1:{}", addr.port());
    let payload = json!({ "device_token": device_token }).to_string();
    let resp = http_raw(
        addr,
        "POST",
        "/v1/session",
        vec![
            ("Origin", origin),
            ("Content-Type", "application/json".to_string()),
        ],
        Some(payload.as_bytes()),
    )
    .await;
    assert_eq!(resp.status, 200, "login failed: {}", resp.body);
    let set_cookie = resp.headers.get("set-cookie").expect("set-cookie");
    let cookie = set_cookie
        .split(';')
        .next()
        .expect("session cookie pair")
        .to_string();
    let csrf = resp.json()["csrf_token"].as_str().unwrap().to_string();
    SessionCreds { cookie, csrf }
}

async fn authed_post(addr: SocketAddr, sess: &SessionCreds, path: &str, body: &Value) -> HttpResp {
    let origin = format!("http://127.0.0.1:{}", addr.port());
    let payload = serde_json::to_vec(body).unwrap();
    http_raw(
        addr,
        "POST",
        path,
        vec![
            ("Origin", origin),
            ("Content-Type", "application/json".to_string()),
            ("Cookie", sess.cookie.clone()),
            ("X-CSRF-Token", sess.csrf.clone()),
        ],
        Some(&payload),
    )
    .await
}

async fn get_json(addr: SocketAddr, path: &str) -> HttpResp {
    http_raw(addr, "GET", path, vec![], None).await
}

fn base_trading_config(include_cost: bool, include_gap: bool) -> ManualTradingConfig {
    let root = repo_root();
    let rules =
        load_tier1_master_rules_v2(&root.join("config/master_rules.tier1_exploratory_v0_2.toml"))
            .expect("load rules");
    let instrument_specs =
        load_instrument_specs_toml(&root.join("config/instrument_specs.exness_fx_major_v0_1.toml"))
            .expect("load specs");
    let volume_max_by_instrument = load_instrument_volume_limits_toml(
        &root.join("config/instrument_specs.exness_fx_major_v0_1.toml"),
    )
    .expect("load volume limits");
    let cost_models = if include_cost {
        let cm = load_cost_model(&root.join("config/cost_model.fx_exploratory_v0_1.toml"))
            .expect("load cost model");
        load_cost_models_for_instruments(cm, &["EURUSD".to_string(), "GBPUSD".to_string()])
    } else {
        BTreeMap::new()
    };
    let gap_profiles = if include_gap {
        vec![
            load_gap_profile_v2(&root.join("config/gap_profile.exness_fx_h1_v0_2.toml"))
                .expect("load gap profile"),
        ]
    } else {
        Vec::new()
    };
    let mut spread_map = BTreeMap::new();
    spread_map.insert("EURUSD".to_string(), dec!(0.00050));
    spread_map.insert("GBPUSD".to_string(), dec!(0.00060));
    let drawdown_limits = DrawdownLimits::from_toml_str(
        "max_daily_drawdown_pct = \"0.05\"\nmax_weekly_drawdown_pct = \"0.08\"\nmax_peak_drawdown_pct = \"0.15\"\n",
    )
    .unwrap();
    ManualTradingConfig {
        account_id: TEST_ACCOUNT_ID.to_string(),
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
        reconcile_interval_override: Some(Duration::from_secs(3600)),
        max_reconcile_age_secs: 600,
        poll_cfg: SubmitOrderConfig::new(Duration::from_millis(5), 5),
        economic_calendar_available: false,
        event_context: default_unknown_event_context(),
    }
}

fn init_db_and_devices(dir: &TempDir) -> (PathBuf, String, String) {
    let db_path = dir.path().join("aiges.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).expect("open fresh DB");
    let tok1 = "devtok-alpha-0000111122223333";
    let tok2 = "devtok-beta-4444555566667777";
    let now = Utc::now();
    add_api_device(
        &mut store,
        "laptop-1",
        "Laptop 1",
        &hash_api_device_token(tok1),
        "owner",
        now,
    )
    .expect("add device 1");
    add_api_device(
        &mut store,
        "phone-2",
        "Phone 2",
        &hash_api_device_token(tok2),
        "owner",
        now,
    )
    .expect("add device 2");
    (db_path, tok1.to_string(), tok2.to_string())
}

fn push_live_quote(server: &RunningTradingServer, clock: &TestClock, bid: Decimal, ask: Decimal) {
    server.engine.quote_feed.set_connected(true, None);
    server.engine.quote_feed.record_quote(LiveQuote {
        instrument: "EURUSD".to_string(),
        bid,
        ask,
        point_digits: 5,
        received_at_utc: clock.now(),
        event_ts_us: Some(clock.now().timestamp_micros()),
    });
}

async fn start_env(
    db_path: PathBuf,
    clock: TestClock,
    broker: MockBroker,
    config: ManualTradingConfig,
) -> RunningTradingServer {
    let _ = fake_creds();
    start_trading_server(
        db_path,
        0,
        None,
        config,
        Arc::new(broker),
        Arc::new(clock),
        None,
        false,
        900,
        28_800,
    )
    .await
    .expect("start trading server")
}

async fn activate_entry(addr: SocketAddr, sess: &SessionCreds) {
    let resp = authed_post(
        addr,
        sess,
        "/v1/entry/activate",
        &json!({ "reason": "siap" }),
    )
    .await;
    assert_eq!(resp.status, 200, "activate failed: {}", resp.body);
    assert_eq!(resp.json()["entry_allowed"], true);
}

struct Env {
    _dir: TempDir,
    db_path: PathBuf,
    clock: TestClock,
    broker: MockBroker,
    srv: RunningTradingServer,
    sess: SessionCreds,
}

async fn mulai() -> Env {
    let dir = TempDir::new().unwrap();
    let (db_path, t1, _) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
    )
    .await;
    let sess = login(srv.addr, &t1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));
    Env {
        _dir: dir,
        db_path,
        clock,
        broker,
        srv,
        sess,
    }
}

async fn pv(env: &Env) -> Value {
    authed_post(
        env.srv.addr,
        &env.sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700"
        }),
    )
    .await
    .json()
}

fn cf(p: &Value, key: &str) -> Value {
    json!({
        "client_request_key": key,
        "preview_id": p["preview_id"],
        "verdict_hash_sha256": p["verdict_hash_sha256"],
        "warnings_hash_sha256": p["warnings_hash_sha256"],
        "acknowledge_warnings": true
    })
}

async fn siklus(env: &Env, n: &str) -> Value {
    env.srv
        .engine
        .run_reconciliation_cycle_serialized(n.into(), "engine".into())
        .await;
    get_json(env.srv.addr, "/v1/account-safety").await.json()
}

fn audit_rows(db_path: &Path) -> Vec<aiges_storage::ApiCommandEventRecord> {
    let store = SqliteMarketStore::open_existing_read_only(db_path).expect("open read-only");
    list_api_command_events(&store).expect("list api command events")
}

async fn open_then_reconcile(env: &Env, key: &str) -> String {
    let p = pv(env).await;
    let r = authed_post(env.srv.addr, &env.sess, "/v1/orders/confirm", &cf(&p, key)).await;
    assert_eq!(r.status, 200, "open failed: {}", r.body);
    let pid = r.json()["broker_position_id"].as_str().unwrap().to_string();
    let safety = siklus(env, "c1").await;
    assert_eq!(safety["entry_allowed"], true);
    pid
}

// ── Criterion 1: 21 disconnect cases (7 points x confirm/close/tighten) ─────

#[derive(Clone, Copy, Debug)]
enum DisconnectPoint {
    BeforeRecord,
    AfterRecord,
    AfterToken,
    BrokerProcessing,
    AfterAccepted,
    BeforeResponse,
    AfterResponse,
}

const ALL_POINTS: [DisconnectPoint; 7] = [
    DisconnectPoint::BeforeRecord,
    DisconnectPoint::AfterRecord,
    DisconnectPoint::AfterToken,
    DisconnectPoint::BrokerProcessing,
    DisconnectPoint::AfterAccepted,
    DisconnectPoint::BeforeResponse,
    DisconnectPoint::AfterResponse,
];

#[derive(Clone, Copy, Debug)]
enum Operation {
    Confirm,
    Close,
    Tighten,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn poc_disconnect_matrix_21_cases_one_broker_call_and_command_record() {
    for op in [Operation::Confirm, Operation::Close, Operation::Tighten] {
        for point in ALL_POINTS {
            run_disconnect_case(op, point).await;
        }
    }
}

async fn run_disconnect_case(op: Operation, point: DisconnectPoint) {
    let env = mulai().await;
    let key = format!(
        "k-{}-{}",
        match op {
            Operation::Confirm => "cf",
            Operation::Close => "cl",
            Operation::Tighten => "tg",
        },
        format!("{point:?}").to_ascii_lowercase()
    );
    let (path, body, label, expected_field, expected_value) = match op {
        Operation::Confirm => {
            let p = pv(&env).await;
            (
                "/v1/orders/confirm",
                cf(&p, &key),
                "POST /v1/orders/confirm",
                "state",
                "FILLED",
            )
        }
        Operation::Close => {
            env.broker.seed_open_position(
                "pos-close",
                "sl-close",
                "EURUSD",
                Side::Buy,
                dec!(0.01),
                dec!(1.10000),
                Some(dec!(1.09700)),
            );
            (
                "/v1/positions/pos-close/close",
                json!({ "client_request_key": key }),
                "POST /v1/positions/{id}/close",
                "state",
                "CLOSED",
            )
        }
        Operation::Tighten => {
            env.broker.seed_open_position(
                "pos-tighten",
                "sl-tighten",
                "EURUSD",
                Side::Buy,
                dec!(0.01),
                dec!(1.10000),
                Some(dec!(1.09700)),
            );
            (
                "/v1/positions/pos-tighten/tighten-stop",
                json!({ "client_request_key": key, "new_stop_loss": "1.09800" }),
                "POST /v1/positions/{id}/tighten-stop",
                "status",
                "confirmed",
            )
        }
    };

    let hook_gate = Arc::new(Gate::new());
    let broker_gate = match op {
        Operation::Confirm => Arc::clone(&env.broker.open_gate),
        Operation::Close => Arc::clone(&env.broker.close_gate),
        Operation::Tighten => Arc::clone(&env.broker.tighten_gate),
    };
    let stage = match point {
        DisconnectPoint::BeforeRecord => Some(ManualStage::BeforeRecord),
        DisconnectPoint::AfterRecord => Some(ManualStage::AfterRecord),
        DisconnectPoint::AfterToken => Some(ManualStage::AfterToken),
        DisconnectPoint::BrokerProcessing => None,
        DisconnectPoint::AfterAccepted => Some(ManualStage::AfterAccepted),
        DisconnectPoint::BeforeResponse => Some(ManualStage::BeforeResponse),
        DisconnectPoint::AfterResponse => None,
    };
    if let Some(target) = stage {
        hook_gate.activate();
        env.srv.engine.set_stage_hook(Some(Arc::new(StageHook {
            target,
            gate: Arc::clone(&hook_gate),
        })));
    }
    if matches!(point, DisconnectPoint::BrokerProcessing) {
        broker_gate.activate();
    }

    if matches!(point, DisconnectPoint::AfterResponse) {
        let first = authed_post(env.srv.addr, &env.sess, path, &body).await;
        assert_eq!(first.status, 200, "{op:?}/{point:?}: {}", first.body);
        assert_eq!(first.json()[expected_field], expected_value);
        env.srv.engine.set_stage_hook(None);
    } else {
        let stream = send_request_and_leave_open(env.srv.addr, path, &env.sess, &body).await;
        if let Some(target) = stage {
            if target == ManualStage::BeforeRecord {
                // Before record hook fires inside the blocking task.
                hook_gate.wait_entered(Duration::from_secs(5));
            } else {
                hook_gate.wait_entered(Duration::from_secs(5));
            }
        } else {
            broker_gate.wait_entered(Duration::from_secs(5));
        }
        // Simulate phone connection dropping while the leader is mid-flight.
        drop(stream);
        tokio::time::sleep(Duration::from_millis(80)).await;

        // Retry with the SAME key while the leader is still blocked: it must wait as a
        // follower and never start a second broker call or a second leader.
        let addr = env.srv.addr;
        let sess = SessionCreds {
            cookie: env.sess.cookie.clone(),
            csrf: env.sess.csrf.clone(),
        };
        let path_owned = path.to_string();
        let body_clone = body.clone();
        let retry_task =
            tokio::spawn(async move { authed_post(addr, &sess, &path_owned, &body_clone).await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        let calls_before_release = match op {
            Operation::Confirm => env.broker.open_calls.load(Ordering::SeqCst),
            Operation::Close => env.broker.close_calls.load(Ordering::SeqCst),
            Operation::Tighten => env.broker.tighten_calls.load(Ordering::SeqCst),
        };
        let expected_before_release = match point {
            DisconnectPoint::BeforeRecord
            | DisconnectPoint::AfterRecord
            | DisconnectPoint::AfterToken => 0,
            _ => 1,
        };
        assert_eq!(
            calls_before_release, expected_before_release,
            "{op:?}/{point:?}: broker calls while leader still in-flight"
        );

        if stage.is_some() {
            hook_gate.release();
        } else {
            broker_gate.release();
        }
        env.srv.engine.set_stage_hook(None);
        let retry = retry_task.await.unwrap();
        assert_eq!(retry.status, 200, "{op:?}/{point:?}: {}", retry.body);
        assert_eq!(
            retry.json()[expected_field],
            expected_value,
            "{op:?}/{point:?}: {}",
            retry.body
        );
    }

    // Retry with the SAME key after completion must replay the real result without restart.
    let retry = authed_post(env.srv.addr, &env.sess, path, &body).await;
    assert_eq!(retry.status, 200, "{op:?}/{point:?}: {}", retry.body);
    assert_eq!(
        retry.json()[expected_field],
        expected_value,
        "{op:?}/{point:?}: {}",
        retry.body
    );

    match op {
        Operation::Confirm => {
            assert_eq!(env.broker.open_calls.load(Ordering::SeqCst), 1);
            assert_eq!(env.broker.recorded_opens().len(), 1);
        }
        Operation::Close => {
            assert_eq!(env.broker.close_calls.load(Ordering::SeqCst), 1);
            assert_eq!(env.broker.recorded_closes().len(), 1);
        }
        Operation::Tighten => {
            assert_eq!(env.broker.tighten_calls.load(Ordering::SeqCst), 1);
            assert_eq!(env.broker.recorded_tightens().len(), 1);
        }
    }

    // Command record exists in api_command_events even when the client disconnected.
    let rows = audit_rows(&env.db_path);
    assert!(
        rows.iter()
            .any(|e| e.command == label && e.result == "accepted"),
        "{op:?}/{point:?}: missing command record; rows={rows:?}"
    );

    // Durable request record exists.
    let store = SqliteMarketStore::open(&env.db_path).unwrap();
    match op {
        Operation::Confirm => {
            let oid = derive_order_id_from_key(TEST_ACCOUNT_ID, &key);
            assert!(store.get_order_request(&oid).unwrap().is_some());
            let evidence = store.get_order_assessment_evidence(&oid).unwrap();
            assert!(evidence.is_some(), "missing raw assessment evidence");
        }
        Operation::Close => {
            let cid = derive_close_id_from_key(TEST_ACCOUNT_ID, &key);
            assert!(store.get_position_close_request(&cid).unwrap().is_some());
        }
        Operation::Tighten => {
            let changes = store
                .list_position_stop_loss_changes_for_key(TEST_ACCOUNT_ID, &key)
                .unwrap();
            assert!(changes.len() >= 2, "expected REQUESTED + final row");
            assert_eq!(
                changes.last().unwrap().state,
                StopLossChangeState::Confirmed
            );
        }
    }
    env.srv.shutdown().await;
}

// ── Criterion 2: auditor S1/S2/S3 equivalents ──────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn s1_retry_same_key_returns_filled_with_one_broker_request() {
    let env = mulai().await;
    env.broker.open_gate.activate();
    let p = pv(&env).await;
    let body = cf(&p, "s1-putus-sinyal-01");
    let stream =
        send_request_and_leave_open(env.srv.addr, "/v1/orders/confirm", &env.sess, &body).await;
    env.broker.open_gate.wait_entered(Duration::from_secs(5));
    drop(stream);
    tokio::time::sleep(Duration::from_millis(80)).await;
    env.broker.open_gate.release();
    let mut ok = None;
    for _ in 0..100 {
        let r = authed_post(env.srv.addr, &env.sess, "/v1/orders/confirm", &body).await;
        if r.status == 200 {
            ok = Some(r);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let ok = ok.expect("retry must succeed");
    assert_eq!(ok.json()["state"], "FILLED");
    assert_eq!(env.broker.open_calls.load(Ordering::SeqCst), 1);
    env.srv.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn s2_tighten_keeps_reconciliation_clean_and_entry_allowed() {
    let env = mulai().await;
    let pid = open_then_reconcile(&env, "s2-buka-01").await;
    let r = authed_post(
        env.srv.addr,
        &env.sess,
        &format!("/v1/positions/{pid}/tighten-stop"),
        &json!({ "client_request_key": "s2-ketat-01", "new_stop_loss": "1.09800" }),
    )
    .await;
    assert_eq!(r.status, 200, "tighten: {}", r.body);
    assert_eq!(r.json()["status"], "confirmed");
    let safety = siklus(&env, "c2").await;
    assert_eq!(safety["entry_allowed"], true, "safety={safety}");
    assert_eq!(safety["latest_reconciliation_status"], "CLEAN");
    env.srv.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn s3_ten_of_ten_confirm_when_equity_moves_one_cent() {
    let env = mulai().await;
    open_then_reconcile(&env, "s3-buka-01").await;
    let mut ok = 0;
    for i in 0..10 {
        env.broker.set_equity(dec!(10_000) + Decimal::new(i, 2));
        push_live_quote(&env.srv, &env.clock, dec!(1.10000), dec!(1.10020));
        let p = pv(&env).await;
        env.broker.set_equity(dec!(10_000) + Decimal::new(i + 1, 2));
        let r = authed_post(
            env.srv.addr,
            &env.sess,
            "/v1/orders/confirm",
            &cf(&p, &format!("s3-kedua-{i:03}")),
        )
        .await;
        if r.status == 200 {
            ok += 1;
        }
    }
    assert_eq!(ok, 10, "expected 10/10 successes, got {ok}");
    env.srv.shutdown().await;
}

// ── Criterion 3: displayed number changes by 0.01 -> 409 ───────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn display_number_change_of_001_causes_409_repreview() {
    let env = mulai().await;
    let p1 = pv(&env).await;
    let pct_before = p1["sl_loss_pct_equity"].as_str().unwrap().to_string();
    // Pick an equity that moves the displayed percentage by exactly 0.01.
    let mut chosen: Option<(Decimal, String)> = None;
    for step in 1..=300 {
        let eq = Decimal::from(step * 50);
        env.broker.set_equity(eq);
        push_live_quote(&env.srv, &env.clock, dec!(1.10000), dec!(1.10020));
        let p2 = pv(&env).await;
        let Some(pct_after) = p2["sl_loss_pct_equity"].as_str().map(str::to_string) else {
            continue;
        };
        let diff =
            (pct_after.parse::<Decimal>().unwrap() - pct_before.parse::<Decimal>().unwrap()).abs();
        if diff == dec!(0.01) {
            chosen = Some((eq, pct_after));
            break;
        }
    }
    let (eq, pct_after) = chosen.unwrap_or_else(|| {
        panic!("found equity producing 0.01 display change; p1={p1}");
    });
    env.broker.set_equity(eq);
    push_live_quote(&env.srv, &env.clock, dec!(1.10000), dec!(1.10020));
    let r = authed_post(
        env.srv.addr,
        &env.sess,
        "/v1/orders/confirm",
        &cf(&p1, "tampil-001-aa"),
    )
    .await;
    assert_eq!(r.status, 409, "expected 409, got {} {}", r.status, r.body);
    assert_eq!(r.json()["error"], "preview_changed_repreview_required");
    assert_ne!(pct_before, pct_after);
    assert_eq!(env.broker.open_calls.load(Ordering::SeqCst), 0);
    env.srv.shutdown().await;
}

// ── Criterion 4: external SL widening/removal after AIGES tighten ──────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn external_sl_widen_or_remove_after_tighten_is_detected() {
    for remove in [false, true] {
        let env = mulai().await;
        let pid = open_then_reconcile(&env, "ext-buka-01").await;
        let r = authed_post(
            env.srv.addr,
            &env.sess,
            &format!("/v1/positions/{pid}/tighten-stop"),
            &json!({ "client_request_key": "ext-ketat-01", "new_stop_loss": "1.09800" }),
        )
        .await;
        assert_eq!(r.status, 200, "tighten: {}", r.body);
        let safety = siklus(&env, "c2").await;
        assert_eq!(safety["entry_allowed"], true, "after tighten: {safety}");

        if remove {
            env.broker.set_external_stop_loss(&pid, None);
        } else {
            // Widen externally from 1.09800 back to 1.09600.
            env.broker.set_external_stop_loss(&pid, Some(dec!(1.09600)));
        }
        let safety = siklus(&env, "c3").await;
        assert_eq!(
            safety["entry_allowed"], false,
            "external change (remove={remove}) must block entry: {safety}"
        );
        let status = safety["latest_reconciliation_status"]
            .as_str()
            .unwrap_or("");
        let ks_active = safety["kill_switch"]["effective_active"]
            .as_bool()
            .unwrap_or(false);
        assert!(
            status == "MISMATCH" || ks_active,
            "expected MISMATCH or kill switch alarm (remove={remove}): {safety}"
        );
        env.srv.shutdown().await;
    }
}

// ── Criterion 5: A4 and A5 ─────────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a4_token_rejection_after_order_recorded_writes_rejected() {
    let env = mulai().await;
    let p = pv(&env).await;
    let gate = Arc::new(Gate::new());
    gate.activate();
    env.srv.engine.set_stage_hook(Some(Arc::new(StageHook {
        target: ManualStage::AfterRecord,
        gate: Arc::clone(&gate),
    })));
    let body = cf(&p, "a4-token-reject-01");
    let addr = env.srv.addr;
    let sess_cookie = env.sess.cookie.clone();
    let sess_csrf = env.sess.csrf.clone();
    let body_clone = body.clone();
    let confirm_task = tokio::spawn(async move {
        let sess = SessionCreds {
            cookie: sess_cookie,
            csrf: sess_csrf,
        };
        authed_post(addr, &sess, "/v1/orders/confirm", &body_clone).await
    });
    gate.wait_entered(Duration::from_secs(5));
    // Activate kill switch AFTER order_requests row exists and BEFORE token issuance.
    let ks = authed_post(
        env.srv.addr,
        &env.sess,
        "/v1/kill-switch/activate",
        &json!({ "scope": TEST_ACCOUNT_ID, "reason": "a4 test" }),
    )
    .await;
    assert_eq!(ks.status, 200, "kill switch: {}", ks.body);
    gate.release();
    let first = confirm_task.await.unwrap();
    assert_eq!(first.status, 409, "first response: {}", first.body);
    env.srv.engine.set_stage_hook(None);

    let retry = authed_post(env.srv.addr, &env.sess, "/v1/orders/confirm", &body).await;
    assert_eq!(retry.status, 200, "retry: {}", retry.body);
    let j = retry.json();
    assert_eq!(
        j["state"],
        "REJECTED",
        "retry body: {retry_body}",
        retry_body = retry.body
    );
    assert_eq!(j["replayed"], true);
    assert_eq!(j["reason_code"], "token_issue_rejected");

    let store = SqliteMarketStore::open(&env.db_path).unwrap();
    let oid = derive_order_id_from_key(TEST_ACCOUNT_ID, "a4-token-reject-01");
    let state = store.current_order_state(&oid).unwrap();
    assert_eq!(state, Some(aiges_domain::OrderLifecycleState::Rejected));
    let ev = store.latest_order_event(&oid).unwrap().unwrap();
    assert_eq!(ev.reason_code, "token_issue_rejected");
    assert_eq!(env.broker.open_calls.load(Ordering::SeqCst), 0);
    env.srv.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a5_expired_previews_are_pruned_when_new_preview_inserted() {
    let env = mulai().await;
    let _p1 = pv(&env).await;
    assert_eq!(env.srv.engine.previews.len(), 1);
    env.clock.advance(31);
    push_live_quote(&env.srv, &env.clock, dec!(1.10000), dec!(1.10020));
    let _p2 = pv(&env).await;
    assert_eq!(
        env.srv.engine.previews.len(),
        1,
        "expired preview must be discarded when inserting a new one"
    );
    env.srv.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a5_volume_max_comes_from_spec_and_missing_max_rejects() {
    let env = mulai().await;
    let too_big = authed_post(
        env.srv.addr,
        &env.sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "201",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700"
        }),
    )
    .await
    .json();
    assert_eq!(too_big["decision"], "rejected");
    let rejections = too_big["rejections"].as_array().unwrap();
    assert!(
        rejections.iter().any(|r| r["message"]
            .as_str()
            .unwrap_or("")
            .contains("melebihi volume maksimum spesifikasi")),
        "expected max volume rejection: {rejections:?}"
    );
    env.srv.shutdown().await;

    // Missing maximum in the specification => rejected with a readable reason.
    let dir = TempDir::new().unwrap();
    let (db_path, t1, _) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let mut cfg = base_trading_config(true, true);
    cfg.volume_max_by_instrument.clear();
    let srv = start_env(db_path, clock.clone(), broker, cfg).await;
    let sess = login(srv.addr, &t1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));
    let missing = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700"
        }),
    )
    .await
    .json();
    assert_eq!(missing["decision"], "rejected");
    let rejections = missing["rejections"].as_array().unwrap();
    assert!(
        rejections.iter().any(|r| r["message"]
            .as_str()
            .unwrap_or("")
            .contains("tidak tersedia di spesifikasi")),
        "expected missing max rejection: {rejections:?}"
    );
    srv.shutdown().await;
}

// ── Criterion 1/A1: panicking leader releases inflight entry via Drop guard ─

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a1_panicking_leader_releases_inflight_and_retry_succeeds() {
    let env = mulai().await;
    let p = pv(&env).await;
    let body = cf(&p, "panic-leader-01");
    env.srv.engine.set_stage_hook(Some(Arc::new(PanicHook {
        target: ManualStage::BeforeResponse,
    })));
    let first = authed_post(env.srv.addr, &env.sess, "/v1/orders/confirm", &body).await;
    assert_eq!(first.status, 500, "first body: {}", first.body);
    env.srv.engine.set_stage_hook(None);

    let retry = authed_post(env.srv.addr, &env.sess, "/v1/orders/confirm", &body).await;
    assert_eq!(retry.status, 200, "retry body: {}", retry.body);
    assert_eq!(
        retry.json()["state"],
        "FILLED",
        "retry body: {}",
        retry.body
    );
    assert_eq!(
        env.broker.open_calls.load(Ordering::SeqCst),
        1,
        "panic must not cause a second broker open"
    );
    env.srv.shutdown().await;
}

// ── Criterion 2/A2: uncertain tighten resolved from broker snapshot ────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a2_uncertain_tighten_resolves_from_broker_snapshot() {
    for (mode, expect_state, expect_confirmed_sl) in [
        (
            TightenMode::UnknownNoApply,
            StopLossChangeState::Rejected,
            None,
        ),
        (
            TightenMode::UnknownApplied,
            StopLossChangeState::Confirmed,
            Some(dec!(1.09800)),
        ),
    ] {
        let env = mulai().await;
        let pid = open_then_reconcile(&env, "unc-buka-01").await;
        env.broker.set_tighten_mode(mode);
        let r = authed_post(
            env.srv.addr,
            &env.sess,
            &format!("/v1/positions/{pid}/tighten-stop"),
            &json!({ "client_request_key": "unc-ketat-01", "new_stop_loss": "1.09800" }),
        )
        .await;
        assert_eq!(r.status, 200, "mode {mode:?}: {}", r.body);
        assert_eq!(r.json()["status"], "unknown", "mode {mode:?}: {}", r.body);

        let store = SqliteMarketStore::open(&env.db_path).unwrap();
        let rows = store
            .list_position_stop_loss_changes_for_key(TEST_ACCOUNT_ID, "unc-ketat-01")
            .unwrap();
        assert_eq!(
            rows.last().unwrap().state,
            StopLossChangeState::Uncertain,
            "mode {mode:?}"
        );
        drop(store);

        let safety = siklus(&env, "c2").await;
        if mode == TightenMode::UnknownNoApply {
            // P21-04-FIX2 A9: before 30s, unchanged broker SL stays UNCERTAIN and blocks entry.
            assert_eq!(
                safety["latest_reconciliation_status"], "MISMATCH",
                "mode {mode:?} before 30s: {safety}"
            );
            assert_eq!(
                safety["entry_allowed"], false,
                "mode {mode:?} before 30s: {safety}"
            );
            let store = SqliteMarketStore::open(&env.db_path).unwrap();
            let rows = store
                .list_position_stop_loss_changes_for_key(TEST_ACCOUNT_ID, "unc-ketat-01")
                .unwrap();
            assert_eq!(
                rows.last().unwrap().state,
                StopLossChangeState::Uncertain,
                "mode {mode:?} before 30s: rows={rows:?}"
            );
            drop(store);

            env.clock.advance(PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS);
            let safety_after = siklus(&env, "c3").await;
            assert_eq!(
                safety_after["latest_reconciliation_status"], "CLEAN",
                "mode {mode:?} at 30s: {safety_after}"
            );
            assert_eq!(
                safety_after["entry_allowed"], true,
                "mode {mode:?} at 30s: {safety_after}"
            );
        } else {
            assert_eq!(
                safety["latest_reconciliation_status"], "CLEAN",
                "mode {mode:?}: {safety}"
            );
            assert_eq!(safety["entry_allowed"], true, "mode {mode:?}: {safety}");
        }

        let store = SqliteMarketStore::open(&env.db_path).unwrap();
        let rows = store
            .list_position_stop_loss_changes_for_key(TEST_ACCOUNT_ID, "unc-ketat-01")
            .unwrap();
        assert_eq!(
            rows.last().unwrap().state,
            expect_state,
            "mode {mode:?}: rows={rows:?}"
        );
        let latest = store
            .latest_confirmed_stop_loss_change(TEST_ACCOUNT_ID, &pid)
            .unwrap();
        assert_eq!(
            latest.map(|c| c.requested_stop_loss),
            expect_confirmed_sl,
            "mode {mode:?}"
        );
        env.srv.shutdown().await;
    }
}

// ── Criterion 3/A3: a new warning alone (same displayed verdict) is 409 ────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a3_new_warning_only_change_causes_409() {
    let env = mulai().await;
    env.broker.set_equity(dec!(1_000_000));
    push_live_quote(&env.srv, &env.clock, dec!(1.10000), dec!(1.10020));
    let p1 = pv(&env).await;
    assert_eq!(p1["decision"], "allowed", "p1={p1}");

    // Add an open position without SL: this adds the OpenPositionSlMissing warning
    // while every displayed verdict number stays the same at 1,000,000 equity.
    env.broker.seed_open_position(
        "pos-nosl",
        "sl-none",
        "EURUSD",
        Side::Buy,
        dec!(0.01),
        dec!(1.10000),
        None,
    );
    push_live_quote(&env.srv, &env.clock, dec!(1.10000), dec!(1.10020));
    let p2 = pv(&env).await;
    assert_eq!(p2["decision"], "allowed", "p2={p2}");
    assert_eq!(
        p2["verdict_hash_sha256"], p1["verdict_hash_sha256"],
        "displayed verdict must not change; p1={p1} p2={p2}"
    );
    assert_ne!(
        p2["warnings_hash_sha256"], p1["warnings_hash_sha256"],
        "warnings must change; p1={p1} p2={p2}"
    );

    let r = authed_post(
        env.srv.addr,
        &env.sess,
        "/v1/orders/confirm",
        &cf(&p1, "warn-only-01"),
    )
    .await;
    assert_eq!(r.status, 409, "expected 409, got {} {}", r.status, r.body);
    assert_eq!(r.json()["error"], "preview_changed_repreview_required");
    assert_eq!(env.broker.open_calls.load(Ordering::SeqCst), 0);
    env.srv.shutdown().await;
}

// Keep imports that some configurations may not touch explicit.
#[allow(dead_code)]
fn _keep(_: Option<OrderDirection>) {}
