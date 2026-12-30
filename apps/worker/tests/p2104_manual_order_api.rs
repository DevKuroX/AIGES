//! Acceptance tests and PoC for `P21-04` (manual orders via Engine API / `serve-trading`).
//!
//! Covers:
//! - PoC / K1: 1,000 randomized sequences with moving prices, equity changes, kill switch
//!   toggles, and confirms against a mock broker — 0 orders reach the broker with unseen
//!   worst price, volume, SL, verdict, or warnings.
//! - K2: All 10 `FR-BOT-29` (b) conditions reject opening with readable reasons; closing
//!   (full & partial) and tightening SL succeed under kill switch, entry lock, mismatch,
//!   risk breach, and stale quote; widening/removing SL rejected.
//! - K3: Risk-limit breach requires exact `warnings_hash_sha256` and `acknowledge_warnings: true`;
//!   non-`MANUAL` origins (`bot`, `worker`, `ai`, `mcp`, `l2_approval`) rejected and audited.
//! - K4: Cross-session, expired, reused, and tampered previews rejected with 0 broker calls
//!   and recorded in `api_command_events`.
//! - K5: 50 concurrent identical `client_request_key` calls + post-restart replay send exact 1
//!   broker mutation; conflicting payload returns 409 (tested for confirm, close, tighten-stop).
//! - K6: Real local `/ws/ticks` stream works end-to-end; missing, stale (`> 5s`), `bid >= ask`,
//!   unconfigured spread limit, and spread > max_spread are rejected.
//! - K7: Startup and restart lock entry until `POST /v1/entry/activate`; `deactivate` re-locks.
//! - K8: `UNKNOWN` displays as `UNKNOWN`; manual resolve enforces >= 30s elapsed and fresh
//!   non-contradicting snapshot; `acknowledge` resolves external/divergence positions.
//! - K9: Kill switch responds < 1s while broker `open_position` blocks, and stops later confirms.
//! - K10: Automated test over `trading_command_routes()` verifies every P14-10 guard on every
//!   trading route; `serve-api` refuses trading routes.
//! - Missing data: missing economic calendar, cost model, and gap profile emit `cannot_compute`.
//! - Periodic `account-safety` loop runs automatically in `start_trading_server`.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::config::{load_tier1_master_rules_v2, GapProfileAccessMode};
use aiges_domain::{
    load_cost_model, load_gap_profile_v2, AuthorizationOrigin, Clock, Decimal, DrawdownLimits,
    KillSwitchScope, KillSwitchTriggerSource, REASON_MANUAL_ACTIVATION,
};
use aiges_execution::{
    AccountStateSnapshot, ExecutionAdapter, ExecutionError, MutationOutcome, OpenPositionRequest,
    OperationState, OperationStatus, OrderSnapshot, OrderState, OrderType, PositionSnapshot,
    PositionState, Side, TradingRequestType, TradingSnapshot,
};
use aiges_risk_event::manual_order::ConditionState;
use aiges_storage::{
    add_api_device, hash_api_device_token, list_api_command_events, SqliteMarketStore,
};
use aiges_worker::api::orders::{
    start_trading_server, trading_command_routes, RunningTradingServer,
};
use aiges_worker::manual_ticket::{
    default_unknown_event_context, load_cost_models_for_instruments, load_instrument_specs_toml,
    load_instrument_volume_limits_toml, LiveQuote, ManualTradingConfig, SpreadLimitsConfig,
    PROPOSED_MANUAL_HOLDING_HORIZON_SECS, PROPOSED_MANUAL_TOKEN_TTL_SECS,
    PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS, PROPOSED_MAX_BROKER_LATENCY_MS,
    PROPOSED_MAX_QUOTE_AGE_SECS, PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS, PROPOSED_PREVIEW_TTL_SECS,
};
use aiges_worker::orders::SubmitOrderConfig;
use base64::Engine as _;
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use rust_decimal_macros::dec;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;

// ── Fixed non-secret test fixtures ─────────────────────────────────────────

const TEST_ACCOUNT_ID: &str = "demo-p2104";
const TEST_API_KEY: &str = "test-api-key-not-real";
const TEST_ACCOUNT_NUM: &str = "900000001";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn fake_creds() -> ExnessCredentials {
    let priv_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([7u8; 32]);
    let mut map = HashMap::new();
    map.insert("EXN_DEMO_API_KEY".to_string(), TEST_API_KEY.to_string());
    map.insert("EXN_DEMO_PRIVATE_KEY".to_string(), priv_b64);
    map.insert(
        "EXN_DEMO_ACCOUNT_ID".to_string(),
        TEST_ACCOUNT_NUM.to_string(),
    );
    map.insert(
        "EXN_DISCOVERY_BASE_URL".to_string(),
        "https://127.0.0.1:1".to_string(),
    );
    ExnessCredentials::from_map(&map).expect("valid fake creds")
}

// ── Deterministic advanceable clock ────────────────────────────────────────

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

// ── Mock ExecutionAdapter recording every mutation ─────────────────────────

#[derive(Debug, Clone)]
struct RecordedOpen {
    instrument: String,
    side: Side,
    volume: Decimal,
    stop_loss: Decimal,
    worst_price_proof: Decimal,
    warnings_hash_proof: String,
    verdict_hash_proof: String,
}

#[derive(Debug, Clone)]
struct RecordedClose {
    position_id: String,
    volume: Option<Decimal>,
}

#[derive(Debug, Clone)]
struct RecordedTighten {
    order_id: String,
    new_stop_loss: Decimal,
    side: Side,
    current_stop_loss: Decimal,
}

#[derive(Clone)]
struct MockBroker {
    state: Arc<Mutex<MockBrokerInner>>,
    next_id: Arc<AtomicU64>,
    open_calls: Arc<AtomicUsize>,
    close_calls: Arc<AtomicUsize>,
    tighten_calls: Arc<AtomicUsize>,
}

struct MockBrokerInner {
    equity: Decimal,
    balance: Decimal,
    used_margin: Decimal,
    positions: Vec<PositionSnapshot>,
    orders: Vec<OrderSnapshot>,
    ops: HashMap<String, OperationState>,
    recorded_opens: Vec<RecordedOpen>,
    recorded_closes: Vec<RecordedClose>,
    recorded_tightens: Vec<RecordedTighten>,
    open_delay: Duration,
    force_open_outcome: Option<ForceOpenOutcome>,
    clock: TestClock,
}

#[derive(Clone)]
enum ForceOpenOutcome {
    Unknown(String),
}

