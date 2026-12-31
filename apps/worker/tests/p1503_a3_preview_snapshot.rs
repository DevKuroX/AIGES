//! P15-03-A3: a reconciliation cycle that commits after `preview_order` / `set_entry_active`
//! took `now` but before the database was read must not make a legitimate request fail with
//! `clock rollback detected`. A real clock rollback (`now < observed_at`) must still be
//! refused on preview AND confirm (FR-RISK-08).
//!
//! Deterministic: `CommitOnNowClock` commits a fresh `CLEAN` reconciliation run (observed
//! 1 ms after the returned time) inside every `now()` call while armed, which is exactly the
//! "cycle commits right after `now` was taken" interleaving.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aiges_domain::config::{load_tier1_master_rules_v2, GapProfileAccessMode};
use aiges_domain::{
    load_cost_model, load_gap_profile_v2, AuthorizationOrigin, Clock, Decimal, DrawdownLimits,
    OrderAuthorizationProof, OrderDirection,
};
use aiges_execution::{
    AccountStateSnapshot, ExecutionAdapter, ExecutionError, MutationOutcome, OpenPositionRequest,
    OperationState, OperationStatus, OrderSnapshot, OrderState, OrderType, PositionSnapshot,
    PositionState, Side, TradingRequestType, TradingSnapshot,
};
use aiges_storage::SqliteMarketStore;
use aiges_worker::account_safety::run_reconciliation_cycle;
use aiges_worker::api::orders::{start_trading_server, RunningTradingServer};
use aiges_worker::manual_ticket::{
    default_unknown_event_context, load_cost_models_for_instruments, load_instrument_specs_toml,
    load_instrument_volume_limits_toml, ConfirmOrderParams, LiveQuote, ManualTradingConfig,
    PreviewOrderParams, QuoteFeedStore, SpreadLimitsConfig, PROPOSED_MANUAL_HOLDING_HORIZON_SECS,
    PROPOSED_MANUAL_TOKEN_TTL_SECS, PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS,
    PROPOSED_MAX_BROKER_LATENCY_MS, PROPOSED_MAX_QUOTE_AGE_SECS,
    PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS, PROPOSED_PREVIEW_TTL_SECS,
};
use aiges_worker::orders::SubmitOrderConfig;
use chrono::{DateTime, Utc};
use rust_decimal_macros::dec;
use serde_json::Value;
use tempfile::TempDir;

const TEST_ACCOUNT_ID: &str = "acc-a3-snapshot";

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

/// Fixed time for the reconciliation cycle written by the hook.
struct FixedClock(DateTime<Utc>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

struct CommitHook {
    db_path: PathBuf,
    broker: MockBroker,
    run_id: String,
    limits: DrawdownLimits,
    commits: AtomicU64,
}

/// Every `now()` advances 10 ms. While armed, each call first commits a `CLEAN`
/// reconciliation run observed 1 ms after the time it returns (another connection).
#[derive(Clone)]
struct CommitOnNowClock {
    ms: Arc<AtomicI64>,
    armed: Arc<AtomicBool>,
    hook: Arc<Mutex<Option<Arc<CommitHook>>>>,
}

impl CommitOnNowClock {
    fn new(iso: &str) -> Self {
        Self {
            ms: Arc::new(AtomicI64::new(parse_rfc3339(iso).timestamp_millis())),
            armed: Arc::new(AtomicBool::new(false)),
            hook: Arc::new(Mutex::new(None)),
        }
    }

    fn set(&self, dt: DateTime<Utc>) {
        self.ms.store(dt.timestamp_millis(), Ordering::SeqCst);
    }

    fn peek(&self) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp_millis(self.ms.load(Ordering::SeqCst)).unwrap()
    }
}

impl Clock for CommitOnNowClock {
    fn now(&self) -> DateTime<Utc> {
        let t = self.ms.fetch_add(10, Ordering::SeqCst) + 10;
        let now = DateTime::<Utc>::from_timestamp_millis(t).expect("valid timestamp");
        if self.armed.load(Ordering::SeqCst) {
            let hook = self.hook.lock().unwrap().clone();
            if let Some(h) = hook {
                commit_clean_cycle(&h, now + chrono::Duration::milliseconds(1));
            }
        }
        now
    }
}

fn commit_clean_cycle(h: &CommitHook, observed_at: DateTime<Utc>) {
    let n = h.commits.fetch_add(1, Ordering::SeqCst);
    let mut store = SqliteMarketStore::open(&h.db_path).expect("hook store");
    let report = run_reconciliation_cycle(
        &mut store,
        &h.broker,
        &format!("rec-a3-hook-{n}"),
        TEST_ACCOUNT_ID,
        &h.run_id,
        Some(&h.limits),
        "test-hook",
        &FixedClock(observed_at),
    )
    .expect("hook reconciliation cycle");
    assert_eq!(
        format!("{:?}", report.run.status),
        "Clean",
        "hook cycle must be CLEAN"
    );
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
    clock: CommitOnNowClock,
    state: Arc<Mutex<MockState>>,
    next_id: Arc<AtomicU64>,
}

