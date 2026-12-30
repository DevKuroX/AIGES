//! P21-04-A10 tests: single Clock source per API/trading server process.
//!
//! 1. `a10_kill_switch_via_api_uses_injected_clock_for_record_and_token_ordering`:
//!    verifies that kill-switch activate/deactivate and command audit records use the
//!    injected clock, that a token issued before activation is rejected with
//!    `token_issued_before_kill_switch`, and that an order authorized after reopening
//!    succeeds.
//! 2. `a10_guard_no_system_clock_or_utc_now_outside_entry_points`:
//!    guardrail ensuring `Utc::now` never appears in `apps/worker/src/api/` or
//!    `apps/worker/src/manual_ticket.rs`, and `SystemClock` only appears in the CLI
//!    entry points (`serve_with_session_limits` and `run_serve_trading_cli`).

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aiges_domain::config::{load_tier1_master_rules_v2, GapProfileAccessMode};
use aiges_domain::{
    load_cost_model, load_gap_profile_v2, AuthorizationOrigin, Clock,
    ConsumeAuthorizationTokenRequest, Decimal, DrawdownLimits, IssueAuthorizationTokenRequest,
    OrderAuthorizationProof, OrderDirection, REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH,
};
use aiges_execution::{
    AccountStateSnapshot, ExecutionAdapter, ExecutionError, MutationOutcome, OpenPositionRequest,
    OperationState, OperationStatus, OrderSnapshot, OrderState, OrderType, PositionSnapshot,
    PositionState, Side, TradingRequestType, TradingSnapshot,
};
use aiges_storage::{add_api_device, hash_api_device_token, SqliteMarketStore};
use aiges_worker::api::orders::{start_trading_server, RunningTradingServer};
use aiges_worker::manual_ticket::{
    default_unknown_event_context, load_cost_models_for_instruments, load_instrument_specs_toml,
    load_instrument_volume_limits_toml, LiveQuote, ManualTradingConfig, QuoteFeedStore,
    SpreadLimitsConfig, PROPOSED_MANUAL_HOLDING_HORIZON_SECS, PROPOSED_MANUAL_TOKEN_TTL_SECS,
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

const TEST_ACCOUNT_ID: &str = "acc-a10-clock";
const HASH_REQ: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_VERDICT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_WARNINGS: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn parse_rfc3339(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .unwrap_or_else(|e| panic!("invalid RFC3339 timestamp '{s}': {e}"))
        .with_timezone(&Utc)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

#[derive(Clone)]
struct ControllableClock(Arc<AtomicI64>);

impl ControllableClock {
    fn new(iso: &str) -> Self {
        Self(Arc::new(AtomicI64::new(
            parse_rfc3339(iso).timestamp_millis(),
        )))
    }

    fn set(&self, dt: DateTime<Utc>) {
        self.0.store(dt.timestamp_millis(), Ordering::SeqCst);
    }
}

impl Clock for ControllableClock {
    fn now(&self) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp_millis(self.0.load(Ordering::SeqCst))
            .expect("valid timestamp")
    }
}

#[derive(Default)]
struct MockState {
    equity: Decimal,
    balance: Decimal,
    used_margin: Decimal,
    positions: Vec<PositionSnapshot>,
    orders: Vec<OrderSnapshot>,
    ops: HashMap<String, OperationState>,
}

#[derive(Clone)]
struct MockBroker {
    clock: ControllableClock,
    state: Arc<Mutex<MockState>>,
    next_id: Arc<AtomicU64>,
}

impl MockBroker {
    fn new(clock: ControllableClock, equity: Decimal) -> Self {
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
        let now = self.clock.now();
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
        _sl_order_id: &str,
        _new_stop_loss: Decimal,
        _side: Side,
        _current_stop_loss: Decimal,
        _idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        unreachable!("unused in A10 test")
    }

    fn close_position(
        &self,
        _position_id: &str,
        _volume: Option<Decimal>,
        _idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        unreachable!("unused in A10 test")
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
            .unwrap_or_else(|e| panic!("invalid JSON ({}): {e}\n{}", self.status, self.body))
    }
}

#[derive(Clone)]
struct SessionCreds {
    cookie: String,
    csrf: String,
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
        token_ttl_secs: PROPOSED_MANUAL_TOKEN_TTL_SECS,
        min_unknown_resolution_secs: PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS,
        max_account_snapshot_age_secs: PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS,
        max_broker_latency_ms: PROPOSED_MAX_BROKER_LATENCY_MS,
        max_holding_horizon_secs: PROPOSED_MANUAL_HOLDING_HORIZON_SECS,
        reconcile_interval_secs: 60,
        reconcile_interval_override: Some(Duration::from_secs(3600)),
        max_reconcile_age_secs: 600,
        poll_cfg: SubmitOrderConfig::new(Duration::from_millis(5), 5),
        economic_calendar_available: false,
        event_context: default_unknown_event_context(),
    }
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

async fn preview_and_confirm(
    srv: &RunningTradingServer,
    sess: &SessionCreds,
    key: &str,
) -> HttpResp {
    let pv = authed_post(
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
    assert_eq!(pv.status, 200, "preview failed: {}", pv.body);
    let p = pv.json();
    authed_post(
        srv.addr,
        sess,
        "/v1/orders/confirm",
        &json!({
            "client_request_key": key,
            "preview_id": p["preview_id"],
            "verdict_hash_sha256": p["verdict_hash_sha256"],
            "warnings_hash_sha256": p["warnings_hash_sha256"],
            "acknowledge_warnings": true,
        }),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a10_kill_switch_via_api_uses_injected_clock_for_record_and_token_ordering() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    let t0 = parse_rfc3339("2025-03-15T12:00:00Z");
    let t_order1 = parse_rfc3339("2025-03-15T12:00:05Z");
    let t_tok_before = parse_rfc3339("2025-03-15T12:00:10Z");
    let t_ks_on = parse_rfc3339("2025-03-15T12:00:20Z");
    let t_ks_off = parse_rfc3339("2025-03-15T12:00:30Z");
    let t_after = parse_rfc3339("2025-03-15T12:00:40Z");

    let tok = "devtok-a10-0000111122223333";
    {
        let mut store = SqliteMarketStore::open(&db_path).expect("open fresh DB");
        add_api_device(
            &mut store,
            "laptop-a10",
            "Laptop A10",
            &hash_api_device_token(tok),
            "owner",
            t0,
        )
        .unwrap();
    }

    let clock = ControllableClock::new("2025-03-15T12:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_trading_server(
        db_path.clone(),
        0,
        None,
        base_trading_config(),
        Arc::new(broker),
        Arc::new(clock.clone()),
        None,
        false,
        900,
        28_800,
    )
    .await
    .expect("start trading server");
    let sess = login(srv.addr, tok).await;

    let act = authed_post(
        srv.addr,
        &sess,
        "/v1/entry/activate",
        &json!({ "reason": "siap" }),
    )
    .await;
    assert_eq!(act.status, 200, "entry activate failed: {}", act.body);

    // Order 1 at t_order1: command audit record must carry the injected clock time (not Utc::now).
    clock.set(t_order1);
    push_quote_at(
        &srv.engine.quote_feed,
        t_order1,
        dec!(1.10000),
        dec!(1.10020),
    );
    let ord1 = preview_and_confirm(&srv, &sess, "a10-ord-1").await;
    assert_eq!(ord1.status, 200, "order 1 failed: {}", ord1.body);
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let rec: String = conn
            .query_row(
                "SELECT recorded_at FROM api_command_events
                 WHERE command = 'POST /v1/orders/confirm' ORDER BY event_seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            parse_rfc3339(&rec),
            t_order1,
            "confirm command audit must use injected clock, got {rec}"
        );
    }

    // Issue a token at t_tok_before (before kill switch activation).
    clock.set(t_tok_before);
    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        store
            .issue_authorization_token(
                &IssueAuthorizationTokenRequest {
                    token_id: "tok-a10-before".to_string(),
                    request_hash_sha256: HASH_REQ.to_string(),
                    account_id: TEST_ACCOUNT_ID.to_string(),
                    symbol: "EURUSD".to_string(),
                    direction: OrderDirection::Long,
                    max_volume: dec!(0.01),
                    worst_price: dec!(1.10050),
                    stop_loss: dec!(1.09550),
                    origin: AuthorizationOrigin::Manual,
                    verdict_hash_sha256: HASH_VERDICT.to_string(),
                    warnings_hash_sha256: HASH_WARNINGS.to_string(),
                    actor: "owner-manual".to_string(),
                    ttl_seconds: 300,
                },
                &clock,
            )
            .unwrap();
    }

    // Activate kill switch via API at t_ks_on.
    clock.set(t_ks_on);
    let ks_on = authed_post(
        srv.addr,
        &sess,
        "/v1/kill-switch/activate",
        &json!({ "scope": TEST_ACCOUNT_ID, "reason": "uji jam tunggal" }),
    )
    .await;
    assert_eq!(ks_on.status, 200, "ks activate failed: {}", ks_on.body);
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let (state, rec): (String, String) = conn
            .query_row(
                "SELECT state, recorded_at FROM kill_switch_events
                 WHERE scope_key = ?1 ORDER BY event_seq DESC LIMIT 1",
                rusqlite::params![TEST_ACCOUNT_ID],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(state, "active");
        assert_eq!(
            parse_rfc3339(&rec),
            t_ks_on,
            "kill switch activation must be recorded at injected clock T"
        );
        let cmd_rec: String = conn
            .query_row(
                "SELECT recorded_at FROM api_command_events
                 WHERE command = 'POST /v1/kill-switch/activate' ORDER BY event_seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            parse_rfc3339(&cmd_rec),
            t_ks_on,
            "kill switch command audit must use injected clock T"
        );
    }

    // Deactivate kill switch via API at t_ks_off.
    clock.set(t_ks_off);
    let ks_off = authed_post(
        srv.addr,
        &sess,
        "/v1/kill-switch/deactivate",
        &json!({
            "scope": TEST_ACCOUNT_ID,
            "confirm": "BUKA KILL SWITCH",
            "reason": "selesai uji"
        }),
    )
    .await;
    assert_eq!(ks_off.status, 200, "ks deactivate failed: {}", ks_off.body);
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let (state, rec): (String, String) = conn
            .query_row(
                "SELECT state, recorded_at FROM kill_switch_events
                 WHERE scope_key = ?1 ORDER BY event_seq DESC LIMIT 1",
                rusqlite::params![TEST_ACCOUNT_ID],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(state, "inactive");
        assert_eq!(
            parse_rfc3339(&rec),
            t_ks_off,
            "kill switch deactivation must be recorded at injected clock"
        );
    }

    // At t_after: token issued before T_ks_on MUST be rejected; new order after reopening succeeds.
    clock.set(t_after);
    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        let err = store
            .consume_authorization_token(
                &ConsumeAuthorizationTokenRequest {
                    token_id: "tok-a10-before".to_string(),
                    consumption_id: "cons-a10-before".to_string(),
                    request_hash_sha256: HASH_REQ.to_string(),
                    account_id: TEST_ACCOUNT_ID.to_string(),
                    symbol: "EURUSD".to_string(),
                    direction: OrderDirection::Long,
                    requested_volume: dec!(0.01),
                    requested_price: dec!(1.10020),
                    requested_stop_loss: dec!(1.09550),
                    origin: AuthorizationOrigin::Manual,
                    verdict_hash_sha256: HASH_VERDICT.to_string(),
                    warnings_hash_sha256: HASH_WARNINGS.to_string(),
                    actor: "owner-manual".to_string(),
                },
                &clock,
            )
            .expect_err("token issued before kill switch must be rejected");
        assert!(
            err.to_string().contains("token_revoked")
                || err
                    .to_string()
                    .contains(REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH),
            "expected token_revoked or {REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH}, got: {err}"
        );
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let revoked_at: String = conn
            .query_row(
                "SELECT recorded_at FROM authorization_token_events
                 WHERE token_id = 'tok-a10-before' AND event_kind = 'REVOKED'
                 ORDER BY event_seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            parse_rfc3339(&revoked_at),
            t_ks_on,
            "token revocation triggered by kill switch must use injected clock T"
        );
    }

    // Re-activate entry if needed after kill switch, push fresh quote, confirm order 2.
    let react = authed_post(
        srv.addr,
        &sess,
        "/v1/entry/activate",
        &json!({ "reason": "buka kembali" }),
    )
    .await;
    assert_eq!(react.status, 200, "re-activate failed: {}", react.body);
    push_quote_at(
        &srv.engine.quote_feed,
        t_after,
        dec!(1.10000),
        dec!(1.10020),
    );
    let ord2 = preview_and_confirm(&srv, &sess, "a10-ord-2").await;
    assert_eq!(
        ord2.status, 200,
        "order after kill switch reopen must succeed: {}",
        ord2.body
    );

    srv.shutdown().await;
}