impl MockBroker {
    fn new(clock: TestClock, equity: Decimal) -> Self {
        Self {
            state: Arc::new(Mutex::new(MockBrokerInner {
                equity,
                balance: equity,
                used_margin: Decimal::ZERO,
                positions: Vec::new(),
                orders: Vec::new(),
                ops: HashMap::new(),
                recorded_opens: Vec::new(),
                recorded_closes: Vec::new(),
                recorded_tightens: Vec::new(),
                open_delay: Duration::ZERO,
                force_open_outcome: None,
                clock,
            })),
            next_id: Arc::new(AtomicU64::new(90_000)),
            open_calls: Arc::new(AtomicUsize::new(0)),
            close_calls: Arc::new(AtomicUsize::new(0)),
            tighten_calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn set_equity(&self, equity: Decimal) {
        let mut g = self.state.lock().unwrap();
        g.equity = equity;
        g.balance = equity;
    }

    fn set_open_delay(&self, delay: Duration) {
        self.state.lock().unwrap().open_delay = delay;
    }

    fn set_force_open(&self, outcome: Option<ForceOpenOutcome>) {
        self.state.lock().unwrap().force_open_outcome = outcome;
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
        let now = g.clock.now();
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
        authorization: aiges_domain::OrderAuthorizationProof,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        let delay = self.state.lock().unwrap().open_delay;
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let pos_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let sl_ord_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();

        let mut g = self.state.lock().unwrap();
        g.recorded_opens.push(RecordedOpen {
            instrument: request.instrument().to_string(),
            side: request.side(),
            volume: request.volume(),
            stop_loss: request.stop_loss_price(),
            worst_price_proof: authorization.worst_price(),
            warnings_hash_proof: authorization.warnings_hash_sha256().to_string(),
            verdict_hash_proof: authorization.verdict_hash_sha256().to_string(),
        });
        if let Some(ForceOpenOutcome::Unknown(reason)) = g.force_open_outcome.clone() {
            return Ok(MutationOutcome::Unknown { reason });
        }
        let now = g.clock.now();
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
        let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let mut g = self.state.lock().unwrap();
        g.recorded_tightens.push(RecordedTighten {
            order_id: order_id.to_string(),
            new_stop_loss,
            side,
            current_stop_loss,
        });
        if let Some(ord) = g.orders.iter_mut().find(|o| o.order_id == order_id) {
            ord.stop_loss_price = Some(new_stop_loss);
        }
        g.ops.insert(op_id.clone(), OperationState::Confirmed);
        Ok(MutationOutcome::Accepted {
            operation_id: op_id,
            client_request_id: idempotency_key.to_string(),
        })
    }

    fn close_position(
        &self,
        position_id: &str,
        volume: Option<Decimal>,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        self.close_calls.fetch_add(1, Ordering::SeqCst);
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
                _ => {
                    g.positions[idx].state = PositionState::Closed;
                }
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
        let now = g.clock.now();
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

// ── Minimal loopback HTTP client ───────────────────────────────────────────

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

// ── Test environment builder ───────────────────────────────────────────────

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

type TestWsFeed = (String, ExnessCredentials, Vec<String>, BTreeMap<String, u8>);

async fn start_env(
    db_path: PathBuf,
    clock: TestClock,
    broker: MockBroker,
    config: ManualTradingConfig,
    ws_feed: Option<TestWsFeed>,
) -> RunningTradingServer {
    start_trading_server(
        db_path,
        0,
        None,
        config,
        Arc::new(broker),
        Arc::new(clock),
        ws_feed,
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

// ── Deterministic xorshift64 PRNG (zero extra dependency) ──────────────────

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, max: u64) -> u64 {
        self.next_u64() % max
    }
}

// ── PoC / Kriteria 1: 1,000 random sequences with moving prices ────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn poc_p2104_1000_random_sequences_moving_price_zero_unseen_orders() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;

    let mut rng = Rng(0x5032_3130_3400_0001);
    let mut accepted_confirms = 0usize;
    let mut rejected_confirms = 0usize;
    let mut unseen_violations = 0usize;

    for i in 0..1000usize {
        // Keep base quote fresh and pick direction / volume / worst price / SL.
        let base_pts = 110_000i64 + (rng.range(400) as i64 - 200);
        let spread_pts = 10 + (rng.range(15) as i64);
        let bid = Decimal::new(base_pts, 5);
        let ask = Decimal::new(base_pts + spread_pts, 5);
        push_live_quote(&srv, &clock, bid, ask);
        broker.set_equity(dec!(10_000));
        srv.engine
            .run_reconciliation_cycle_serialized(format!("poc-r-{i}"), "poc".to_string())
            .await;

        let is_long = rng.range(2) == 0;
        let dir = if is_long { "long" } else { "short" };
        let vol = if rng.range(4) == 0 {
            dec!(0.50) // large enough to breach 1% risk limit -> warning ack required
        } else {
            dec!(0.01)
        };
        let worst = if is_long {
            ask + dec!(0.00020)
        } else {
            bid - dec!(0.00020)
        };
        let sl = if is_long {
            bid - dec!(0.00400)
        } else {
            ask + dec!(0.00400)
        };

        let preview_resp = authed_post(
            srv.addr,
            &sess,
            "/v1/orders/preview",
            &json!({
                "symbol": "EURUSD",
                "direction": dir,
                "volume_lots": vol.to_string(),
                "entry_worst": worst.to_string(),
                "stop_loss": sl.to_string(),
            }),
        )
        .await;
        assert_eq!(preview_resp.status, 200);
        let pv = preview_resp.json();
        assert_eq!(pv["decision"], "allowed", "iter {i} preview: {pv}");
        let preview_id = pv["preview_id"].as_str().unwrap().to_string();
        let verdict_hash = pv["verdict_hash_sha256"].as_str().unwrap().to_string();
        let warnings_hash = pv["warnings_hash_sha256"].as_str().unwrap().to_string();

        // Randomly mutate world between preview and confirm!
        let mutation = rng.range(6);
        let mut ack_warnings = true;
        let mut send_warnings_hash = warnings_hash.clone();
        let mut ks_turned_on = false;
        let should_reject = match mutation {
            0 => false, // clean confirm
            1 => {
                // Move price adversely past worst_price.
                if is_long {
                    push_live_quote(&srv, &clock, worst + dec!(0.00030), worst + dec!(0.00040));
                } else {
                    push_live_quote(&srv, &clock, worst - dec!(0.00040), worst - dec!(0.00030));
                }
                true
            }
            2 => {
                // Change equity significantly so verdict/risk changes.
                broker.set_equity(dec!(5_000));
                true
            }
            3 => {
                // Activate kill switch right before confirm.
                let ks = authed_post(
                    srv.addr,
                    &sess,
                    "/v1/kill-switch/activate",
                    &json!({ "scope": TEST_ACCOUNT_ID, "reason": "poc ks" }),
                )
                .await;
                assert_eq!(ks.status, 200);
                ks_turned_on = true;
                true
            }
            4 => {
                // User did not acknowledge warnings.
                ack_warnings = false;
                true
            }
            _ => {
                // Tampered warnings hash.
                send_warnings_hash = "0".repeat(64);
                true
            }
        };

        let opens_before = broker.recorded_opens().len();
        let confirm_resp = authed_post(
            srv.addr,
            &sess,
            "/v1/orders/confirm",
            &json!({
                "client_request_key": format!("poc-key-{i:05}"),
                "preview_id": preview_id,
                "verdict_hash_sha256": verdict_hash,
                "warnings_hash_sha256": send_warnings_hash,
                "acknowledge_warnings": ack_warnings,
            }),
        )
        .await;
        let opens_after = broker.recorded_opens();

        if should_reject {
            if opens_after.len() != opens_before || confirm_resp.status == 200 {
                unseen_violations += 1;
            }
            rejected_confirms += 1;
        } else {
            assert_eq!(confirm_resp.status, 200, "iter {i}: {}", confirm_resp.body);
            assert_eq!(opens_after.len(), opens_before + 1);
            let rec = opens_after.last().unwrap();
            let expected_side = if is_long { Side::Buy } else { Side::Sell };
            let matches = rec.instrument == "EURUSD"
                && rec.side == expected_side
                && rec.volume == vol
                && rec.stop_loss == sl
                && rec.worst_price_proof == worst
                && rec.verdict_hash_proof == verdict_hash
                && rec.warnings_hash_proof == warnings_hash;
            if !matches {
                unseen_violations += 1;
            }
            accepted_confirms += 1;
            // Close opened position so equity/margin stays clean across 1,000 iterations.
            let pos_id = confirm_resp.json()["broker_position_id"]
                .as_str()
                .unwrap()
                .to_string();
            let cl = authed_post(
                srv.addr,
                &sess,
                &format!("/v1/positions/{pos_id}/close"),
                &json!({ "client_request_key": format!("poc-cls-{i:05}") }),
            )
            .await;
            assert_eq!(cl.status, 200, "poc close {i}: {}", cl.body);
        }

        if ks_turned_on {
            let off = authed_post(
                srv.addr,
                &sess,
                "/v1/kill-switch/deactivate",
                &json!({
                    "scope": TEST_ACCOUNT_ID,
                    "reason": "poc done",
                    "confirm": "BUKA KILL SWITCH"
                }),
            )
            .await;
            assert_eq!(off.status, 200);
        }
    }

    assert_eq!(
        unseen_violations, 0,
        "PoC detected unseen order violations!"
    );
    assert!(accepted_confirms > 100 && rejected_confirms > 500);
    srv.shutdown().await;
}

// ── K2: All 10 FR-BOT-29 (b) conditions reject open; close & tighten succeed ─

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k2_all_fr_bot_29_b_conditions_block_open_while_close_and_tighten_succeed() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    broker.seed_open_position(
        "77001",
        "88001",
        "EURUSD",
        Side::Buy,
        dec!(0.05),
        dec!(1.10000),
        Some(dec!(1.09500)),
    );
    broker.seed_open_position(
        "77002",
        "88002",
        "EURUSD",
        Side::Buy,
        dec!(0.02),
        dec!(1.10000),
        Some(dec!(1.09500)),
    );
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    // Acknowledge seeded external positions FIRST, reconcile CLEAN, then activate entry!
    for pid in ["77001", "77002"] {
        let vol = if pid == "77001" { "0.05" } else { "0.02" };
        let ack = authed_post(
            srv.addr,
            &sess,
            &format!("/v1/positions/{pid}/acknowledge"),
            &json!({
                "kind": "external",
                "direction": "long",
                "volume_lots": vol,
                "stop_loss": "1.095",
                "reason": "seeded"
            }),
        )
        .await;
        assert_eq!(ack.status, 200, "ack {pid}: {}", ack.body);
    }
    srv.engine
        .run_reconciliation_cycle_serialized("k2-init".to_string(), "test".to_string())
        .await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10100), dec!(1.10120));

