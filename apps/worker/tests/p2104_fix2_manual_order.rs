//! P21-04-FIX2 regression & PoC tests for demo-account findings A6-A9:
//! - A6: `serve-trading` acquires InstanceLock on the DB directory (not the DB file path),
//!   before loading broker credentials, and rejects a second instance cleanly.
//! - A7: snapshot observation time is captured before the broker snapshot request, and
//!   `now_utc` is read after snapshot + quote reads so an advancing clock never produces
//!   "future snapshot" `equity_invalid`.
//! - A8: quotes are snapshotted once before `now_utc` is read so a tick arriving after
//!   `clock.now()` cannot trigger `price_stale` (while genuinely future quotes still fail).
//! - A9: `UNCERTAIN` stop-loss change where broker SL still equals previous SL stays unresolved
//!   and blocks entry until 30s (`PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS`) have elapsed;
//!   broker SL == requested confirms immediately (e.g. at 20s).

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aiges_domain::config::{load_tier1_master_rules_v2, GapProfileAccessMode};
use aiges_domain::{
    load_cost_model, load_gap_profile_v2, Clock, Decimal, DrawdownLimits, OrderAuthorizationProof,
    OrderDirection,
};
use aiges_execution::{
    AccountStateSnapshot, ExecutionAdapter, ExecutionError, MutationOutcome, OpenPositionRequest,
    OperationState, OperationStatus, OrderSnapshot, OrderState, OrderType, PositionSnapshot,
    PositionState, Side, TradingRequestType, TradingSnapshot,
};
use aiges_risk_event::manual_order::ManualOrderDecision;
use aiges_storage::{
    add_api_device, hash_api_device_token, SqliteMarketStore, StopLossChangeState,
};
use aiges_worker::api::orders::{start_trading_server, RunningTradingServer};
use aiges_worker::instance_lock::{canonicalize_db_path, InstanceLock};
use aiges_worker::manual_ticket::{
    assess_ticket_honestly, default_unknown_event_context, load_cost_models_for_instruments,
    load_instrument_specs_toml, load_instrument_volume_limits_toml, LiveQuote, ManualTradingConfig,
    OperationalHealth, PreviewOrderParams, QuoteFeedStore, SpreadLimitsConfig,
    PROPOSED_MANUAL_HOLDING_HORIZON_SECS, PROPOSED_MANUAL_TOKEN_TTL_SECS,
    PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS, PROPOSED_MAX_BROKER_LATENCY_MS,
    PROPOSED_MAX_QUOTE_AGE_SECS, PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS, PROPOSED_PREVIEW_TTL_SECS,
};
use aiges_worker::orders::SubmitOrderConfig;
use chrono::{DateTime, Utc};
use rust_decimal_macros::dec;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const TEST_ACCOUNT_ID: &str = "acc-demo-fix2";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

type NowHook = Arc<Mutex<Option<Box<dyn Fn(DateTime<Utc>) + Send + Sync>>>>;

/// Clock whose `now()` strictly advances by `step_ms` on every single call.
#[derive(Clone)]
struct AdvancingClock {
    current_ms: Arc<AtomicI64>,
    step_ms: i64,
    on_now_hook: NowHook,
}

impl AdvancingClock {
    fn new(iso: &str, step_ms: i64) -> Self {
        let dt = DateTime::parse_from_rfc3339(iso)
            .unwrap()
            .with_timezone(&Utc);
        Self {
            current_ms: Arc::new(AtomicI64::new(dt.timestamp_millis())),
            step_ms,
            on_now_hook: Arc::new(Mutex::new(None)),
        }
    }

    fn advance_secs(&self, secs: i64) {
        self.current_ms.fetch_add(secs * 1_000, Ordering::SeqCst);
    }

    fn clear_on_now_hook(&self) {
        *self.on_now_hook.lock().unwrap() = None;
    }

    fn peek(&self) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp_millis(self.current_ms.load(Ordering::SeqCst))
            .expect("valid timestamp")
    }
}

