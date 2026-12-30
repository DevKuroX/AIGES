//! Manual order Engine API routes and `serve-trading` runtime (`P21-04`, `P2-E1`).
//!
//! Every command route is declared in [`trading_command_routes`] and routed through the
//! existing `P14-10` `guard_middleware` (Host, Origin, Content-Type, 16 KiB body limit,
//! session cookie, CSRF header, security headers, audit log). Every request struct uses
//! `#[serde(deny_unknown_fields)]` and actor always comes from the authenticated session,
//! never from the request body.
//!
//! `serve-api` does NOT mount these routes (`ApiState::trading` is `None`).

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aiges_data::providers::exness::{ExnessBlockingClient, ExnessCredentials};
use aiges_domain::config::{load_tier1_master_rules_v2, GapProfileAccessMode};
use aiges_domain::{
    decimal_to_canonical_text, load_cost_model, load_gap_profile_v2, load_venue_holidays_config,
    validate_safe_id, AuthorizationOrigin, Clock, Decimal, DrawdownLimits, OrderDirection,
    OrderLifecycleState, PROPOSED_RECONCILE_INTERVAL_SECS, PROPOSED_RECONCILE_MAX_AGE_SECS,
};
use aiges_execution::{ExecutionAdapter, ExnessExecutionAdapter, PositionState};
use aiges_storage::{open_api_write_store, SqliteMarketStore};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;
use clap::Args;
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::api::auth::{LoginRateLimiter, SessionStore};
use crate::api::server::{
    api_json, audit, bad_request, build_base_router, db_err_503, guard_middleware, json_error,
    json_response, open_ro, parse_command_json, shutdown_signal, ApiState, AuditLimiter,
    AuthenticatedDevice, ValidatedBody, DEFAULT_SESSION_ABSOLUTE_SECONDS,
    DEFAULT_SESSION_IDLE_SECONDS,
};
use crate::clock::SystemClock;
use crate::exness_credentials::load_exness_demo_credentials;
use crate::instance_lock::{canonicalize_db_path, InstanceLock};
use crate::manual_ticket::{
    default_unknown_event_context, format_position_json, load_cost_models_for_instruments,
    load_instrument_specs_toml, load_instrument_volume_limits_toml, spawn_quote_feed_task,
    ConfirmOrderParams, EngineResponse, ManualTradingConfig, ManualTradingEngine,
    PreviewOrderParams, QuoteFeedStore, SpreadLimitsConfig, PROPOSED_MANUAL_HOLDING_HORIZON_SECS,
    PROPOSED_MANUAL_TOKEN_TTL_SECS, PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS,
    PROPOSED_MAX_BROKER_LATENCY_MS, PROPOSED_MAX_QUOTE_AGE_SECS,
    PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS, PROPOSED_PREVIEW_TTL_SECS,
};
use crate::orders::SubmitOrderConfig;

const ORDERS_DB_BUSY_MS: u64 = 500;

/// Single source of truth describing every mutating trading route guarded by `P14-10`.
/// Automated route-guard tests iterate over this exact slice so no new route can slip past guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandRouteSpec {
    pub method: &'static str,
    pub pattern: &'static str,
    pub label: &'static str,
    pub requires_session: bool,
}

const TRADING_COMMAND_ROUTES: &[CommandRouteSpec] = &[
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/orders/preview",
        label: "POST /v1/orders/preview",
        requires_session: true,
    },
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/orders/confirm",
        label: "POST /v1/orders/confirm",
        requires_session: true,
    },
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/positions/{id}/close",
        label: "POST /v1/positions/{id}/close",
        requires_session: true,
    },
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/positions/{id}/tighten-stop",
        label: "POST /v1/positions/{id}/tighten-stop",
        requires_session: true,
    },
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/entry/activate",
        label: "POST /v1/entry/activate",
        requires_session: true,
    },
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/entry/deactivate",
        label: "POST /v1/entry/deactivate",
        requires_session: true,
    },
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/orders/{id}/resolve",
        label: "POST /v1/orders/{id}/resolve",
        requires_session: true,
    },
    CommandRouteSpec {
        method: "POST",
        pattern: "/v1/positions/{id}/acknowledge",
        label: "POST /v1/positions/{id}/acknowledge",
        requires_session: true,
    },
];

pub fn trading_command_routes() -> &'static [CommandRouteSpec] {
    TRADING_COMMAND_ROUTES
}