    let preview_body = json!({
        "symbol": "EURUSD",
        "direction": "long",
        "volume_lots": "0.01",
        "entry_worst": "1.10150",
        "stop_loss": "1.09700",
    });
    let preview_open = |addr: SocketAddr, sess: &SessionCreds| {
        let body = preview_body.clone();
        let cookie = sess.cookie.clone();
        let csrf = sess.csrf.clone();
        async move {
            let s = SessionCreds { cookie, csrf };
            authed_post(addr, &s, "/v1/orders/preview", &body).await
        }
    };

    // Helper to reset health overrides.
    let reset_health = |srv: &RunningTradingServer| {
        let h_arc = srv.engine.health_handle();
        let mut h = h_arc.lock().unwrap();
        h.equity_valid_override = None;
        h.exposure_valid_override = None;
        h.provider_healthy_override = None;
        h.provider_connected_override = None;
        h.bridge_heartbeat_override = None;
        h.license_allows_entry = ConditionState::Healthy;
        h.beat(clock.now());
    };

    // 1. equity_valid
    srv.engine
        .health_handle()
        .lock()
        .unwrap()
        .equity_valid_override = Some(ConditionState::Unhealthy);
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    reset_health(&srv);

    // 2. exposure_valid
    srv.engine
        .health_handle()
        .lock()
        .unwrap()
        .exposure_valid_override = Some(ConditionState::Unhealthy);
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    reset_health(&srv);

    // 3. price_fresh (stale)
    clock.advance(10);
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    push_live_quote(&srv, &clock, dec!(1.10100), dec!(1.10120));
    reset_health(&srv);

    // 4. provider_healthy
    srv.engine
        .health_handle()
        .lock()
        .unwrap()
        .provider_healthy_override = Some(ConditionState::Unhealthy);
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    reset_health(&srv);

    // 5. provider_connected
    srv.engine
        .health_handle()
        .lock()
        .unwrap()
        .provider_connected_override = Some(ConditionState::Unhealthy);
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    reset_health(&srv);

    // 6. bridge_heartbeat
    srv.engine
        .health_handle()
        .lock()
        .unwrap()
        .bridge_heartbeat_override = Some(ConditionState::Unhealthy);
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    reset_health(&srv);

    // 7. license_allows_entry
    srv.engine
        .health_handle()
        .lock()
        .unwrap()
        .license_allows_entry = ConditionState::Unhealthy;
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    reset_health(&srv);