impl Clock for AdvancingClock {
    fn now(&self) -> DateTime<Utc> {
        let prev = self.current_ms.fetch_add(self.step_ms, Ordering::SeqCst);
        let dt =
            DateTime::<Utc>::from_timestamp_millis(prev + self.step_ms).expect("valid timestamp");
        let cb = self.on_now_hook.lock().unwrap().take();
        if let Some(hook) = cb {
            hook(dt);
        }
        dt
    }
}

#[derive(Clone, Copy, Debug, Default)]
enum TightenMode {
    #[default]
    Normal,
    UnknownStaysOld,
}

#[derive(Default)]
struct MockState {
    equity: Decimal,
    balance: Decimal,
    used_margin: Decimal,
    positions: Vec<PositionSnapshot>,
    orders: Vec<OrderSnapshot>,
    ops: HashMap<String, OperationState>,
    tighten_mode: TightenMode,
}

#[derive(Clone)]
struct MockBroker {
    clock: AdvancingClock,
    state: Arc<Mutex<MockState>>,
    next_id: Arc<AtomicU64>,
}

impl MockBroker {
    fn new(clock: AdvancingClock, equity: Decimal) -> Self {
        Self {
            clock,
            state: Arc::new(Mutex::new(MockState {
                equity,
                balance: equity,
                used_margin: Decimal::ZERO,
                ..Default::default()
            })),
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    fn set_tighten_mode(&self, mode: TightenMode) {
        self.state.lock().unwrap().tighten_mode = mode;
    }

    fn set_external_stop_loss(&self, pos_id: &str, sl: Option<Decimal>) {
        let mut g = self.state.lock().unwrap();
        for ord in &mut g.orders {
            if ord.order_type == OrderType::Sltp && ord.position_id.as_deref() == Some(pos_id) {
                ord.stop_loss_price = sl;
            }
        }
    }
}

impl ExecutionAdapter for MockBroker {
    fn internal_account_id(&self) -> &str {
        TEST_ACCOUNT_ID
    }

    fn open_position(
        &self,
        request: OpenPositionRequest,
        _authorization: OrderAuthorizationProof,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let pos_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let sl_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let now = self.clock.peek();
        let mut g = self.state.lock().unwrap();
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
            order_id: sl_id,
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
        sl_order_id: &str,
        new_stop_loss: Decimal,
        _side: Side,
        _current_stop_loss: Decimal,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        let mut g = self.state.lock().unwrap();
        match g.tighten_mode {
            TightenMode::Normal => {
                let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
                if let Some(ord) = g.orders.iter_mut().find(|o| o.order_id == sl_order_id) {
                    ord.stop_loss_price = Some(new_stop_loss);
                }
                g.ops.insert(op_id.clone(), OperationState::Confirmed);
                Ok(MutationOutcome::Accepted {
                    operation_id: op_id,
                    client_request_id: idempotency_key.to_string(),
                })
            }
            TightenMode::UnknownStaysOld => Ok(MutationOutcome::Unknown {
                reason: "simulated timeout".to_string(),
            }),
        }
    }

    fn close_position(
        &self,
        position_id: &str,
        volume: Option<Decimal>,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        let op_id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let mut g = self.state.lock().unwrap();
        if let Some(idx) = g
            .positions
            .iter()
            .position(|p| p.position_id == position_id)
        {
            match volume {
                Some(v) if v < g.positions[idx].volume => g.positions[idx].volume -= v,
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
        let now = self.clock.peek();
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
            .unwrap_or_else(|e| panic!("invalid JSON ({}): {e}\n{}", self.status, self.body))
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
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n",
        addr.port()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body_bytes.len()
    ));
    stream.write_all(req.as_bytes()).await.unwrap();
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).await.unwrap();
    }
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let raw = String::from_utf8_lossy(&buf);
    let (head, body_part) = raw.split_once("\r\n\r\n").expect("valid HTTP");
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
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

#[derive(Clone)]
struct SessionCreds {
    cookie: String,
    csrf: String,
}

async fn login(addr: SocketAddr, token: &str) -> SessionCreds {
    let origin = format!("http://127.0.0.1:{}", addr.port());
    let r = http_raw(
        addr,
        "POST",
        "/v1/session",
        vec![
            ("Origin", origin),
            ("Content-Type", "application/json".to_string()),
        ],
        Some(json!({ "device_token": token }).to_string().as_bytes()),
    )
    .await;
    assert_eq!(r.status, 200, "login failed: {}", r.body);
    let cookie = r
        .headers
        .get("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let csrf = r.json()["csrf_token"].as_str().unwrap().to_string();
    SessionCreds { cookie, csrf }
}

async fn authed_post(addr: SocketAddr, sess: &SessionCreds, path: &str, body: &Value) -> HttpResp {
    let origin = format!("http://127.0.0.1:{}", addr.port());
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
        Some(body.to_string().as_bytes()),
    )
    .await
}

fn base_trading_config() -> ManualTradingConfig {
    let root = repo_root();
    let rules =
        load_tier1_master_rules_v2(&root.join("config/master_rules.tier1_exploratory_v0_2.toml"))
            .unwrap();
    let spec_path = root.join("config/instrument_specs.exness_fx_major_v0_1.toml");
    let instrument_specs = load_instrument_specs_toml(&spec_path).unwrap();
    let volume_max_by_instrument = load_instrument_volume_limits_toml(&spec_path).unwrap();
    let cm = load_cost_model(&root.join("config/cost_model.fx_exploratory_v0_1.toml")).unwrap();
    let cost_models = load_cost_models_for_instruments(cm, &["EURUSD".to_string()]);
    let gap_profiles =
        vec![load_gap_profile_v2(&root.join("config/gap_profile.exness_fx_h1_v0_2.toml")).unwrap()];
    let mut spread_map = BTreeMap::new();
    spread_map.insert("EURUSD".to_string(), dec!(0.00050));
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

fn init_db(dir: &TempDir) -> (PathBuf, String) {
    let db_path = dir.path().join("aiges.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).expect("open fresh DB");
    let tok = "devtok-fix2-0000111122223333";
    add_api_device(
        &mut store,
        "laptop-1",
        "Laptop 1",
        &hash_api_device_token(tok),
        "owner",
        Utc::now(),
    )
    .unwrap();
    (db_path, tok.to_string())
}

fn push_quote_at(feed: &QuoteFeedStore, ts: DateTime<Utc>, bid: Decimal, ask: Decimal) {
    feed.set_connected(true, None);
    feed.record_quote(LiveQuote {
        instrument: "EURUSD".to_string(),
        bid,
        ask,
        point_digits: 5,
        received_at_utc: ts,
        event_ts_us: Some(ts.timestamp_micros()),
    });
}

async fn start_env(
    acquire_lock: bool,
) -> (
    TempDir,
    PathBuf,
    AdvancingClock,
    MockBroker,
    RunningTradingServer,
    SessionCreds,
) {
    let dir = TempDir::new().unwrap();
    let (db_path, tok) = init_db(&dir);
    let clock = AdvancingClock::new("2026-12-30T08:00:00Z", 1);
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_trading_server(
        db_path.clone(),
        0,
        None,
        base_trading_config(),
        Arc::new(broker.clone()),
        Arc::new(clock.clone()),
        None,
        acquire_lock,
        900,
        28_800,
    )
    .await
    .expect("start trading server");
    let sess = login(srv.addr, &tok).await;
    let act = authed_post(
        srv.addr,
        &sess,
        "/v1/entry/activate",
        &json!({ "reason": "siap" }),
    )
    .await;
    assert_eq!(act.status, 200, "activate failed: {}", act.body);
    assert_eq!(act.json()["entry_allowed"], true);
    push_quote_at(
        &srv.engine.quote_feed,
        clock.peek(),
        dec!(1.10000),
        dec!(1.10020),
    );
    (dir, db_path, clock, broker, srv, sess)
}

async fn preview_ok(srv: &RunningTradingServer, sess: &SessionCreds) -> Value {
    let r = authed_post(
        srv.addr,
        sess,
        "/v1/orders/preview",
        &json!({
            "symbol": "EURUSD",
            "direction": "long",
            "volume_lots": "0.01",
            "entry_worst": "1.10050",
            "stop_loss": "1.09550",
            "take_profit": "1.11500"
        }),
    )
    .await;
    assert_eq!(r.status, 200, "preview http failed: {}", r.body);
    r.json()
}

// ── Criterion 1: real binary `aiges-worker serve-trading` ──────────────────

#[test]
fn a6_serve_trading_binary_lock_before_credentials_and_rejects_second_instance() {
    let dir = TempDir::new().unwrap();
    let (db_path, _) = init_db(&dir);
    let empty_home = TempDir::new().unwrap();
    let spread_path = dir.path().join("spread.toml");
    std::fs::write(
        &spread_path,
        "[max_spread_by_instrument]\nEURUSD = \"0.00050\"\n",
    )
    .unwrap();
    let root = repo_root();
    let bin = env!("CARGO_BIN_EXE_aiges-worker");

    let run_cli = || {
        Command::new(bin)
            .args([
                "serve-trading",
                "--db",
                db_path.to_str().unwrap(),
                "--account-id",
                TEST_ACCOUNT_ID,
                "--port",
                "0",
                "--spread-limits",
                spread_path.to_str().unwrap(),
                "--rules-config",
                root.join("config/master_rules.tier1_exploratory_v0_2.toml")
                    .to_str()
                    .unwrap(),
                "--instrument-specs",
                root.join("config/instrument_specs.exness_fx_major_v0_1.toml")
                    .to_str()
                    .unwrap(),
                "--instruments",
                "EURUSD",
            ])
            .env("HOME", empty_home.path())
            .env("XDG_CONFIG_HOME", empty_home.path())
            .output()
            .expect("spawn aiges-worker serve-trading")
    };

    // Case 1a: lock free, no credentials -> passes lock, fails on missing credentials (NOT lock/File exists).
    let out_no_creds = run_cli();
    assert!(!out_no_creds.status.success(), "must fail without creds");
    let stderr_no_creds = String::from_utf8_lossy(&out_no_creds.stderr);
    assert!(
        !stderr_no_creds.contains("File exists")
            && !stderr_no_creds.contains("failed to create engine data directory")
            && !stderr_no_creds.contains("already running"),
        "expected credential error after passing lock, got: {stderr_no_creds}"
    );
    assert!(
        stderr_no_creds.to_ascii_lowercase().contains("credential")
            || stderr_no_creds.to_ascii_lowercase().contains("exness_demo")
            || stderr_no_creds.to_ascii_lowercase().contains("missing")
            || stderr_no_creds
                .to_ascii_lowercase()
                .contains("failed to open"),
        "expected credential failure message, got: {stderr_no_creds}"
    );

    // Case 1b: lock held by another holder -> fails at lock with clear message and exit != 0.
    let (_, db_dir) = canonicalize_db_path(&db_path).unwrap();
    let _held = InstanceLock::acquire(&db_dir).expect("acquire holder lock");
    let out_locked = run_cli();
    assert!(!out_locked.status.success(), "must fail when lock held");
    let stderr_locked = String::from_utf8_lossy(&out_locked.stderr);
    assert!(
        stderr_locked.contains("already running") || stderr_locked.contains("lock"),
        "expected lock rejection message, got: {stderr_locked}"
    );
}

// ── Criterion 2: `start_trading_server(..., acquire_lock=true)` ────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a6_start_trading_server_acquire_lock_serves_and_rejects_second() {
    let (_dir, db_path, clock, broker, srv, _sess) = start_env(true).await;

    // First server is healthy and serves HTTP.
    let status = http_raw(srv.addr, "GET", "/v1/status", vec![], None).await;
    assert_eq!(status.status, 200, "status failed: {}", status.body);

    // Second server on the same DB with acquire_lock=true must fail at the lock.
    let err = match start_trading_server(
        db_path,
        0,
        None,
        base_trading_config(),
        Arc::new(broker),
        Arc::new(clock),
        None,
        true,
        900,
        28_800,
    )
    .await
    {
        Ok(_) => panic!("second start_trading_server with acquire_lock=true must fail"),
        Err(e) => e.to_string(),
    };
    assert!(
        err.contains("already running") || err.contains("lock"),
        "expected lock error, got: {err}"
    );
    srv.shutdown().await;
}

// ── Criterion 3: advancing clock full manual flow ──────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a7_a8_advancing_clock_full_manual_flow_preview_confirm_tighten_close() {
    let (_dir, _db_path, _clock, _broker, srv, sess) = start_env(false).await;

    let pv = preview_ok(&srv, &sess).await;
    assert_eq!(
        pv["decision"], "allowed",
        "preview must allow with advancing clock: {pv}"
    );

    let confirm = authed_post(
        srv.addr,
        &sess,
        "/v1/orders/confirm",
        &json!({
            "preview_id": pv["preview_id"],
            "client_request_key": "fix2-open-01",
            "verdict_hash_sha256": pv["verdict_hash_sha256"],
            "warnings_hash_sha256": pv["warnings_hash_sha256"],
            "acknowledge_warnings": true
        }),
    )
    .await;
    assert_eq!(confirm.status, 200, "confirm failed: {}", confirm.body);
    let cjson = confirm.json();
    assert_eq!(cjson["state"], "FILLED", "confirm must fill: {cjson}");
    let pid = cjson["broker_position_id"].as_str().unwrap().to_string();

    let tighten = authed_post(
        srv.addr,
        &sess,
        &format!("/v1/positions/{pid}/tighten-stop"),
        &json!({
            "client_request_key": "fix2-tighten-01",
            "new_stop_loss": "1.09800"
        }),
    )
    .await;
    assert_eq!(tighten.status, 200, "tighten failed: {}", tighten.body);
    assert_eq!(
        tighten.json()["status"],
        "confirmed",
        "tighten body: {}",
        tighten.body
    );

    let close = authed_post(
        srv.addr,
        &sess,
        &format!("/v1/positions/{pid}/close"),
        &json!({
            "client_request_key": "fix2-close-01"
        }),
    )
    .await;
    assert_eq!(close.status, 200, "close failed: {}", close.body);
    assert_eq!(
        close.json()["state"],
        "CLOSED",
        "close body: {}",
        close.body
    );
    srv.shutdown().await;
}

// ── Criterion 4: A8 tick after clock read + stale snapshot / future quote ──

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a8_quote_after_clock_read_allowed_and_stale_or_future_rejected() {
    let (_dir, _db_path, clock, broker, srv, sess) = start_env(false).await;
    let feed = srv.engine.quote_feed.clone();

    push_quote_at(&feed, clock.peek(), dec!(1.10000), dec!(1.10020));

    // Fire a tick stamped `dt + 1ms` on the 2nd `clock.now()` call inside `preview_order`
    // (1st = snapshot observation time, 2nd = assessment `now_utc` right after quote snapshot).
    let call_num = Arc::new(AtomicU64::new(0));
    let call_num_cb = Arc::clone(&call_num);
    let feed_cb = feed.clone();
    let hook_slot: NowHook = Arc::clone(&clock.on_now_hook);
    let hook_slot_cb = Arc::clone(&hook_slot);
    *hook_slot_cb.lock().unwrap() = Some(Box::new(move |_dt| {
        let idx = call_num_cb.fetch_add(1, Ordering::SeqCst);
        if idx == 0 {
            let ns = Arc::clone(&call_num_cb);
            let f2 = feed_cb.clone();
            *hook_slot.lock().unwrap() = Some(Box::new(move |dt2| {
                let _ = ns.fetch_add(1, Ordering::SeqCst);
                push_quote_at(
                    &f2,
                    dt2 + chrono::Duration::milliseconds(1),
                    dec!(1.10000),
                    dec!(1.10020),
                );
            }));
        }
    }));
    let resp = srv
        .engine
        .preview_order(
            "sess-a8",
            "dev-a8",
            PreviewOrderParams {
                symbol: "EURUSD".to_string(),
                direction: OrderDirection::Long,
                volume_lots: dec!(0.01),
                entry_worst: dec!(1.10050),
                stop_loss: dec!(1.09550),
                take_profit: Some(dec!(1.11500)),
            },
        )
        .await;
    clock.clear_on_now_hook();
    assert_eq!(
        resp.body["decision"], "allowed",
        "tick arriving after now_utc must not reject quote read before now_utc: {}",
        resp.body
    );

    // Genuinely future quote (> now) must reject with price_stale.
    let future_ts = clock.peek() + chrono::Duration::seconds(2);
    push_quote_at(&feed, future_ts, dec!(1.10000), dec!(1.10020));
    let pv_future = preview_ok(&srv, &sess).await;
    assert_eq!(
        pv_future["decision"], "rejected",
        "future quote must reject: {pv_future}"
    );
    assert!(
        pv_future["rejections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.to_string().contains("price_stale")),
        "expected price_stale for future quote: {pv_future}"
    );

    // Stale quote (> max_quote_age_secs) must also reject.
    let stale_ts = clock.peek() - chrono::Duration::seconds(PROPOSED_MAX_QUOTE_AGE_SECS + 5);
    push_quote_at(&feed, stale_ts, dec!(1.10000), dec!(1.10020));
    let pv_stale = preview_ok(&srv, &sess).await;
    assert_eq!(
        pv_stale["decision"], "rejected",
        "stale quote must reject: {pv_stale}"
    );

    // Stale snapshot (> max_account_snapshot_age_secs) must reject equity_invalid in direct assessment.
    let store = SqliteMarketStore::open(&srv.engine.db_path).unwrap();
    let now = clock.peek();
    push_quote_at(&feed, now, dec!(1.10000), dec!(1.10020));
    let snap = broker.snapshot().unwrap();
    let stale_snap_at = now - chrono::Duration::seconds(PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS + 5);
    let mut health = OperationalHealth::new(600);
    health.beat(now);
    let eff = assess_ticket_honestly(
        &store,
        &base_trading_config(),
        &feed,
        &health,
        Some((stale_snap_at, &snap)),
        &PreviewOrderParams {
            symbol: "EURUSD".to_string(),
            direction: OrderDirection::Long,
            volume_lots: dec!(0.01),
            entry_worst: dec!(1.10050),
            stop_loss: dec!(1.09550),
            take_profit: Some(dec!(1.11500)),
        },
        now,
    );
    assert_eq!(eff.decision, ManualOrderDecision::Rejected);
    assert!(
        eff.rejections
            .iter()
            .any(|r| format!("{r:?}").contains("EquityInvalid")),
        "expected EquityInvalid for stale snapshot, got {:?}",
        eff.rejections
    );

    srv.shutdown().await;
}

// ── Criterion 5: A9 30s hold before UNCERTAIN -> REJECTED ──────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a9_uncertain_stop_loss_holds_until_30s_then_rejects_or_confirms_early() {
    // Subcase A: broker SL stays previous -> 29s still UNCERTAIN & entry blocked; 30s REJECTED & CLEAN.
    {
        let (_dir, db_path, clock, broker, srv, sess) = start_env(false).await;
        let pv = preview_ok(&srv, &sess).await;
        assert_eq!(pv["decision"], "allowed", "{pv}");
        let confirm = authed_post(
            srv.addr,
            &sess,
            "/v1/orders/confirm",
            &json!({
                "preview_id": pv["preview_id"],
                "client_request_key": "a9-open-1",
                "verdict_hash_sha256": pv["verdict_hash_sha256"],
                "warnings_hash_sha256": pv["warnings_hash_sha256"],
                "acknowledge_warnings": true
            }),
        )
        .await;
        assert_eq!(confirm.status, 200, "{}", confirm.body);
        let pid = confirm.json()["broker_position_id"]
            .as_str()
            .unwrap()
            .to_string();

        broker.set_tighten_mode(TightenMode::UnknownStaysOld);
        let t = authed_post(
            srv.addr,
            &sess,
            &format!("/v1/positions/{pid}/tighten-stop"),
            &json!({ "client_request_key": "a9-sl-1", "new_stop_loss": "1.09800" }),
        )
        .await;
        assert_eq!(t.status, 200, "{}", t.body);
        assert_eq!(t.json()["status"], "unknown", "{}", t.body);

        // Advance to 29 seconds after request -> must remain UNCERTAIN and block entry.
        clock.advance_secs(29);
        srv.engine
            .run_reconciliation_cycle_serialized("rec-a9-29".to_string(), "test".to_string())
            .await;
        let store = SqliteMarketStore::open(&db_path).unwrap();
        let rows = store
            .list_position_stop_loss_changes_for_key(TEST_ACCOUNT_ID, "a9-sl-1")
            .unwrap();
        assert_eq!(
            rows.last().unwrap().state,
            StopLossChangeState::Uncertain,
            "at 29s must stay Uncertain: {rows:?}"
        );
        let safety = store
            .query_account_safety_status(TEST_ACCOUNT_ID, clock.peek(), 600)
            .unwrap();
        assert!(!safety.entry_allowed, "at 29s entry must stay blocked");
        drop(store);

        // Advance +1 second (total 30s) -> must transition to REJECTED and return CLEAN.
        clock.advance_secs(1);
        srv.engine
            .run_reconciliation_cycle_serialized("rec-a9-30".to_string(), "test".to_string())
            .await;
        let store = SqliteMarketStore::open(&db_path).unwrap();
        let rows = store
            .list_position_stop_loss_changes_for_key(TEST_ACCOUNT_ID, "a9-sl-1")
            .unwrap();
        assert_eq!(
            rows.last().unwrap().state,
            StopLossChangeState::Rejected,
            "at 30s must become Rejected: {rows:?}"
        );
        let safety = store
            .query_account_safety_status(TEST_ACCOUNT_ID, clock.peek(), 600)
            .unwrap();
        assert!(safety.entry_allowed, "at 30s entry should be allowed again");
        srv.shutdown().await;
    }

    // Subcase B: broker SL moves to requested at second 20 -> CONFIRMED immediately (before 30s).
    {
        let (_dir, db_path, clock, broker, srv, sess) = start_env(false).await;
        let pv = preview_ok(&srv, &sess).await;
        let confirm = authed_post(
            srv.addr,
            &sess,
            "/v1/orders/confirm",
            &json!({
                "preview_id": pv["preview_id"],
                "client_request_key": "a9-open-2",
                "verdict_hash_sha256": pv["verdict_hash_sha256"],
                "warnings_hash_sha256": pv["warnings_hash_sha256"],
                "acknowledge_warnings": true
            }),
        )
        .await;
        let pid = confirm.json()["broker_position_id"]
            .as_str()
            .unwrap()
            .to_string();

        broker.set_tighten_mode(TightenMode::UnknownStaysOld);
        let t = authed_post(
            srv.addr,
            &sess,
            &format!("/v1/positions/{pid}/tighten-stop"),
            &json!({ "client_request_key": "a9-sl-2", "new_stop_loss": "1.09800" }),
        )
        .await;
        assert_eq!(t.json()["status"], "unknown");

        // At 20s broker applies the SL change -> immediately CONFIRMED.
        clock.advance_secs(20);
        broker.set_external_stop_loss(&pid, Some(dec!(1.09800)));
        srv.engine
            .run_reconciliation_cycle_serialized("rec-a9-20".to_string(), "test".to_string())
            .await;
        let store = SqliteMarketStore::open(&db_path).unwrap();
        let rows = store
            .list_position_stop_loss_changes_for_key(TEST_ACCOUNT_ID, "a9-sl-2")
            .unwrap();
        assert_eq!(
            rows.last().unwrap().state,
            StopLossChangeState::Confirmed,
            "at 20s with new broker SL must confirm: {rows:?}"
        );
        let safety = store
            .query_account_safety_status(TEST_ACCOUNT_ID, clock.peek(), 600)
            .unwrap();
        assert!(safety.entry_allowed, "confirmed SL at 20s allows entry");
        srv.shutdown().await;
    }
}