impl MockBroker {
    fn new(clock: CommitOnNowClock, equity: Decimal) -> Self {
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
        unreachable!("unused in A3 test")
    }

    fn close_position(
        &self,
        _position_id: &str,
        _volume: Option<Decimal>,
        _idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        unreachable!("unused in A3 test")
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

impl MockBroker {
    fn open_calls(&self) -> usize {
        self.state.lock().unwrap().positions.len()
    }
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

fn drawdown_limits() -> DrawdownLimits {
    DrawdownLimits::from_toml_str(
        "max_daily_drawdown_pct = \"0.05\"\nmax_weekly_drawdown_pct = \"0.08\"\nmax_peak_drawdown_pct = \"0.15\"\n",
    )
    .unwrap()
}

fn preview_params() -> PreviewOrderParams {
    PreviewOrderParams {
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        volume_lots: dec!(0.01),
        entry_worst: dec!(1.10050),
        stop_loss: dec!(1.09550),
        take_profit: Some(dec!(1.11500)),
    }
}

fn rejections(body: &Value) -> String {
    body["rejections"].to_string()
}

struct Fixture {
    _dir: TempDir,
    db_path: PathBuf,
    clock: CommitOnNowClock,
    broker: MockBroker,
    srv: RunningTradingServer,
}

async fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    drop(SqliteMarketStore::open(&db_path).expect("open fresh DB"));
    let clock = CommitOnNowClock::new("2025-03-19T12:00:00Z");
    let broker = MockBroker::new(clock.clone(), dec!(10_000));
    let srv = start_trading_server(
        db_path.clone(),
        0,
        None,
        base_trading_config(),
        Arc::new(broker.clone()),
        Arc::new(clock.clone()),
        None,
        false,
        900,
        28_800,
    )
    .await
    .expect("start trading server");
    let act = srv.engine.set_entry_active("dev-a3", true, "siap").await;
    assert_eq!(act.status.as_u16(), 200, "activate: {}", act.body);
    *clock.hook.lock().unwrap() = Some(Arc::new(CommitHook {
        db_path: db_path.clone(),
        broker: broker.clone(),
        run_id: srv.engine.engine_run_id.clone(),
        limits: drawdown_limits(),
        commits: AtomicU64::new(0),
    }));
    Fixture {
        _dir: dir,
        db_path,
        clock,
        broker,
        srv,
    }
}

fn hook_commits(f: &Fixture) -> u64 {
    f.clock
        .hook
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .commits
        .load(Ordering::SeqCst)
}

/// Kriteria 1: a cycle committed right after `now` was taken must not refuse a legitimate
/// preview (fails on the old order: `now` before the database snapshot).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a3_preview_not_refused_when_cycle_commits_right_after_now() {
    let f = fixture().await;
    push_quote_at(
        &f.srv.engine.quote_feed,
        f.clock.peek(),
        dec!(1.10000),
        dec!(1.10020),
    );
    let before = hook_commits(&f);
    f.clock.armed.store(true, Ordering::SeqCst);
    let pv = f
        .srv
        .engine
        .preview_order("sess-a3", "dev-a3", preview_params())
        .await;
    f.clock.armed.store(false, Ordering::SeqCst);
    assert!(
        hook_commits(&f) > before,
        "the hook must have committed at least one cycle during preview"
    );
    assert_eq!(pv.status.as_u16(), 200, "preview: {}", pv.body);
    assert!(
        !rejections(&pv.body).contains("clock rollback"),
        "legitimate preview refused by a cycle committed after now: {}",
        pv.body
    );
    assert_eq!(pv.body["decision"], "allowed", "preview: {}", pv.body);
    assert_eq!(f.broker.open_calls(), 0);
    f.srv.shutdown().await;
}

/// The status returned by `set_entry_active` reads the gate the same way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a3_entry_status_not_refused_when_cycle_commits_right_after_now() {
    let f = fixture().await;
    f.clock.armed.store(true, Ordering::SeqCst);
    let act = f.srv.engine.set_entry_active("dev-a3", true, "lagi").await;
    f.clock.armed.store(false, Ordering::SeqCst);
    assert_eq!(act.status.as_u16(), 200, "activate: {}", act.body);
    assert!(
        !act.body.to_string().contains("clock rollback"),
        "entry status refused by a cycle committed after now: {}",
        act.body
    );
    assert_eq!(act.body["entry_allowed"], true, "activate: {}", act.body);
    f.srv.shutdown().await;
}