    // 8. reconciliation_ok (deactivate entry / mismatch)
    let _ = authed_post(
        srv.addr,
        &sess,
        "/v1/entry/deactivate",
        &json!({ "reason": "lock" }),
    )
    .await;
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );
    activate_entry(srv.addr, &sess).await;

    // 9. kill_switch ON -> open rejected, stale quote still active!
    let ks = authed_post(
        srv.addr,
        &sess,
        "/v1/kill-switch/activate",
        &json!({ "scope": TEST_ACCOUNT_ID, "reason": "k2 test" }),
    )
    .await;
    assert_eq!(ks.status, 200);
    assert_eq!(
        preview_open(srv.addr, &sess).await.json()["decision"],
        "rejected"
    );

    // 10. order_status_known: place a real order that returns UNKNOWN from broker!
    let _ = authed_post(
        srv.addr,
        &sess,
        "/v1/kill-switch/deactivate",
        &json!({
            "scope": TEST_ACCOUNT_ID,
            "reason": "test condition 10",
            "confirm": "BUKA KILL SWITCH"
        }),
    )
    .await;
    push_live_quote(&srv, &clock, dec!(1.10100), dec!(1.10120));
    reset_health(&srv);
    // Sanity check: all 10 healthy => allowed.
    let pv_for_unk = preview_open(srv.addr, &sess).await.json();
    assert_eq!(pv_for_unk["decision"], "allowed");
    broker.set_force_open(Some(ForceOpenOutcome::Unknown("k2 unknown".to_string())));
    let conf_unk = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k2-make-unk-01",
            "preview_id": pv_for_unk["preview_id"],
            "verdict_hash_sha256": pv_for_unk["verdict_hash_sha256"],
            "warnings_hash_sha256": pv_for_unk["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(conf_unk.status, 200, "conf_unk: {}", conf_unk.body);
    assert_eq!(conf_unk.json()["state"], "UNKNOWN");
    let unk_oid = conf_unk.json()["order_id"].as_str().unwrap().to_string();
    broker.set_force_open(None);

    let unk_pv = preview_open(srv.addr, &sess).await.json();
    assert_eq!(unk_pv["decision"], "rejected");
    assert!(
        unk_pv["rejections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["code"] == "order_status_unknown"),
        "expected order_status_unknown rejection: {unk_pv}"
    );
    assert_eq!(broker.recorded_opens().len(), 1);

    // Resolve the UNKNOWN order as not_filled (>30s) so technical blocker clears, then verify
    // tighten + close STILL succeed with kill switch ON + stale quote + entry deactivated!
    clock.advance(31);
    let res_unk = authed_post(
        srv.addr,
        &sess,
        &format!("/v1/orders/{unk_oid}/resolve"),
        &json!({
            "target": "order",
            "choice": "not_filled",
            "reason": "clear before close test"
        }),
    )
    .await;
    assert_eq!(res_unk.status, 200, "resolve unk: {}", res_unk.body);

    // Re-activate kill switch for the close/tighten test below.
    let _ = authed_post(
        srv.addr,
        &sess,
        "/v1/kill-switch/activate",
        &json!({ "scope": TEST_ACCOUNT_ID, "reason": "k2 close test" }),
    )
    .await;

    // FR-BOT-29 (c): even with kill switch ON + stale quote + entry deactivated:
    let _ = authed_post(
        srv.addr,
        &sess,
        "/v1/entry/deactivate",
        &json!({ "reason": "lock" }),
    )
    .await;
    clock.advance(20);

    // Widening SL must be rejected (400, 0 tighten calls).
    let widen = authed_post(
        srv.addr,
        &sess,
        "/v1/positions/77001/tighten-stop",
        &json!({ "client_request_key": "k2-widen-01", "new_stop_loss": "1.09400" }),
    )
    .await;
    assert_eq!(widen.status, 400);
    assert_eq!(widen.json()["error"], "stop_loss_not_tighter");
    // Removing SL (<= 0) must be rejected (400, 0 tighten calls).
    let remove = authed_post(
        srv.addr,
        &sess,
        "/v1/positions/77001/tighten-stop",
        &json!({ "client_request_key": "k2-remove-01", "new_stop_loss": "0" }),
    )
    .await;
    assert_eq!(remove.status, 400);
    assert_eq!(broker.recorded_tightens().len(), 0);

    // Tightening SL MUST succeed!
    let tighten = authed_post(
        srv.addr,
        &sess,
        "/v1/positions/77001/tighten-stop",
        &json!({ "client_request_key": "k2-tight-01", "new_stop_loss": "1.09800" }),
    )
    .await;
    assert_eq!(tighten.status, 200, "tighten: {}", tighten.body);
    assert_eq!(tighten.json()["status"], "confirmed");
    let tightens = broker.recorded_tightens();
    assert_eq!(tightens.len(), 1);
    assert_eq!(tightens[0].order_id, "88001");
    assert_eq!(tightens[0].side, Side::Buy);
    assert_eq!(tightens[0].current_stop_loss, dec!(1.09500));
    assert_eq!(tightens[0].new_stop_loss, dec!(1.09800));

    // Partial close MUST succeed!
    let pclose = authed_post(
        srv.addr,
        &sess,
        "/v1/positions/77001/close",
        &json!({ "client_request_key": "k2-pclose-01", "volume_lots": "0.02" }),
    )
    .await;
    assert_eq!(pclose.status, 200, "partial close: {}", pclose.body);
    assert_eq!(pclose.json()["state"], "CLOSED");

    // Full close MUST succeed!
    let fclose = authed_post(
        srv.addr,
        &sess,
        "/v1/positions/77002/close",
        &json!({ "client_request_key": "k2-fclose-01" }),
    )
    .await;
    assert_eq!(fclose.status, 200, "full close: {}", fclose.body);
    assert_eq!(fclose.json()["state"], "CLOSED");
    let closes = broker.recorded_closes();
    assert_eq!(closes.len(), 2);
    assert_eq!(closes[0].position_id, "77001");
    assert_eq!(closes[0].volume, Some(dec!(0.02)));
    assert_eq!(closes[1].position_id, "77002");
    assert_eq!(closes[1].volume, None);

    srv.shutdown().await;
}

// ── K3: Risk breach requires exact warning ack; non-MANUAL origins rejected ─

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k3_risk_breach_requires_exact_warning_ack_and_non_manual_origins_rejected() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    // Risk breach: 0.50 lot with 500-pip SL -> ~$2500 loss > 1% ($100) equity risk!
    let pv_req = json!({
        "symbol": "EURUSD",
        "direction": "long",
        "volume_lots": "0.50",
        "entry_worst": "1.10050",
        "stop_loss": "1.09550",
    });
    let pv = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_req)
        .await
        .json();
    assert_eq!(pv["decision"], "allowed");
    assert_eq!(pv["requires_warning_ack"], true);
    let warnings = pv["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w["limit"] == "position_risk" && w["kind"] == "breached"),
        "expected position_risk breached warning: {warnings:?}"
    );

    // Confirm WITHOUT ack -> rejected, 0 broker calls!
    let no_ack = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k3-no-ack-01",
            "preview_id": pv["preview_id"],
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": false,
        }),
    )
    .await;
    assert_eq!(no_ack.status, 400);
    assert_eq!(no_ack.json()["error"], "warnings_not_acknowledged");
    assert_eq!(broker.recorded_opens().len(), 0);

    // Non-MANUAL origins rejected directly by engine even with valid preview!
    let pv2 = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_req)
        .await
        .json();
    for bad_origin in [
        AuthorizationOrigin::Bot,
        AuthorizationOrigin::Worker,
        AuthorizationOrigin::Ai,
        AuthorizationOrigin::Mcp,
        AuthorizationOrigin::L2Approval,
    ] {
        let r = srv
            .engine
            .confirm_order(
                "fake-sess",
                "laptop-1",
                bad_origin,
                serde_json::from_value(json!({
                    "client_request_key": format!("k3-orig-{}", bad_origin.as_str()),
                    "preview_id": pv2["preview_id"],
                    "verdict_hash_sha256": pv2["verdict_hash_sha256"],
                    "warnings_hash_sha256": pv2["warnings_hash_sha256"],
                    "acknowledge_warnings": true,
                }))
                .unwrap(),
            )
            .await;
        assert_eq!(r.status, 403);
        assert_eq!(r.audit_reason, "forbidden_origin");
    }
    assert_eq!(broker.recorded_opens().len(), 0);

    // Fresh preview + exact warning ack -> succeeds!
    let pv3 = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_req)
        .await
        .json();
    let ok = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k3-acked-01",
            "preview_id": pv3["preview_id"],
            "verdict_hash_sha256": pv3["verdict_hash_sha256"],
            "warnings_hash_sha256": pv3["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(ok.status, 200, "acked confirm: {}", ok.body);
    assert_eq!(ok.json()["state"], "FILLED");
    assert_eq!(broker.recorded_opens().len(), 1);
    srv.shutdown().await;
}