/// Matches a concrete HTTP method + path against [`TRADING_COMMAND_ROUTES`].
pub fn match_trading_command_route(method: &str, path: &str) -> Option<&'static CommandRouteSpec> {
    TRADING_COMMAND_ROUTES
        .iter()
        .find(|spec| spec.method == method && route_pattern_matches(spec.pattern, path))
}

fn route_pattern_matches(pattern: &str, path: &str) -> bool {
    let p_segs: Vec<&str> = pattern.split('/').collect();
    let r_segs: Vec<&str> = path.split('/').collect();
    if p_segs.len() != r_segs.len() {
        return false;
    }
    p_segs.iter().zip(r_segs.iter()).all(|(ps, rs)| {
        if ps.starts_with('{') && ps.ends_with('}') {
            !rs.is_empty() && !rs.contains('/')
        } else {
            ps == rs
        }
    })
}

/// Attaches every trading read and command route onto the base `serve-api` router.
pub(crate) fn mount_trading_routes(router: Router<ApiState>) -> Router<ApiState> {
    router
        .route("/v1/orders/preview", post(handle_preview))
        .route("/v1/orders/confirm", post(handle_confirm))
        .route("/v1/orders", get(handle_list_orders))
        .route("/v1/orders/{id}/resolve", post(handle_resolve_unknown))
        .route("/v1/positions", get(handle_list_positions))
        .route("/v1/positions/{id}/close", post(handle_close_position))
        .route("/v1/positions/{id}/tighten-stop", post(handle_tighten_stop))
        .route(
            "/v1/positions/{id}/acknowledge",
            post(handle_acknowledge_position),
        )
        .route("/v1/account-safety", get(handle_account_safety))
        .route("/v1/entry/activate", post(handle_entry_activate))
        .route("/v1/entry/deactivate", post(handle_entry_deactivate))
}

fn require_trading(state: &ApiState) -> Result<Arc<ManualTradingEngine>, Response> {
    state
        .trading
        .clone()
        .ok_or_else(|| json_error(StatusCode::METHOD_NOT_ALLOWED, "trading_disabled"))
}

fn emit_engine_response(
    state: &ApiState,
    device_id: &str,
    command_label: &str,
    resp: EngineResponse,
) -> Response {
    if !resp.command_audited {
        audit(
            state,
            device_id,
            command_label,
            resp.audit_result,
            &resp.audit_reason,
        );
    }
    json_response(resp.status, resp.body)
}