/// Kriteria 2: a real rollback (`now` earlier than the latest `observed_at`) is still
/// refused on preview, and on confirm with zero broker mutations.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a3_real_clock_rollback_still_refused_on_preview_and_confirm() {
    let f = fixture().await;
    let hook = f.clock.hook.lock().unwrap().clone().unwrap();

    // Preview while healthy.
    push_quote_at(
        &f.srv.engine.quote_feed,
        f.clock.peek(),
        dec!(1.10000),
        dec!(1.10020),
    );
    let pv = f
        .srv
        .engine
        .preview_order("sess-a3", "dev-a3", preview_params())
        .await;
    assert_eq!(pv.body["decision"], "allowed", "preview: {}", pv.body);

    // A cycle observed 5 s in the future, then the clock stays behind it: real rollback.
    let t = f.clock.peek();
    commit_clean_cycle(&hook, t + chrono::Duration::seconds(5));
    f.clock.set(t + chrono::Duration::seconds(1));
    push_quote_at(
        &f.srv.engine.quote_feed,
        f.clock.peek(),
        dec!(1.10000),
        dec!(1.10020),
    );

    let cf = f
        .srv
        .engine
        .confirm_order(
            "sess-a3",
            "dev-a3",
            AuthorizationOrigin::Manual,
            ConfirmOrderParams {
                client_request_key: "a3-rollback-confirm-0001".to_string(),
                preview_id: pv.body["preview_id"].as_str().unwrap().to_string(),
                verdict_hash_sha256: pv.body["verdict_hash_sha256"].as_str().unwrap().to_string(),
                warnings_hash_sha256: pv.body["warnings_hash_sha256"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                acknowledge_warnings: true,
                symbol: None,
                direction: None,
                volume_lots: None,
                entry_worst: None,
                stop_loss: None,
                take_profit: None,
            },
        )
        .await;
    assert_eq!(cf.status.as_u16(), 409, "confirm: {}", cf.body);
    assert!(
        rejections(&cf.body).contains("clock rollback detected"),
        "confirm must be refused for clock rollback: {}",
        cf.body
    );
    assert_eq!(f.broker.open_calls(), 0, "no broker mutation on rollback");

    let pv2 = f
        .srv
        .engine
        .preview_order("sess-a3", "dev-a3", preview_params())
        .await;
    assert_ne!(pv2.body["decision"], "allowed", "preview: {}", pv2.body);
    assert!(
        rejections(&pv2.body).contains("clock rollback detected"),
        "preview must be refused for clock rollback: {}",
        pv2.body
    );
    assert!(pv2.body["preview_id"].is_null());
    assert_eq!(f.broker.open_calls(), 0);
    let _ = &f.db_path;
    f.srv.shutdown().await;
}

/// P15-03-A6: a cycle that ends in an error keeps its cause in the `FAILED` run (before the
/// fix only "reconciliation cycle error" was stored), and entry stays blocked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a6_failed_cycle_records_its_cause() {
    let f = fixture().await;
    {
        // Another engine run takes over: this engine's cycles must now fail with a cause.
        let mut store = SqliteMarketStore::open(&f.db_path).unwrap();
        store
            .register_engine_run("srv-a6-other", 1, "test", &f.clock)
            .unwrap();
    }
    f.srv
        .engine
        .run_reconciliation_cycle_serialized("rec-a6-fail".to_string(), "test".to_string())
        .await;
    let conn = rusqlite::Connection::open(&f.db_path).unwrap();
    let (status, summary): (String, String) = conn
        .query_row(
            "SELECT status, summary FROM reconciliation_runs WHERE reconcile_id = 'rec-a6-fail'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, "FAILED");
    assert!(
        summary.starts_with("reconciliation cycle error: validation failure: engine_run_id")
            && summary.contains("does not match latest run 'srv-a6-other'"),
        "cause must be recorded, got: {summary}"
    );
    let finding: String = conn
        .query_row(
            "SELECT detail FROM reconciliation_findings WHERE reconcile_id = 'rec-a6-fail'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(finding, summary);
    push_quote_at(
        &f.srv.engine.quote_feed,
        f.clock.peek(),
        dec!(1.10000),
        dec!(1.10020),
    );
    let pv = f
        .srv
        .engine
        .preview_order("sess-a6", "dev-a3", preview_params())
        .await;
    assert_ne!(
        pv.body["decision"], "allowed",
        "FAILED cycle must block: {}",
        pv.body
    );
    assert_eq!(f.broker.open_calls(), 0);
    f.srv.shutdown().await;
}