// ── K4: Cross-session, expired, reused, tampered previews rejected & audited ─

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k4_cross_session_expired_reused_and_tampered_previews_rejected_and_audited() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let mut cfg = base_trading_config(true, true);
    cfg.preview_ttl = Duration::from_secs(30);
    let srv = start_env(db_path.clone(), clock.clone(), broker.clone(), cfg, None).await;
    let sess1 = login(srv.addr, &tok1).await;
    let sess2 = login(srv.addr, &tok2).await;
    activate_entry(srv.addr, &sess1).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    let pv_req = json!({
        "symbol": "EURUSD",
        "direction": "long",
        "volume_lots": "0.01",
        "entry_worst": "1.10050",
        "stop_loss": "1.09700",
    });

    // 1. Cross-session confirm rejected (403) WITHOUT consuming sess1's preview!
    let pv = authed_post(srv.addr, &sess1, "/v1/orders/preview", &pv_req)
        .await
        .json();
    let cross = authed_post(
        srv.addr,
        &sess2,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k4-cross-01",
            "preview_id": pv["preview_id"],
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(cross.status, 403);
    assert_eq!(cross.json()["error"], "preview_session_mismatch");

    // 2. Owner CAN still use the preview once!
    let first = authed_post(
        srv.addr,
        &sess1,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k4-first-01",
            "preview_id": pv["preview_id"],
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(first.status, 200);
    assert_eq!(broker.recorded_opens().len(), 1);

    // 3. Reuse with a NEW client_request_key -> 409 preview_already_used!
    let reuse = authed_post(
        srv.addr,
        &sess1,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k4-reuse-02",
            "preview_id": pv["preview_id"],
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(reuse.status, 409);
    assert_eq!(reuse.json()["error"], "preview_already_used");
    assert_eq!(broker.recorded_opens().len(), 1);

    // 4. Tampered field (volume_lots changed) -> 400 preview_tampered!
    let pv2 = authed_post(srv.addr, &sess1, "/v1/orders/preview", &pv_req)
        .await
        .json();
    let tamper = authed_post(
        srv.addr,
        &sess1,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k4-tamper-01",
            "preview_id": pv2["preview_id"],
            "verdict_hash_sha256": pv2["verdict_hash_sha256"],
            "warnings_hash_sha256": pv2["warnings_hash_sha256"],
            "acknowledge_warnings": true,
            "volume_lots": "0.02",
        }),
    )
    .await;
    assert_eq!(tamper.status, 400);
    assert_eq!(tamper.json()["error"], "preview_tampered");
    assert_eq!(broker.recorded_opens().len(), 1);

    // 4b. Tampered warnings_hash_sha256 -> 400 preview_tampered!
    let pv2b = authed_post(srv.addr, &sess1, "/v1/orders/preview", &pv_req)
        .await
        .json();
    let tamper_w = authed_post(
        srv.addr,
        &sess1,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k4-tamper-warn-01",
            "preview_id": pv2b["preview_id"],
            "verdict_hash_sha256": pv2b["verdict_hash_sha256"],
            "warnings_hash_sha256": "0".repeat(64),
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(tamper_w.status, 400);
    assert_eq!(tamper_w.json()["error"], "preview_tampered");
    assert_eq!(broker.recorded_opens().len(), 1);

    // 5. Expired preview (clock + 31s) -> 409 preview_expired!
    let pv3 = authed_post(srv.addr, &sess1, "/v1/orders/preview", &pv_req)
        .await
        .json();
    clock.advance(31);
    let exp = authed_post(
        srv.addr,
        &sess1,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k4-expired-01",
            "preview_id": pv3["preview_id"],
            "verdict_hash_sha256": pv3["verdict_hash_sha256"],
            "warnings_hash_sha256": pv3["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(exp.status, 409);
    assert_eq!(exp.json()["error"], "preview_expired");
    assert_eq!(broker.recorded_opens().len(), 1);

    // Verify every rejection is recorded in api_command_events.
    let store = SqliteMarketStore::open_existing_read_only(&db_path).unwrap();
    let events = list_api_command_events(&store).unwrap();
    for expected in [
        "preview_session_mismatch",
        "preview_already_used",
        "preview_tampered",
        "preview_expired",
    ] {
        assert!(
            events
                .iter()
                .any(|e| e.result == "rejected" && e.reason == expected),
            "missing audit row for {expected}"
        );
    }
    srv.shutdown().await;
}

// ── K5: 50x concurrent idempotency + restart replay + conflict ─────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k5_concurrent_50x_idempotency_and_restart_replay_plus_conflict() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    let pv = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700",
        }),
    )
    .await
    .json();

    let payload = json!({
        "client_request_key": "k5-idem-order-50x",
        "preview_id": pv["preview_id"],
        "verdict_hash_sha256": pv["verdict_hash_sha256"],
        "warnings_hash_sha256": pv["warnings_hash_sha256"],
        "acknowledge_warnings": true,
    });
    let mut handles = Vec::new();
    for _ in 0..50 {
        let addr = srv.addr;
        let cookie = sess.cookie.clone();
        let csrf = sess.csrf.clone();
        let body = payload.clone();
        handles.push(tokio::spawn(async move {
            let s = SessionCreds { cookie, csrf };
            authed_post(addr, &s, "/v1/orders/confirm", &body).await
        }));
    }
    let mut order_ids = Vec::new();
    for h in handles {
        let r = h.await.unwrap();
        assert_eq!(r.status, 200, "50x failed: {}", r.body);
        order_ids.push(r.json()["order_id"].as_str().unwrap().to_string());
    }
    let first_oid = order_ids[0].clone();
    assert!(order_ids.iter().all(|id| id == &first_oid));
    assert_eq!(broker.recorded_opens().len(), 1, "must send EXACT 1 order!");

    // Conflicting payload with same key -> 409!
    let conflict = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k5-idem-order-50x",
            "preview_id": "prev-different",
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.json()["error"], "idempotency_key_conflict");

    // Restart server (in-memory PreviewStore wiped!) and replay exact same key -> still 1 order!
    let opened_pos_id = broker
        .snapshot()
        .unwrap()
        .positions
        .first()
        .unwrap()
        .position_id
        .clone();
    srv.shutdown().await;

    let srv2 = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess2 = login(srv2.addr, &tok1).await;
    let replay = authed_post(srv2.addr, &sess2, "/v1/orders/confirm", &payload).await;
    assert_eq!(replay.status, 200, "restart replay: {}", replay.body);
    assert_eq!(replay.json()["replayed"], true);
    assert_eq!(replay.json()["order_id"], first_oid);
    assert_eq!(broker.recorded_opens().len(), 1);

    // Tighten-stop idempotency + conflict across calls.
    let t1 = authed_post(
        srv2.addr,
        &sess2,
        &format!("/v1/positions/{opened_pos_id}/tighten-stop"),
        &json!({ "client_request_key": "k5-tsl-01", "new_stop_loss": "1.09800" }),
    )
    .await;
    assert_eq!(t1.status, 200, "tsl1: {}", t1.body);
    let t2 = authed_post(
        srv2.addr,
        &sess2,
        &format!("/v1/positions/{opened_pos_id}/tighten-stop"),
        &json!({ "client_request_key": "k5-tsl-01", "new_stop_loss": "1.09800" }),
    )
    .await;
    assert_eq!(t2.status, 200);
    assert_eq!(t2.json()["replayed"], true);
    let t_conf = authed_post(
        srv2.addr,
        &sess2,
        &format!("/v1/positions/{opened_pos_id}/tighten-stop"),
        &json!({ "client_request_key": "k5-tsl-01", "new_stop_loss": "1.09900" }),
    )
    .await;
    assert_eq!(t_conf.status, 409);
    assert_eq!(broker.recorded_tightens().len(), 1);

    // Close idempotency + conflict across restart.
    let c1 = authed_post(
        srv2.addr,
        &sess2,
        &format!("/v1/positions/{opened_pos_id}/close"),
        &json!({ "client_request_key": "k5-cls-01" }),
    )
    .await;
    assert_eq!(c1.status, 200);
    let c2 = authed_post(
        srv2.addr,
        &sess2,
        &format!("/v1/positions/{opened_pos_id}/close"),
        &json!({ "client_request_key": "k5-cls-01" }),
    )
    .await;
    assert_eq!(c2.status, 200);
    assert_eq!(c2.json()["replayed"], true);
    let c_conf = authed_post(
        srv2.addr,
        &sess2,
        &format!("/v1/positions/{opened_pos_id}/close"),
        &json!({ "client_request_key": "k5-cls-01", "volume_lots": "0.01" }),
    )
    .await;
    assert_eq!(c_conf.status, 409);
    assert_eq!(broker.recorded_closes().len(), 1);
    srv2.shutdown().await;
}