// ── Request DTOs (strict deny_unknown_fields; NO actor/origin fields!) ─────

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewHttpRequest {
    symbol: String,
    direction: OrderDirection,
    volume_lots: Decimal,
    entry_worst: Decimal,
    stop_loss: Decimal,
    take_profit: Option<Decimal>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseHttpRequest {
    client_request_key: String,
    volume_lots: Option<Decimal>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TightenStopHttpRequest {
    client_request_key: String,
    new_stop_loss: Decimal,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryActionHttpRequest {
    reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolveHttpRequest {
    target: String,
    choice: String,
    broker_position_id: Option<String>,
    reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AcknowledgeHttpRequest {
    kind: String,
    direction: OrderDirection,
    volume_lots: Decimal,
    stop_loss: Option<Decimal>,
    reason: String,
}

// ── Command handlers ───────────────────────────────────────────────────────

async fn handle_preview(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/orders/preview";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: PreviewHttpRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let resp = engine
        .preview_order(
            &auth.session_id,
            &auth.device_id,
            PreviewOrderParams {
                symbol: req.symbol,
                direction: req.direction,
                volume_lots: req.volume_lots,
                entry_worst: req.entry_worst,
                stop_loss: req.stop_loss,
                take_profit: req.take_profit,
            },
        )
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

async fn handle_confirm(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/orders/confirm";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: ConfirmOrderParams = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    // Actor and origin are ALWAYS bound to the authenticated human session.
    let resp = engine
        .confirm_order(
            &auth.session_id,
            &auth.device_id,
            AuthorizationOrigin::Manual,
            req,
        )
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

async fn handle_close_position(
    State(state): State<ApiState>,
    Path(position_id): Path<String>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/positions/{id}/close";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: CloseHttpRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let resp = engine
        .request_close_position(
            &auth.device_id,
            &position_id,
            &req.client_request_key,
            req.volume_lots,
        )
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

async fn handle_tighten_stop(
    State(state): State<ApiState>,
    Path(position_id): Path<String>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/positions/{id}/tighten-stop";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: TightenStopHttpRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let resp = engine
        .request_tighten_stop_loss(
            &auth.device_id,
            &position_id,
            &req.client_request_key,
            req.new_stop_loss,
        )
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

async fn handle_entry_activate(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/entry/activate";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: EntryActionHttpRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let resp = engine
        .set_entry_active(&auth.device_id, true, &req.reason)
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

async fn handle_entry_deactivate(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/entry/deactivate";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: EntryActionHttpRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let resp = engine
        .set_entry_active(&auth.device_id, false, &req.reason)
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

async fn handle_resolve_unknown(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/orders/{id}/resolve";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: ResolveHttpRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let resp = engine
        .resolve_unknown(
            &auth.device_id,
            &id,
            &req.target,
            &req.choice,
            req.broker_position_id,
            &req.reason,
        )
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

async fn handle_acknowledge_position(
    State(state): State<ApiState>,
    Path(position_id): Path<String>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    const LABEL: &str = "POST /v1/positions/{id}/acknowledge";
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let req: AcknowledgeHttpRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(&state, &auth.device_id, LABEL, "rejected", code);
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let resp = engine
        .acknowledge_position(
            &auth.device_id,
            &position_id,
            &req.kind,
            req.direction,
            req.volume_lots,
            req.stop_loss,
            &req.reason,
        )
        .await;
    emit_engine_response(&state, &auth.device_id, LABEL, resp)
}

// ── Read handlers (loopback GET, no session required) ──────────────────────

#[derive(Debug, Deserialize)]
struct OrdersQueryParams {
    state: Option<String>,
    limit: Option<String>,
    #[serde(flatten)]
    extra: HashMap<String, String>,
}

async fn handle_list_orders(
    State(state): State<ApiState>,
    Query(params): Query<OrdersQueryParams>,
) -> Response {
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    if !params.extra.is_empty() {
        return bad_request("unknown query parameter");
    }
    let state_filter = match params.state {
        None => None,
        Some(raw) => match OrderLifecycleState::parse(raw.trim()) {
            Some(s) => Some(s),
            None => return bad_request("invalid order state filter"),
        },
    };
    let limit: usize = match params.limit {
        None => 50,
        Some(s) => match s.parse::<usize>() {
            Ok(n) if (1..=200).contains(&n) => n,
            _ => return bad_request("limit must be an integer between 1 and 200"),
        },
    };
    let store = match open_ro(&state) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let orders = match store.list_recent_orders_for_account(
        &engine.config.account_id,
        state_filter,
        limit,
    ) {
        Ok(list) => list,
        Err(_) => return db_err_503(),
    };
    let closes = match store.list_recent_closes_for_account(&engine.config.account_id, limit) {
        Ok(list) => list,
        Err(_) => return db_err_503(),
    };
    let orders_json: Vec<serde_json::Value> = orders
        .into_iter()
        .map(|o| {
            serde_json::json!({
                "order_id": o.order_id,
                "symbol": o.symbol,
                "direction": o.direction.as_str(),
                "requested_volume": decimal_to_canonical_text(&o.requested_volume),
                "worst_price": decimal_to_canonical_text(&o.worst_price),
                "stop_loss": decimal_to_canonical_text(&o.stop_loss),
                "state": o.state.as_str(),
                "protection_status": o.protection_status.as_str(),
                "broker_position_id": o.broker_position_id,
                "operation_id": o.operation_id,
                "reason_code": o.reason_code,
                "reason_detail": o.reason_detail,
                "alarm_code": o.alarm_code,
                "kill_switch_event_seq": o.kill_switch_event_seq,
                "actor": o.actor,
                "created_at": o.created_at.to_rfc3339(),
                "updated_at": o.updated_at.to_rfc3339(),
            })
        })
        .collect();
    let closes_json: Vec<serde_json::Value> = closes
        .into_iter()
        .map(|c| {
            serde_json::json!({
                "close_id": c.close_id,
                "broker_position_id": c.broker_position_id,
                "requested_volume": c.requested_volume.as_ref().map(decimal_to_canonical_text),
                "baseline_position_volume": decimal_to_canonical_text(&c.baseline_position_volume),
                "state": c.state.as_str(),
                "operation_id": c.operation_id,
                "reason_code": c.reason_code,
                "reason_detail": c.reason_detail,
                "actor": c.actor,
                "created_at": c.created_at.to_rfc3339(),
                "updated_at": c.updated_at.to_rfc3339(),
            })
        })
        .collect();
    api_json(serde_json::json!({
        "api_version": "v1",
        "generated_at": engine.clock.now().to_rfc3339(),
        "account_id": engine.config.account_id,
        "orders": orders_json,
        "closes": closes_json,
    }))
}

async fn handle_list_positions(State(state): State<ApiState>) -> Response {
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let cached = engine.cached_snapshot();
    let now = engine.clock.now();
    match cached {
        Some((obs_at, snap)) => {
            let age_secs = (now - obs_at).num_seconds().max(0);
            let positions: Vec<serde_json::Value> = snap
                .positions
                .iter()
                .filter(|p| p.state == PositionState::Open)
                .map(|p| format_position_json(&snap, p))
                .collect();
            api_json(serde_json::json!({
                "api_version": "v1",
                "generated_at": now.to_rfc3339(),
                "account_id": engine.config.account_id,
                "snapshot_available": true,
                "snapshot_observed_at": obs_at.to_rfc3339(),
                "snapshot_age_seconds": age_secs,
                "account_equity": decimal_to_canonical_text(&snap.account_state.equity),
                "account_balance": decimal_to_canonical_text(&snap.account_state.balance),
                "account_margin_used": decimal_to_canonical_text(&snap.account_state.used_margin),
                "positions": positions,
            }))
        }
        None => api_json(serde_json::json!({
            "api_version": "v1",
            "generated_at": now.to_rfc3339(),
            "account_id": engine.config.account_id,
            "snapshot_available": false,
            "snapshot_observed_at": serde_json::Value::Null,
            "snapshot_age_seconds": serde_json::Value::Null,
            "account_equity": serde_json::Value::Null,
            "account_balance": serde_json::Value::Null,
            "account_margin_used": serde_json::Value::Null,
            "positions": [],
        })),
    }
}

async fn handle_account_safety(State(state): State<ApiState>) -> Response {
    let engine = match require_trading(&state) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let store = match open_ro(&state) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let now = engine.clock.now();
    let status = match store.query_account_safety_status(
        &engine.config.account_id,
        now,
        engine.config.max_reconcile_age_secs,
    ) {
        Ok(s) => s,
        Err(_) => return db_err_503(),
    };
    let rec_age = status
        .latest_reconciliation_observed_at
        .map(|obs| (now - obs).num_seconds().max(0));
    let (quote_connected, quote_last_error) = engine.quote_feed.status();
    api_json(serde_json::json!({
        "api_version": "v1",
        "generated_at": now.to_rfc3339(),
        "account_id": engine.config.account_id,
        "engine_run_id": engine.engine_run_id,
        "entry_active_for_current_run": status.entry_active_for_current_run,
        "entry_allowed": status.entry_allowed,
        "entry_block_reason": status.entry_block_reason,
        "entry_block_detail": status.entry_block_detail,
        "latest_reconciliation_id": status.latest_reconciliation_id,
        "latest_reconciliation_status": status.latest_reconciliation_status.map(|s| s.as_str()),
        "latest_reconciliation_observed_at": status.latest_reconciliation_observed_at.map(|t| t.to_rfc3339()),
        "reconciliation_age_seconds": rec_age,
        "max_reconcile_age_seconds": engine.config.max_reconcile_age_secs,
        "drawdown_limits_configured": status.drawdown_limits_configured,
        "kill_switch": status.kill_switch,
        "quote_feed_connected": quote_connected,
        "quote_feed_last_error": quote_last_error,
        "temporary_limits": engine.config.temporary_limits_json(),
    }))
}

// ── Testable in-process trading server builder ─────────────────────────────

pub struct RunningTradingServer {
    pub addr: SocketAddr,
    pub engine: Arc<ManualTradingEngine>,
    shutdown_tx: watch::Sender<bool>,
    server_task: tokio::task::JoinHandle<()>,
    reconcile_task: tokio::task::JoinHandle<()>,
    quote_task: Option<tokio::task::JoinHandle<()>>,
    _lock: Option<InstanceLock>,
}

impl RunningTradingServer {
    pub async fn shutdown(self) {
        let _ = self.shutdown_tx.send(true);
        let _ = self.server_task.await;
        let _ = self.reconcile_task.await;
        if let Some(qt) = self.quote_task {
            let _ = qt.await;
        }
    }
}

type WsFeedConfig = (String, ExnessCredentials, Vec<String>, BTreeMap<String, u8>);

fn acquire_trading_lock(db_path: &std::path::Path) -> Result<InstanceLock, String> {
    let (_, dir) = canonicalize_db_path(db_path)?;
    InstanceLock::acquire(&dir)
}

/// Starts a complete single-process trading server (Engine API + `account-safety` loop +
/// optional `/ws/ticks` feed) bound strictly to `127.0.0.1:<port>`.
#[allow(clippy::too_many_arguments)]
pub async fn start_trading_server(
    db_path: PathBuf,
    port: u16,
    web_dir: Option<PathBuf>,
    config: ManualTradingConfig,
    adapter: Arc<dyn ExecutionAdapter + Send + Sync>,
    clock: Arc<dyn Clock + Send + Sync>,
    ws_feed: Option<WsFeedConfig>,
    acquire_lock: bool,
    session_idle_seconds: u64,
    session_absolute_seconds: u64,
) -> Result<RunningTradingServer, Box<dyn std::error::Error + Send + Sync>> {
    if session_idle_seconds == 0 || session_absolute_seconds == 0 {
        return Err("session timeouts must be > 0".into());
    }
    validate_safe_id("account_id", &config.account_id)?;

    let lock = if acquire_lock {
        Some(acquire_trading_lock(&db_path)?)
    } else {
        None
    };

    // Startup fail-closed: register a brand new engine_run_id (locks entry until user activates!).
    let run_id = format!(
        "srv-{}-{}",
        clock.now().timestamp_millis(),
        crate::api::auth::generate_secret_hex(4)
    );
    {
        let mut store = open_api_write_store(&db_path, ORDERS_DB_BUSY_MS)?;
        store.register_engine_run(&run_id, std::process::id(), "serve-trading", clock.as_ref())?;
    }

    let quote_feed = QuoteFeedStore::new();
    let engine = Arc::new(ManualTradingEngine::new(
        db_path.clone(),
        config.clone(),
        adapter,
        Arc::clone(&clock),
        quote_feed.clone(),
        run_id.clone(),
    ));

    // Initial reconciliation cycle immediately on startup (serialized, populates snapshot cache).
    let init_rec_id = format!("rec-init-{run_id}");
    engine
        .run_reconciliation_cycle_serialized(init_rec_id, "serve-trading-startup".to_string())
        .await;

    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    // Background periodic account-safety cycle (never blocks kill switch or read endpoints).
    let rec_engine = Arc::clone(&engine);
    let mut rec_shutdown = shutdown_rx.clone();
    let rec_interval = config.effective_reconcile_interval();
    let rec_task = tokio::spawn(async move {
        let mut seq: u64 = 1;
        loop {
            let sleep = tokio::time::sleep(rec_interval);
            tokio::select! {
                () = sleep => {
                    if *rec_shutdown.borrow() {
                        break;
                    }
                    let rec_id = format!("rec-{}-{seq}", rec_engine.engine_run_id);
                    seq += 1;
                    rec_engine
                        .run_reconciliation_cycle_serialized(
                            rec_id,
                            "serve-trading-reconciler".to_string(),
                        )
                        .await;
                }
                _ = rec_shutdown.changed() => {
                    if *rec_shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    });

    // Optional live `/ws/ticks` quote feed task reusing exness_ws.rs.
    let quote_task = ws_feed.map(|(ap, creds, syms, digits)| {
        spawn_quote_feed_task(
            ap,
            creds,
            syms,
            digits,
            quote_feed,
            Arc::clone(&clock),
            shutdown_rx.clone(),
        )
    });

    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .map_err(|e| format!("cannot bind to 127.0.0.1:{port}: {e}"))?;
    let local_addr = listener.local_addr()?;

    let state = ApiState {
        db_path: Arc::new(db_path),
        port: local_addr.port(),
        web_dir: web_dir.map(Arc::new),
        sessions: Arc::new(Mutex::new(SessionStore::new(
            Duration::from_secs(session_idle_seconds),
            Duration::from_secs(session_absolute_seconds),
        ))),
        login_limiter: Arc::new(LoginRateLimiter::new()),
        audit_limiter: Arc::new(Mutex::new(AuditLimiter::new())),
        session_idle_seconds,
        session_absolute_seconds,
        clock: Arc::clone(&clock),
        trading: Some(Arc::clone(&engine)),
    };
    // Attach guard_middleware AFTER mounting all base + trading routes so every
    // single route (including fallback and 404/405) passes through P14-10 guards.
    let app = mount_trading_routes(build_base_router())
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            guard_middleware,
        ))
        .with_state(state);

    let mut srv_shutdown = shutdown_rx;
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = srv_shutdown.changed().await;
            })
            .await;
    });

    Ok(RunningTradingServer {
        addr: local_addr,
        engine,
        shutdown_tx,
        server_task,
        reconcile_task: rec_task,
        quote_task,
        _lock: lock,
    })
}

// ── CLI entry point: `aiges-worker serve-trading` ──────────────────────────

#[derive(Debug, Args)]
pub struct ServeTradingArgs {
    /// SQLite database file (single-process InstanceLock is acquired)
    #[arg(long)]
    pub db: PathBuf,
    /// Internal AIGES account_id (never pass raw broker account numbers)
    #[arg(long)]
    pub account_id: String,
    /// Account currency (e.g. USD)
    #[arg(long, default_value = "USD")]
    pub account_currency: String,
    /// TCP port on 127.0.0.1 (loopback only)
    #[arg(long, default_value_t = 8787)]
    pub port: u16,
    /// Optional static web directory (html/css/js/txt only)
    #[arg(long)]
    pub web_dir: Option<PathBuf>,
    /// Mandatory Tier-1 master rules TOML config
    #[arg(
        long,
        default_value = "config/master_rules.tier1_exploratory_v0_2.toml"
    )]
    pub rules_config: PathBuf,
    /// Mandatory instrument specifications TOML config
    #[arg(
        long,
        default_value = "config/instrument_specs.exness_fx_major_v0_1.toml"
    )]
    pub instrument_specs: PathBuf,
    /// Explicit spread limits JSON/TOML config (required; missing fails closed)
    #[arg(long)]
    pub spread_limits: PathBuf,
    /// Optional cost model TOML config (absent => cannot_compute warnings)
    #[arg(long)]
    pub cost_model: Option<PathBuf>,
    /// Optional gap profile v2 TOML config (absent => cannot_compute warnings)
    #[arg(long)]
    pub gap_profile: Option<PathBuf>,
    /// Optional venue calendar TOML config
    #[arg(long)]
    pub holidays_config: Option<PathBuf>,
    /// Optional mandatory DrawdownLimits TOML config (absent => entry stays locked)
    #[arg(long)]
    pub drawdown_config: Option<PathBuf>,
    /// Subscribed instruments for `/ws/ticks` (comma-separated, e.g. EURUSD,GBPUSD)
    #[arg(long, default_value = "EURUSD")]
    pub instruments: String,
    /// Temporary max quote age in seconds (default 5)
    #[arg(long, default_value_t = PROPOSED_MAX_QUOTE_AGE_SECS)]
    pub max_quote_age_seconds: i64,
    /// Temporary max broker account-read latency in milliseconds before a new order (default 3000)
    #[arg(long, default_value_t = PROPOSED_MAX_BROKER_LATENCY_MS)]
    pub max_broker_latency_ms: u64,
    /// Temporary preview TTL in seconds (default 30)
    #[arg(long, default_value_t = PROPOSED_PREVIEW_TTL_SECS)]
    pub preview_ttl_seconds: u64,
    /// Temporary manual token TTL in seconds (default 60, K-57)
    #[arg(long, default_value_t = PROPOSED_MANUAL_TOKEN_TTL_SECS)]
    pub token_ttl_seconds: i64,
    /// Temporary reconciliation loop interval in seconds (default 15)
    #[arg(long, default_value_t = PROPOSED_RECONCILE_INTERVAL_SECS)]
    pub reconcile_interval_seconds: u64,
    /// Temporary max reconciliation age in seconds (default 60)
    #[arg(long, default_value_t = PROPOSED_RECONCILE_MAX_AGE_SECS)]
    pub max_reconcile_age_seconds: i64,
    /// Browser session idle limit in seconds
    #[arg(long, default_value_t = DEFAULT_SESSION_IDLE_SECONDS)]
    pub session_idle_seconds: u64,
    /// Browser session absolute limit in seconds
    #[arg(long, default_value_t = DEFAULT_SESSION_ABSOLUTE_SECONDS)]
    pub session_absolute_seconds: u64,
}

pub fn run_serve_trading_cli(
    args: ServeTradingArgs,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    validate_safe_id("account_id", &args.account_id)?;
    let _ = SqliteMarketStore::open_existing_read_only(&args.db)?;

    let rules = load_tier1_master_rules_v2(&args.rules_config)?;
    let instrument_specs = load_instrument_specs_toml(&args.instrument_specs)?;
    let volume_max_by_instrument = load_instrument_volume_limits_toml(&args.instrument_specs)?;
    let raw_spread = std::fs::read_to_string(&args.spread_limits)?;
    let spread_limits = if args
        .spread_limits
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        SpreadLimitsConfig::from_json_str(&raw_spread)?
    } else {
        SpreadLimitsConfig::from_toml_str(&raw_spread)?
    };
    let instruments: Vec<String> = args
        .instruments
        .split(',')
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    if instruments.is_empty() {
        return Err("--instruments must contain at least one symbol".into());
    }
    let cost_models = match args.cost_model {
        Some(ref path) => load_cost_models_for_instruments(load_cost_model(path)?, &instruments),
        None => BTreeMap::new(),
    };
    let gap_profiles = match args.gap_profile {
        Some(ref path) => vec![load_gap_profile_v2(path)?],
        None => Vec::new(),
    };
    if let Some(ref p) = args.holidays_config {
        let _ = load_venue_holidays_config(p)?;
    }
    let drawdown_limits = match args.drawdown_config {
        Some(ref path) => {
            let raw = std::fs::read_to_string(path)?;
            Some(DrawdownLimits::from_toml_str(&raw)?)
        }
        None => None,
    };

    // A6: acquire single-process lock on the DB directory BEFORE loading broker credentials.
    let _lock = acquire_trading_lock(&args.db)?;

    let creds = load_exness_demo_credentials()?;
    let access_point = ExnessBlockingClient::new(creds.clone())
        .map_err(|e| format!("failed to init Exness read client: {e}"))?
        .discover_access_point()
        .map_err(|e| format!("failed to discover Exness access point: {e}"))?;
    let adapter = Arc::new(
        ExnessExecutionAdapter::new(&args.account_id, creds.clone())
            .map_err(|e| format!("failed to connect demo execution adapter: {e}"))?,
    );

    let mut digits_map = BTreeMap::new();
    for sym in &instruments {
        if let Some(spec) = instrument_specs.get(sym) {
            if let Ok(d) = u8::try_from(spec.tick_size.normalize().scale()) {
                digits_map.insert(sym.clone(), d);
            }
        }
    }

    let config = ManualTradingConfig {
        account_id: args.account_id,
        account_currency: args.account_currency,
        rules,
        instrument_specs,
        volume_max_by_instrument,
        cost_models,
        gap_profiles,
        calendars: Vec::new(),
        fx_rates: Vec::new(),
        spread_limits,
        drawdown_limits,
        gap_mode: GapProfileAccessMode::Production,
        preview_ttl: Duration::from_secs(args.preview_ttl_seconds),
        max_quote_age_secs: args.max_quote_age_seconds,
        max_broker_latency_ms: args.max_broker_latency_ms,
        token_ttl_secs: args.token_ttl_seconds,
        min_unknown_resolution_secs: PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS,
        max_account_snapshot_age_secs: PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS,
        max_holding_horizon_secs: PROPOSED_MANUAL_HOLDING_HORIZON_SECS,
        reconcile_interval_secs: args.reconcile_interval_seconds,
        reconcile_interval_override: None,
        max_reconcile_age_secs: args.max_reconcile_age_seconds,
        poll_cfg: SubmitOrderConfig::new(Duration::from_millis(250), 20),
        economic_calendar_available: false,
        event_context: default_unknown_event_context(),
    };

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async move {
        let server = start_trading_server(
            args.db,
            args.port,
            args.web_dir,
            config,
            adapter,
            Arc::new(SystemClock),
            Some((access_point, creds, instruments, digits_map)),
            false,
            args.session_idle_seconds,
            args.session_absolute_seconds,
        )
        .await?;
        eprintln!("aiges-trading listening on http://{}", server.addr);
        shutdown_signal().await;
        server.shutdown().await;
        Ok(())
    })
}