/// Returns non-comment, non-import, non-`#[cfg(test)]` code lines with `(line_no, enclosing_fn, text)`.
fn scan_code_lines(src: &str) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    let mut depth: i32 = 0;
    let mut in_block_comment = false;
    let mut pending_test_cfg = false;
    let mut test_depth: Option<i32> = None;
    let mut current_fn = String::new();
    let mut fn_depth: Option<i32> = None;

    for (idx, raw) in src.lines().enumerate() {
        let mut clean = String::new();
        let bytes = raw.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if in_block_comment {
                if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    in_block_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
            } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                break;
            } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                in_block_comment = true;
                i += 2;
            } else {
                clean.push(bytes[i] as char);
                i += 1;
            }
        }
        let trimmed = clean.trim();

        if test_depth.is_none() && trimmed.starts_with("#[cfg(test)]") {
            pending_test_cfg = true;
            continue;
        }
        if pending_test_cfg {
            if trimmed.contains('{') {
                test_depth = Some(depth);
                pending_test_cfg = false;
            } else if trimmed.ends_with(';') {
                pending_test_cfg = false;
            }
        }

        // Track top-level/impl function names before adjusting brace depth.
        if test_depth.is_none() {
            if let Some(pos) = trimmed.find("fn ") {
                let prefix = &trimmed[..pos];
                let is_decl = prefix.is_empty()
                    || prefix
                        .split_whitespace()
                        .all(|w| matches!(w, "pub" | "pub(crate)" | "async" | "unsafe" | "const"));
                if is_decl {
                    let rest = &trimmed[pos + 3..];
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !name.is_empty() && fn_depth.is_none() {
                        current_fn = name;
                        fn_depth = Some(depth);
                    }
                }
            }
        }

        if test_depth.is_none() && !trimmed.starts_with("use ") && !trimmed.is_empty() {
            out.push((idx + 1, current_fn.clone(), clean.clone()));
        }

        for ch in clean.chars() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if let Some(td) = test_depth {
                        if depth <= td {
                            test_depth = None;
                        }
                    }
                    if let Some(fd) = fn_depth {
                        if depth <= fd {
                            fn_depth = None;
                            current_fn.clear();
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[test]
fn a10_guard_no_system_clock_or_utc_now_outside_entry_points() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let specs: [(&str, Option<&str>); 5] = [
        ("src/api/server.rs", Some("serve_with_session_limits")),
        ("src/api/orders.rs", Some("run_serve_trading_cli")),
        ("src/api/auth.rs", None),
        ("src/api/mod.rs", None),
        ("src/manual_ticket.rs", None),
    ];

    let mut violations = Vec::new();
    for (rel, allowed_fn) in specs {
        let path = manifest.join(rel);
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let mut sys_count = 0usize;
        for (line_no, fn_name, text) in scan_code_lines(&src) {
            if text.contains("Utc::now") {
                violations.push(format!("{rel}:{line_no} ({fn_name}): Utc::now forbidden"));
            }
            if text.contains("SystemClock") {
                sys_count += 1;
                if allowed_fn != Some(fn_name.as_str()) {
                    violations.push(format!(
                        "{rel}:{line_no} ({fn_name}): SystemClock forbidden outside {allowed_fn:?}"
                    ));
                }
            }
        }
        if let Some(expected_fn) = allowed_fn {
            assert_eq!(
                sys_count, 1,
                "{rel}: expected exactly 1 SystemClock (in {expected_fn}), found {sys_count}"
            );
        }
    }
    assert!(
        violations.is_empty(),
        "clock source guard failed:\n{}",
        violations.join("\n")
    );
}