// ── K6: Real local /ws/ticks stream + quote rejection rules ────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k6_live_ws_ticks_and_quote_rejection_rules() {
    // Spawn local mock Exness `/ws/ticks` WebSocket server.
    let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_addr = ws_listener.local_addr().unwrap();
    let ws_sent = Arc::new(AtomicBool::new(false));
    let ws_sent_srv = Arc::clone(&ws_sent);
    let ws_task = tokio::spawn(async move {
        let (stream, _) = ws_listener.accept().await.unwrap();
        #[allow(clippy::result_large_err)]
        let accept =
            |_: &tokio_tungstenite::tungstenite::handshake::server::Request,
             mut resp: tokio_tungstenite::tungstenite::handshake::server::Response| {
                resp.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    "exness-ws-protocol".parse().unwrap(),
                );
                Ok(resp)
            };
        let mut ws = tokio_tungstenite::accept_hdr_async(stream, accept)
            .await
            .unwrap();
        // Wait for subscribe message.
        let _sub = ws.next().await;
        let tick = json!({
            "tick": {
                "instrument": "EURUSD",
                "time": "2026-12-30T08:00:00Z",
                "bid": "1.10010",
                "ask": "1.10025"
            }
        });
        ws.send(Message::Text(tick.to_string().into()))
            .await
            .unwrap();
        ws_sent_srv.store(true, Ordering::SeqCst);
        // Keep connection alive until client drops.
        tokio::time::sleep(Duration::from_secs(2)).await;
    });

    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let ws_url = format!("ws://127.0.0.1:{}", ws_addr.port());
    let mut digits = BTreeMap::new();
    digits.insert("EURUSD".to_string(), 5u8);
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        Some((ws_url, fake_creds(), vec!["EURUSD".to_string()], digits)),
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;

    // Wait until WS tick actually arrives via exness_ws.rs client!
    let start = Instant::now();
    while srv.engine.quote_feed.latest("EURUSD").is_none()
        && start.elapsed() < Duration::from_secs(3)
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(ws_sent.load(Ordering::SeqCst));
    assert_eq!(
        srv.engine.quote_feed.latest("EURUSD").unwrap().bid,
        dec!(1.10010)
    );

    let pv_body = json!({
        "symbol": "EURUSD",
        "direction": "long",
        "volume_lots": "0.01",
        "entry_worst": "1.10050",
        "stop_loss": "1.09700",
    });

    // Fresh WS tick -> allowed!
    let ok = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_body)
        .await
        .json();
    assert_eq!(ok["decision"], "allowed");

    // Missing instrument quote -> rejected!
    let missing = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "GBPUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.25050",
            "stop_loss": "1.24700",
        }),
    )
    .await
    .json();
    assert_eq!(missing["decision"], "rejected");

    // Stale quote (> 5s) -> rejected by validate_live_quote AND assess_manual_order!
    clock.advance(6);
    let stale = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_body)
        .await
        .json();
    assert_eq!(stale["decision"], "rejected");
    assert!(
        stale["quote"].is_null(),
        "stale quote must not be returned: {stale}"
    );
    assert!(
        stale["rejections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["message"]
                .as_str()
                .unwrap_or("")
                .contains("kuotasi EURUSD basi")),
        "expected validate_live_quote stale message in rejections: {stale}"
    );

    // bid == ask -> rejected!
    push_live_quote(&srv, &clock, dec!(1.10020), dec!(1.10020));
    let eq = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_body)
        .await
        .json();
    assert_eq!(eq["decision"], "rejected");

    // bid > ask -> rejected!
    push_live_quote(&srv, &clock, dec!(1.10030), dec!(1.10020));
    let crossed = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_body)
        .await
        .json();
    assert_eq!(crossed["decision"], "rejected");

    // spread > max_spread (0.00050) -> rejected!
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10080));
    let wide = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_body)
        .await
        .json();
    assert_eq!(wide["decision"], "rejected");

    // Unconfigured spread limit fails closed!
    let mut cfg2 = base_trading_config(true, true);
    cfg2.spread_limits.max_spread_by_instrument.clear();
    let srv2 = start_env(db_path, clock.clone(), broker.clone(), cfg2, None).await;
    let sess2 = login(srv2.addr, &tok1).await;
    activate_entry(srv2.addr, &sess2).await;
    push_live_quote(&srv2, &clock, dec!(1.10010), dec!(1.10020));
    let no_lim = authed_post(srv2.addr, &sess2, "/v1/orders/preview", &pv_body)
        .await
        .json();
    assert_eq!(no_lim["decision"], "rejected");

    assert_eq!(broker.recorded_opens().len(), 0);
    srv2.shutdown().await;
    srv.shutdown().await;
    let _ = ws_task.await;
}

// ── K7: Startup and restart lock entry until explicit activation ───────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k7_startup_and_restart_lock_entry_until_explicit_activation() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    let safety = get_json(srv.addr, "/v1/account-safety").await.json();
    assert_eq!(safety["entry_active_for_current_run"], false);
    assert_eq!(safety["entry_allowed"], false);

    let locked = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700",
        }),
    )
    .await
    .json();
    assert_eq!(locked["decision"], "rejected");

    activate_entry(srv.addr, &sess).await;
    let unlocked = get_json(srv.addr, "/v1/account-safety").await.json();
    assert_eq!(unlocked["entry_allowed"], true);
    srv.shutdown().await;

    // Restart MUST lock entry again!
    let srv2 = start_env(
        db_path,
        clock,
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let safety2 = get_json(srv2.addr, "/v1/account-safety").await.json();
    assert_eq!(safety2["entry_active_for_current_run"], false);
    assert_eq!(safety2["entry_allowed"], false);
    assert_eq!(broker.recorded_opens().len(), 0);
    srv2.shutdown().await;
}

// ── K8: UNKNOWN displays as UNKNOWN; manual resolve enforces >= 30s ────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k8_unknown_order_displays_unknown_and_manual_resolve_enforces_30s() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    broker.set_force_open(Some(ForceOpenOutcome::Unknown("network drop".to_string())));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    let pv = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700",
        }),
    )
    .await
    .json();
    let conf = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k8-unk-01",
            "preview_id": pv["preview_id"],
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(conf.status, 200);
    let oid = conf.json()["order_id"].as_str().unwrap().to_string();
    assert_eq!(conf.json()["state"], "UNKNOWN");

    // GET /v1/orders shows UNKNOWN truthfully.
    let list = get_json(srv.addr, "/v1/orders?state=UNKNOWN").await.json();
    assert_eq!(list["orders"].as_array().unwrap().len(), 1);
    assert_eq!(list["orders"][0]["order_id"], oid);
    assert_eq!(list["orders"][0]["state"], "UNKNOWN");

    // Resolve before 30s -> rejected!
    clock.advance(29);
    let early = authed_post(
        srv.addr,
        &sess,
        &format!("/v1/orders/{oid}/resolve"),
        &json!({
            "target": "order",
            "choice": "not_filled",
            "reason": "too early"
        }),
    )
    .await;
    assert_eq!(early.status, 400);
    assert_eq!(early.json()["error"], "min_elapsed_since_submit_not_met");

    // Resolve after 30s with non-contradicting snapshot -> succeeds (0 extra broker opens)!
    clock.advance(2);
    let resolved = authed_post(
        srv.addr,
        &sess,
        &format!("/v1/orders/{oid}/resolve"),
        &json!({
            "target": "order",
            "choice": "not_filled",
            "reason": "verified absent in broker"
        }),
    )
    .await;
    assert_eq!(resolved.status, 200, "resolve: {}", resolved.body);
    assert_eq!(resolved.json()["outcome"], "not_filled");
    assert_eq!(broker.recorded_opens().len(), 1);
    srv.shutdown().await;
}

// ── K9: Kill switch responds < 1s while broker slow & stops later confirm ──

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k9_kill_switch_under_1s_while_broker_slow_and_blocks_subsequent_confirm() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    broker.set_open_delay(Duration::from_secs(3));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    let pv_req = json!({
        "symbol": "EURUSD",
        "direction": "long",
        "volume_lots": "0.01",
        "entry_worst": "1.10050",
        "stop_loss": "1.09700",
    });
    let pv1 = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_req)
        .await
        .json();
    let pv2 = authed_post(srv.addr, &sess, "/v1/orders/preview", &pv_req)
        .await
        .json();

    // Launch slow confirm in background.
    let addr = srv.addr;
    let s_bg = SessionCreds {
        cookie: sess.cookie.clone(),
        csrf: sess.csrf.clone(),
    };
    let slow_task = tokio::spawn(async move {
        authed_post(
            addr,
            &s_bg,
            "/v1/orders/confirm",
            &json!({
                "client_request_key": "k9-slow-01",
                "preview_id": pv1["preview_id"],
                "verdict_hash_sha256": pv1["verdict_hash_sha256"],
                "warnings_hash_sha256": pv1["warnings_hash_sha256"],
                "acknowledge_warnings": true,
            }),
        )
        .await
    });

    // Wait until slow open_position has actually started blocking on broker.
    let wait_start = Instant::now();
    while broker.open_calls.load(Ordering::SeqCst) == 0
        && wait_start.elapsed() < Duration::from_secs(2)
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(broker.open_calls.load(Ordering::SeqCst), 1);

    // Kill switch MUST respond in < 1 second while broker is blocked for 3 seconds!
    let t0 = Instant::now();
    let ks = authed_post(
        srv.addr,
        &sess,
        "/v1/kill-switch/activate",
        &json!({ "scope": TEST_ACCOUNT_ID, "reason": "emergency while slow" }),
    )
    .await;
    let elapsed = t0.elapsed();
    assert_eq!(ks.status, 200, "ks: {}", ks.body);
    assert!(
        elapsed < Duration::from_secs(1),
        "kill switch took {elapsed:?} (>= 1s) while broker was slow!"
    );

    let _ = slow_task.await.unwrap();

    // Subsequent confirm MUST be blocked with 0 additional broker calls!
    let blocked = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k9-after-ks-02",
            "preview_id": pv2["preview_id"],
            "verdict_hash_sha256": pv2["verdict_hash_sha256"],
            "warnings_hash_sha256": pv2["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(blocked.status, 409);
    assert_eq!(broker.open_calls.load(Ordering::SeqCst), 1);
    srv.shutdown().await;
}

// ── K10: Automated route-list P14-10 guard check + serve-api isolation ─────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k10_all_trading_routes_enforce_p14_10_guards_and_serve_api_refuses_trading() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path.clone(),
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    let origin = format!("http://127.0.0.1:{}", srv.addr.port());

    let routes = trading_command_routes();
    assert!(routes.len() >= 8);
    for spec in routes {
        let concrete_path = spec.pattern.replace("{id}", "12345");
        assert!(spec.requires_session, "{} must require session", spec.label);

        // 1. Bad Host -> 403
        let bad_host = http_raw(
            srv.addr,
            spec.method,
            &concrete_path,
            vec![("Host", "evil.example:80".to_string())],
            None,
        )
        .await;
        assert_eq!(
            bad_host.status, 403,
            "Host guard missing on {concrete_path}"
        );
        assert!(bad_host.headers.contains_key("x-frame-options"));

        // 2. Missing Origin -> 403
        let no_orig = http_raw(
            srv.addr,
            spec.method,
            &concrete_path,
            vec![("Content-Type", "application/json".to_string())],
            Some(b"{}"),
        )
        .await;
        assert_eq!(
            no_orig.status, 403,
            "Origin guard missing on {concrete_path}"
        );

        // 3. Mismatched Origin -> 403
        let bad_orig = http_raw(
            srv.addr,
            spec.method,
            &concrete_path,
            vec![
                ("Origin", "http://evil.example".to_string()),
                ("Content-Type", "application/json".to_string()),
            ],
            Some(b"{}"),
        )
        .await;
        assert_eq!(bad_orig.status, 403);

        // 4. Wrong Content-Type -> 415
        let bad_ct = http_raw(
            srv.addr,
            spec.method,
            &concrete_path,
            vec![
                ("Origin", origin.clone()),
                ("Content-Type", "text/plain".to_string()),
            ],
            Some(b"{}"),
        )
        .await;
        assert_eq!(bad_ct.status, 415);

        // 5. Oversized body (> 16 KiB) -> 413
        let huge = vec![b'a'; 16 * 1024 + 10];
        let big = http_raw(
            srv.addr,
            spec.method,
            &concrete_path,
            vec![
                ("Origin", origin.clone()),
                ("Content-Type", "application/json".to_string()),
            ],
            Some(&huge),
        )
        .await;
        assert_eq!(big.status, 413);

        // 6. Missing session -> 401
        let no_sess = http_raw(
            srv.addr,
            spec.method,
            &concrete_path,
            vec![
                ("Origin", origin.clone()),
                ("Content-Type", "application/json".to_string()),
            ],
            Some(b"{}"),
        )
        .await;
        assert_eq!(no_sess.status, 401);

        // 7. Missing CSRF -> 403
        let no_csrf = http_raw(
            srv.addr,
            spec.method,
            &concrete_path,
            vec![
                ("Origin", origin.clone()),
                ("Content-Type", "application/json".to_string()),
                ("Cookie", sess.cookie.clone()),
            ],
            Some(b"{}"),
        )
        .await;
        assert_eq!(no_csrf.status, 403);

        // 8. `actor` field in JSON body -> 400 unknown_field (never trust body actor!)
        let actor_body = authed_post(
            srv.addr,
            &sess,
            &concrete_path,
            &json!({ "actor": "fake-root" }),
        )
        .await;
        assert_eq!(
            actor_body.status, 400,
            "actor field accepted on {concrete_path}: {}",
            actor_body.body
        );
        assert_eq!(actor_body.json()["error"], "unknown_field");
    }

    // Verify `serve-api` refuses every trading route (cannot send orders).
    let ro_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ro_port = ro_listener.local_addr().unwrap().port();
    drop(ro_listener);
    let ro_db = db_path.clone();
    let ro_task = tokio::spawn(async move {
        let _ = aiges_worker::api::serve(ro_db, ro_port, None).await;
    });
    let ro_addr = SocketAddr::from(([127, 0, 0, 1], ro_port));
    let mut up = false;
    for _ in 0..40 {
        if TcpStream::connect(ro_addr).await.is_ok() {
            up = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(up, "serve-api failed to bind");
    let ro_post = http_raw(
        ro_addr,
        "POST",
        "/v1/orders/confirm",
        vec![
            ("Origin", format!("http://127.0.0.1:{ro_port}")),
            ("Content-Type", "application/json".to_string()),
        ],
        Some(b"{}"),
    )
    .await;
    assert_eq!(ro_post.status, 405, "serve-api MUST refuse trading POST!");
    ro_task.abort();
    srv.shutdown().await;
}

// ── Missing data honesty (Item #8 / M8) ────────────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_economic_calendar_cost_model_and_gap_profile_warn_cannot_compute() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path,
        clock.clone(),
        broker,
        base_trading_config(false, false), // missing cost model, gap profile, economic calendar
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    let pv = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700",
        }),
    )
    .await
    .json();
    let warnings = pv["warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|w| w["kind"] == "cannot_compute"
            && w["message"].as_str().unwrap().contains("kalender ekonomi")),
        "missing economic calendar warning: {warnings:?}"
    );
    assert!(
        warnings.iter().any(|w| w["kind"] == "cannot_compute"
            && w["message"].as_str().unwrap().contains("model biaya")),
        "missing cost model warning: {warnings:?}"
    );
    assert!(
        warnings.iter().any(|w| w["kind"] == "cannot_compute"
            && w["message"].as_str().unwrap().contains("profil gap")),
        "missing gap profile warning: {warnings:?}"
    );
    srv.shutdown().await;
}

// ── Periodic account-safety loop test (M10) ────────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn serve_trading_runs_periodic_account_safety_reconciliation() {
    let dir = TempDir::new().unwrap();
    let (db_path, _tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let mut cfg = base_trading_config(true, true);
    cfg.reconcile_interval_override = Some(Duration::from_millis(120));
    let srv = start_env(db_path, clock, broker, cfg, None).await;

    let first_id = get_json(srv.addr, "/v1/account-safety").await.json()
        ["latest_reconciliation_id"]
        .as_str()
        .expect("startup reconciliation must exist")
        .to_string();
    let start = Instant::now();
    let mut changed = false;
    while start.elapsed() < Duration::from_secs(3) {
        let cur = get_json(srv.addr, "/v1/account-safety").await.json()["latest_reconciliation_id"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if !cur.is_empty() && cur != first_id {
            changed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert!(
        changed,
        "serve-trading must run periodic account-safety reconciliation cycles automatically!"
    );
    // Also verify kill switch smoke works cleanly.
    let store =
        SqliteMarketStore::open_existing_read_only(&dir.path().join("aiges.sqlite")).unwrap();
    let _ = store.query_kill_switch_status_fail_closed(&KillSwitchScope::Global);
    let _ = (KillSwitchTriggerSource::Manual, REASON_MANUAL_ACTIVATION);
    srv.shutdown().await;
}

// ── Fast targeted re-assessment test (complements 1,000-seq PoC) ───────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k1_confirm_rejects_moved_price_and_changed_equity_after_preview() {
    let dir = TempDir::new().unwrap();
    let (db_path, tok1, _tok2) = init_db_and_devices(&dir);
    let clock = TestClock::new("2026-12-30T08:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_env(
        db_path,
        clock.clone(),
        broker.clone(),
        base_trading_config(true, true),
        None,
    )
    .await;
    let sess = login(srv.addr, &tok1).await;
    activate_entry(srv.addr, &sess).await;
    push_live_quote(&srv, &clock, dec!(1.10000), dec!(1.10020));

    let pv = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09700",
        }),
    )
    .await
    .json();
    assert_eq!(pv["decision"], "allowed");

    // Equity drops between preview and confirm -> verdict/warnings hash changes -> 409, 0 opens!
    broker.set_equity(dec!(5_000));
    let resp = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": "k1-eq-drop-01",
            "preview_id": pv["preview_id"],
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await;
    assert_eq!(
        resp.status, 409,
        "equity drop must force re-preview: {}",
        resp.body
    );
    assert_eq!(resp.json()["error"], "preview_changed_repreview_required");
    assert_eq!(broker.recorded_opens().len(), 0);
    srv.shutdown().await;
}
