//! Axum HTTP server: read endpoints + authenticated kill switch commands (P14-10).
//!
//! Keamanan (NFR-08, FR-PLAT-02, FR-RISK-11, FR-BOT-09, ADR-029):
//!   • Bind selalu 127.0.0.1 — tidak ada opsi lain.
//!   • Guard middleware dipasang di SEMUA jalur (termasuk statis dan 404).
//!   • Host HARUS 127.0.0.1:<port> atau localhost:<port>.
//!   • GET/HEAD tetap tanpa sesi (loopback saja). Metode lain hanya path
//!     perintah yang dikenal; selain itu 405.
//!   • Setiap perintah wajib: Host sah, Origin persis asal sendiri,
//!     Content-Type application/json, sesi sah, header CSRF cocok, badan
//!     ≤ 16 KiB, field asing ditolak.
//!   • Token perangkat tidak pernah disimpan, dicatat, atau dikembalikan.
//!   • A3: CSP dan nosniff ada di SEMUA respons termasuk 4xx dan 5xx.
//!   • A4: 503 selalu teks tetap; tidak pernah membocorkan path atau SQL.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Component, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::{to_bytes, Body};
use axum::extract::{Extension, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::signal;

use aiges_domain::{
    validate_non_empty_text, validate_safe_id, Clock, DomainError, KillSwitchReadSource,
    KillSwitchScope, KillSwitchStatusReport, KillSwitchTriggerSource, REASON_MANUAL_ACTIVATION,
};
use aiges_storage::api_read::{load_signals_response, load_status_response};
use aiges_storage::{
    append_api_command_event, authenticate_api_device_token, inspect_kill_switch_status_from_path,
    list_kill_switch_account_scopes_from_path, open_api_write_store, SqliteMarketStore,
};

use crate::api::auth::{
    constant_time_eq, generate_secret_hex, LoginRateLimiter, SessionError, SessionStore,
};
use crate::clock::SystemClock;

/// A2: jumlah maksimum baris `api_command_events` per kode alasan per jendela waktu,
/// untuk penolakan dari perangkat TIDAK DIKENAL.
const UNKNOWN_AUDIT_LIMIT: u32 = 30;
/// A2: lebar jendela waktu untuk batas audit UNKNOWN_DEVICE (detik).
const UNKNOWN_AUDIT_WINDOW_SECS: u64 = 60;

/// A2: pelacak batas audit untuk penolakan UNKNOWN_DEVICE di memori.
/// Perangkat yang sudah dikenal (device_id != "unknown") selalu dicatat, tidak terkena batas.
#[derive(Debug)]
pub(crate) struct AuditLimiter {
    /// Hitungan baris yang sudah ditulis per kode alasan dalam jendela aktif.
    counts: HashMap<String, u32>,
    /// Jumlah penolakan yang dibuang per kode alasan dalam jendela aktif (hanya untuk stderr).
    dropped: HashMap<String, u32>,
    window_start: Instant,
}

impl AuditLimiter {
    pub(crate) fn new() -> Self {
        Self {
            counts: HashMap::new(),
            dropped: HashMap::new(),
            window_start: Instant::now(),
        }
    }

    /// Kembalikan `true` bila audit boleh ditulis ke DB; `false` bila harus dibuang.
    /// Bila dibuang, jumlahnya ditambah ke `dropped` dan dicetak ke stderr paling banyak
    /// sekali per jendela per alasan saat batas pertama kali terlewati.
    fn allow(&mut self, reason: &str) -> bool {
        let now = Instant::now();
        // Reset jendela bila sudah lewat UNKNOWN_AUDIT_WINDOW_SECS
        if now.duration_since(self.window_start).as_secs() >= UNKNOWN_AUDIT_WINDOW_SECS {
            // Laporkan drop dari jendela yang baru saja tutup
            for (r, n) in self.dropped.drain() {
                if n > 0 {
                    eprintln!(
                        "audit-limiter: {n} unknown-device rejections for reason={r:?} \
                         suppressed in last {UNKNOWN_AUDIT_WINDOW_SECS}s"
                    );
                }
            }
            self.counts.clear();
            self.window_start = now;
        }
        let count = self.counts.entry(reason.to_string()).or_insert(0);
        if *count < UNKNOWN_AUDIT_LIMIT {
            *count += 1;
            true
        } else {
            let d = self.dropped.entry(reason.to_string()).or_insert(0);
            *d += 1;
            // Cetak pesan pertama kali batas terlewati dalam jendela ini
            if *d == 1 {
                eprintln!(
                    "audit-limiter: unknown-device audit limit ({UNKNOWN_AUDIT_LIMIT}/\
                     {UNKNOWN_AUDIT_WINDOW_SECS}s) reached for reason={reason:?}"
                );
            }
            false
        }
    }
}

/// Proposed default idle limit for browser sessions (seconds).
pub const DEFAULT_SESSION_IDLE_SECONDS: u64 = 900;
/// Proposed default absolute limit for browser sessions (seconds).
pub const DEFAULT_SESSION_ABSOLUTE_SECONDS: u64 = 28_800;

const MAX_COMMAND_BODY_BYTES: usize = 16 * 1024;
const SESSION_COOKIE_NAME: &str = "aiges_session";
const CSRF_HEADER_NAME: &str = "x-csrf-token";
const CONFIRM_TEXT: &str = "BUKA KILL SWITCH";
const KILL_SWITCH_READ_BUSY_MS: u64 = 250;
const KILL_SWITCH_WRITE_BUSY_MS: u64 = 300;
const UNKNOWN_DEVICE: &str = "unknown";

// ── State ──────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct ApiState {
    pub db_path: Arc<PathBuf>,
    pub port: u16,
    pub web_dir: Option<Arc<PathBuf>>,
    pub(crate) sessions: Arc<Mutex<SessionStore>>,
    pub(crate) login_limiter: Arc<LoginRateLimiter>,
    /// A2: pembatas audit untuk penolakan UNKNOWN_DEVICE.
    pub(crate) audit_limiter: Arc<Mutex<AuditLimiter>>,
    pub(crate) session_idle_seconds: u64,
    pub(crate) session_absolute_seconds: u64,
    /// Single clock source for all stored/compared timestamps in this API process (`P21-04-A10`).
    pub(crate) clock: Arc<dyn Clock + Send + Sync>,
    /// `None` in `serve-api` (strictly read-only + kill switch; cannot send orders).
    /// `Some` only in `serve-trading` (`P21-04`).
    pub(crate) trading: Option<Arc<crate::manual_ticket::ManualTradingEngine>>,
}

/// Request body already validated for the 16 KiB command limit.
#[derive(Clone)]
pub(crate) struct ValidatedBody(pub(crate) Vec<u8>);

/// Identity attached to a request after session and CSRF validation.
#[derive(Clone)]
pub(crate) struct AuthenticatedDevice {
    pub(crate) device_id: String,
    pub(crate) session_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CommandKind {
    Login,
    Logout,
    Activate,
    Deactivate,
    Trading(&'static crate::api::orders::CommandRouteSpec),
}

impl CommandKind {
    fn label(&self) -> &'static str {
        match self {
            Self::Login => "POST /v1/session",
            Self::Logout => "DELETE /v1/session",
            Self::Activate => "POST /v1/kill-switch/activate",
            Self::Deactivate => "POST /v1/kill-switch/deactivate",
            Self::Trading(spec) => spec.label,
        }
    }

    fn requires_session(&self) -> bool {
        match self {
            Self::Login => false,
            Self::Trading(spec) => spec.requires_session,
            _ => true,
        }
    }
}

// ── Entry point ────────────────────────────────────────────────────────────

pub async fn serve(
    db_path: PathBuf,
    port: u16,
    web_dir: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    serve_with_session_limits(
        db_path,
        port,
        web_dir,
        DEFAULT_SESSION_IDLE_SECONDS,
        DEFAULT_SESSION_ABSOLUTE_SECONDS,
    )
    .await
}

pub async fn serve_with_session_limits(
    db_path: PathBuf,
    port: u16,
    web_dir: Option<PathBuf>,
    session_idle_seconds: u64,
    session_absolute_seconds: u64,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if session_idle_seconds == 0 {
        return Err("session idle limit must be greater than 0 seconds".into());
    }
    if session_absolute_seconds == 0 {
        return Err("session absolute limit must be greater than 0 seconds".into());
    }

    // Validasi DB saat startup — gagal dengan exit non-nol bila tidak valid.
    {
        let p = db_path.as_path();
        SqliteMarketStore::open_existing_read_only(p).map_err(|e| {
            format!(
                "cannot open database '{}': {e}",
                p.file_name().unwrap_or_default().to_string_lossy()
            )
        })?;
    }

    let state = ApiState {
        db_path: Arc::new(db_path),
        port,
        web_dir: web_dir.map(Arc::new),
        sessions: Arc::new(Mutex::new(SessionStore::new(
            Duration::from_secs(session_idle_seconds),
            Duration::from_secs(session_absolute_seconds),
        ))),
        login_limiter: Arc::new(LoginRateLimiter::new()),
        audit_limiter: Arc::new(Mutex::new(AuditLimiter::new())),
        session_idle_seconds,
        session_absolute_seconds,
        clock: Arc::new(SystemClock),
        trading: None,
    };

    let app = build_router(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("cannot bind to 127.0.0.1:{port}: {e}"))?;

    eprintln!("aiges-api listening on http://127.0.0.1:{port}");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

fn build_router(state: ApiState) -> Router {
    build_base_router()
        .layer(middleware::from_fn_with_state(
            state.clone(),
            guard_middleware,
        ))
        .with_state(state)
}

pub(crate) fn build_base_router() -> Router<ApiState> {
    Router::new()
        .route("/v1/status", get(handle_status))
        .route("/v1/signals", get(handle_signals))
        .route("/v1/kill-switch", get(handle_kill_switch))
        .route("/v1/session", post(handle_login).delete(handle_logout))
        .route(
            "/v1/kill-switch/activate",
            post(handle_activate).get(handle_fallback),
        )
        .route(
            "/v1/kill-switch/deactivate",
            post(handle_deactivate).get(handle_fallback),
        )
        .fallback(handle_fallback)
}

// ── Middleware: host guard + command guards ────────────────────────────────

fn host_header_ok(headers: &HeaderMap, port: u16) -> Option<String> {
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let values: Vec<_> = headers.get_all(header::HOST).iter().collect();
    if values.len() != 1 {
        return None;
    }
    let host = values[0].to_str().ok()?;
    if allowed.iter().any(|a| a == host) {
        Some(host.to_string())
    } else {
        None
    }
}

fn command_kind(method: &str, path: &str, trading_enabled: bool) -> Option<CommandKind> {
    match (method, path) {
        ("POST", "/v1/session") => Some(CommandKind::Login),
        ("DELETE", "/v1/session") => Some(CommandKind::Logout),
        ("POST", "/v1/kill-switch/activate") => Some(CommandKind::Activate),
        ("POST", "/v1/kill-switch/deactivate") => Some(CommandKind::Deactivate),
        _ if trading_enabled => {
            crate::api::orders::match_trading_command_route(method, path).map(CommandKind::Trading)
        }
        _ => None,
    }
}

pub(crate) async fn guard_middleware(
    State(state): State<ApiState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let method = req.method().as_str().to_string();

    if method == "GET" || method == "HEAD" {
        if host_header_ok(req.headers(), state.port).is_none() {
            return secure_response(StatusCode::FORBIDDEN, None, "403 Forbidden");
        }
        let mut resp = next.run(req).await;
        add_security_headers(resp.headers_mut());
        return resp;
    }

    let Some(kind) = command_kind(&method, req.uri().path(), state.trading.is_some()) else {
        return secure_response(
            StatusCode::METHOD_NOT_ALLOWED,
            Some((header::ALLOW, "GET, HEAD")),
            "405 Method Not Allowed",
        );
    };

    // 1. Host sah (aturan lama).
    let Some(host) = host_header_ok(req.headers(), state.port) else {
        audit(
            &state,
            UNKNOWN_DEVICE,
            kind.label(),
            "rejected",
            "host_invalid",
        );
        return secure_response(StatusCode::FORBIDDEN, None, "403 Forbidden");
    };

    // 2. Origin ada dan persis sama dengan asal sendiri.
    let origin_values: Vec<_> = req.headers().get_all(header::ORIGIN).iter().collect();
    if origin_values.is_empty() {
        audit(
            &state,
            UNKNOWN_DEVICE,
            kind.label(),
            "rejected",
            "origin_missing",
        );
        return json_error(StatusCode::FORBIDDEN, "origin_missing");
    }
    if origin_values.len() != 1 {
        audit(
            &state,
            UNKNOWN_DEVICE,
            kind.label(),
            "rejected",
            "origin_mismatch",
        );
        return json_error(StatusCode::FORBIDDEN, "origin_mismatch");
    }
    let expected_origin = format!("http://{host}");
    let origin_ok = origin_values[0]
        .to_str()
        .map(|o| o == expected_origin)
        .unwrap_or(false);
    if !origin_ok {
        audit(
            &state,
            UNKNOWN_DEVICE,
            kind.label(),
            "rejected",
            "origin_mismatch",
        );
        return json_error(StatusCode::FORBIDDEN, "origin_mismatch");
    }

    // 3. Content-Type: application/json (satu header).
    if !is_json_content_type(req.headers()) {
        audit(
            &state,
            UNKNOWN_DEVICE,
            kind.label(),
            "rejected",
            "content_type_not_json",
        );
        return json_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "content_type_not_json");
    }

    // 4. Badan ≤ 16 KiB (Content-Length cepat + batas aliran).
    if let Some(cl) = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
    {
        if cl
            .trim()
            .parse::<u64>()
            .map(|n| n > MAX_COMMAND_BODY_BYTES as u64)
            .unwrap_or(false)
        {
            audit(
                &state,
                UNKNOWN_DEVICE,
                kind.label(),
                "rejected",
                "body_too_large",
            );
            return json_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");
        }
    }

    let (parts, body) = req.into_parts();
    let bytes = match to_bytes(body, MAX_COMMAND_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            audit(
                &state,
                UNKNOWN_DEVICE,
                kind.label(),
                "rejected",
                "body_too_large",
            );
            return json_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");
        }
    };
    let mut req = Request::from_parts(parts, Body::from(bytes.clone()));
    req.extensions_mut().insert(ValidatedBody(bytes.to_vec()));

    // 5–6. Sesi sah + header CSRF cocok (kecuali login).
    if kind.requires_session() {
        let cookie_session = parse_cookie(req.headers(), SESSION_COOKIE_NAME);
        let now = Instant::now();
        let validation = {
            let mut sessions = lock_sessions(&state);
            sessions.validate(cookie_session.as_deref(), now, state.db_path.as_path())
        };
        let auth = match validation {
            Ok(auth) => auth,
            Err(SessionError::DatabaseUnavailable) => {
                audit(
                    &state,
                    UNKNOWN_DEVICE,
                    kind.label(),
                    "rejected",
                    "database_unavailable",
                );
                return json_error(StatusCode::SERVICE_UNAVAILABLE, "database_unavailable");
            }
            Err(_) => {
                audit(
                    &state,
                    UNKNOWN_DEVICE,
                    kind.label(),
                    "rejected",
                    "session_invalid",
                );
                return json_error(StatusCode::UNAUTHORIZED, "session_invalid");
            }
        };

        let csrf_values: Vec<_> = req.headers().get_all(CSRF_HEADER_NAME).iter().collect();
        let csrf_ok = csrf_values.len() == 1
            && csrf_values[0]
                .to_str()
                .map(|v| constant_time_eq(v.as_bytes(), auth.csrf_token.as_bytes()))
                .unwrap_or(false);
        if !csrf_ok {
            audit(
                &state,
                &auth.device_id,
                kind.label(),
                "rejected",
                "csrf_invalid",
            );
            return json_error(StatusCode::FORBIDDEN, "csrf_invalid");
        }

        req.extensions_mut().insert(AuthenticatedDevice {
            device_id: auth.device_id,
            session_id: auth.session_id,
        });
    }

    let mut resp = next.run(req).await;
    add_security_headers(resp.headers_mut());
    resp
}

fn lock_sessions(state: &ApiState) -> std::sync::MutexGuard<'_, SessionStore> {
    state
        .sessions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_json_content_type(headers: &HeaderMap) -> bool {
    let values: Vec<_> = headers.get_all(header::CONTENT_TYPE).iter().collect();
    if values.len() != 1 {
        return false;
    }
    let Ok(raw) = values[0].to_str() else {
        return false;
    };
    let media_type = raw.split(';').next().unwrap_or("").trim();
    media_type.eq_ignore_ascii_case("application/json")
}

fn parse_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(header::COOKIE).iter() {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for pair in raw.split(';') {
            let pair = pair.trim();
            if let Some((k, v)) = pair.split_once('=') {
                if k.trim() == name {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn audit(state: &ApiState, device_id: &str, command: &str, result: &str, reason: &str) {
    // A2: penolakan dari perangkat TIDAK DIKENAL dibatasi ≤ UNKNOWN_AUDIT_LIMIT baris
    // per kode alasan per UNKNOWN_AUDIT_WINDOW_SECS. Perangkat dikenal selalu dicatat.
    if device_id == UNKNOWN_DEVICE {
        let allow = state
            .audit_limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(reason);
        if !allow {
            return;
        }
    }
    let _ = append_api_command_event(
        state.db_path.as_path(),
        state.clock.now(),
        device_id,
        command,
        result,
        reason,
    );
}

// ── /v1/status ─────────────────────────────────────────────────────────────

async fn handle_status(State(state): State<ApiState>) -> Response {
    let now = state.clock.now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let store = match open_ro(&state) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match load_status_response(&store, &now) {
        Ok(resp) => api_json(resp),
        Err(_) => db_err_503(),
    }
}

// ── /v1/signals ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct SignalsParams {
    /// A2: instrument opsional. Tanpa instrument = semua instrumen.
    instrument: Option<String>,
    limit: Option<String>,
    #[serde(flatten)]
    extra: HashMap<String, String>,
}

async fn handle_signals(
    State(state): State<ApiState>,
    Query(params): Query<SignalsParams>,
) -> Response {
    if !params.extra.is_empty() {
        return bad_request("unknown query parameter");
    }

    let instrument: Option<String> = params.instrument.and_then(|s| {
        let s = s.trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    });

    let limit: usize = match params.limit {
        None => 100,
        Some(s) => match s.parse::<usize>() {
            Ok(n) if (1..=500).contains(&n) => n,
            _ => return bad_request("limit must be an integer between 1 and 500"),
        },
    };

    let now = state.clock.now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let store = match open_ro(&state) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match load_signals_response(&store, instrument.as_deref(), limit, &now) {
        Ok(resp) => api_json(resp),
        Err(_) => db_err_503(),
    }
}

// ── /v1/kill-switch (read, sessionless loopback GET) ───────────────────────

#[derive(Debug, Deserialize)]
struct KillSwitchParams {
    account_id: Option<String>,
    #[serde(flatten)]
    extra: HashMap<String, String>,
}

#[derive(serde::Serialize)]
struct KillSwitchResponse {
    api_version: &'static str,
    generated_at: String,
    read_failed: bool,
    global: KillSwitchStatusReport,
    accounts: Vec<KillSwitchStatusReport>,
}

async fn handle_kill_switch(
    State(state): State<ApiState>,
    Query(params): Query<KillSwitchParams>,
) -> Response {
    if !params.extra.is_empty() {
        return bad_request("unknown query parameter");
    }
    let requested_account = match params.account_id {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("global") {
                return bad_request("account_id must not be 'global'");
            }
            match validate_safe_id("account_id", trimmed) {
                Ok(id) => Some(id),
                Err(_) => return bad_request("invalid account_id"),
            }
        }
    };

    let db_path = state.db_path.as_path();
    let generated_at = state.clock.now().format("%Y-%m-%dT%H:%M:%SZ").to_string();

    let global = inspect_kill_switch_status_from_path(
        db_path,
        &KillSwitchScope::Global,
        KILL_SWITCH_READ_BUSY_MS,
    );

    let mut account_ids: Vec<String> = Vec::new();
    if let Some(account_id) = requested_account {
        account_ids.push(account_id);
    }
    let mut list_failed = false;
    match list_kill_switch_account_scopes_from_path(db_path, KILL_SWITCH_READ_BUSY_MS) {
        Ok(ids) => {
            for id in ids {
                if !account_ids.iter().any(|existing| existing == &id) {
                    account_ids.push(id);
                }
            }
        }
        Err(_) => list_failed = true,
    }

    let mut accounts = Vec::with_capacity(account_ids.len());
    for account_id in account_ids {
        let scope = KillSwitchScope::Account(account_id);
        accounts.push(inspect_kill_switch_status_from_path(
            db_path,
            &scope,
            KILL_SWITCH_READ_BUSY_MS,
        ));
    }

    let read_failed = list_failed
        || global.state_source == KillSwitchReadSource::FailClosedUnreadable
        || accounts
            .iter()
            .any(|r| r.state_source == KillSwitchReadSource::FailClosedUnreadable);

    let response = KillSwitchResponse {
        api_version: "v1",
        generated_at,
        read_failed,
        global,
        accounts,
    };
    api_json(response)
}

// ── /v1/session (login / logout) ───────────────────────────────────────────

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    device_token: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogoutRequest {}

fn serde_error_code(err: &serde_json::Error) -> &'static str {
    if err.to_string().contains("unknown field") {
        "unknown_field"
    } else {
        "invalid_request"
    }
}

pub(crate) fn parse_command_json<T: DeserializeOwned>(
    body: &ValidatedBody,
) -> Result<T, &'static str> {
    serde_json::from_slice::<T>(&body.0).map_err(|e| serde_error_code(&e))
}

async fn handle_login(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
) -> Response {
    let request: LoginRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(
                &state,
                UNKNOWN_DEVICE,
                CommandKind::Login.label(),
                "rejected",
                code,
            );
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };

    let store = match open_ro(&state) {
        Ok(s) => s,
        Err(_) => {
            audit(
                &state,
                UNKNOWN_DEVICE,
                CommandKind::Login.label(),
                "rejected",
                "database_unavailable",
            );
            return json_error(StatusCode::SERVICE_UNAVAILABLE, "database_unavailable");
        }
    };
    let authenticated = match authenticate_api_device_token(&store, &request.device_token) {
        Ok(result) => result,
        Err(_) => {
            audit(
                &state,
                UNKNOWN_DEVICE,
                CommandKind::Login.label(),
                "rejected",
                "database_unavailable",
            );
            return json_error(StatusCode::SERVICE_UNAVAILABLE, "database_unavailable");
        }
    };

    let Some(device) = authenticated else {
        let delay = state.login_limiter.record_failure();
        tokio::time::sleep(delay).await;
        audit(
            &state,
            UNKNOWN_DEVICE,
            CommandKind::Login.label(),
            "rejected",
            "login_failed",
        );
        return json_error(StatusCode::UNAUTHORIZED, "login_failed");
    };

    state.login_limiter.reset();
    let csrf_token = generate_secret_hex(32);
    let session_id = {
        let mut sessions = lock_sessions(&state);
        sessions.create(device.device_id.clone(), csrf_token.clone(), Instant::now())
    };
    audit(
        &state,
        &device.device_id,
        CommandKind::Login.label(),
        "accepted",
        "login_succeeded",
    );
    let cookie = format!("{SESSION_COOKIE_NAME}={session_id}; HttpOnly; SameSite=Strict; Path=/");
    json_response_with_cookie(
        StatusCode::OK,
        serde_json::json!({
            "api_version": "v1",
            "device_id": device.device_id,
            "csrf_token": csrf_token,
            "idle_timeout_seconds": state.session_idle_seconds,
            "absolute_timeout_seconds": state.session_absolute_seconds,
        }),
        &cookie,
    )
}

async fn handle_logout(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    let has_content = body.0.iter().any(|b| !b.is_ascii_whitespace());
    if has_content {
        if let Err(code) = parse_command_json::<LogoutRequest>(&body) {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Logout.label(),
                "rejected",
                code,
            );
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    }
    {
        let mut sessions = lock_sessions(&state);
        sessions.remove(&auth.session_id);
    }
    audit(
        &state,
        &auth.device_id,
        CommandKind::Logout.label(),
        "accepted",
        "logout_succeeded",
    );
    let cookie = format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0");
    json_response_with_cookie(
        StatusCode::OK,
        serde_json::json!({
            "api_version": "v1",
            "logged_out": true,
        }),
        &cookie,
    )
}

// ── /v1/kill-switch/activate + deactivate ──────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivateRequest {
    scope: String,
    reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeactivateRequest {
    scope: String,
    reason: String,
    confirm: String,
}

fn parse_api_scope(raw: &str) -> Result<KillSwitchScope, &'static str> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("global") {
        return Ok(KillSwitchScope::Global);
    }
    let account_raw = match trimmed.strip_prefix("account:") {
        Some(rest) => rest.trim(),
        None => trimmed,
    };
    if account_raw.is_empty() || account_raw.eq_ignore_ascii_case("global") {
        return Err("invalid_scope");
    }
    let account_id = validate_safe_id("account_id", account_raw).map_err(|_| "invalid_scope")?;
    Ok(KillSwitchScope::Account(account_id))
}

fn is_storage_failure(err: &DomainError) -> bool {
    matches!(err, DomainError::StorageError(_) | DomainError::IoError(_))
}

async fn handle_activate(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    let request: ActivateRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Activate.label(),
                "rejected",
                code,
            );
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let scope = match parse_api_scope(&request.scope) {
        Ok(s) => s,
        Err(code) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Activate.label(),
                "rejected",
                code,
            );
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let reason = match validate_non_empty_text("reason", &request.reason) {
        Ok(r) => r,
        Err(_) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Activate.label(),
                "rejected",
                "invalid_reason",
            );
            return json_error(StatusCode::BAD_REQUEST, "invalid_reason");
        }
    };

    let actor = format!("user:{}", auth.device_id);
    let db_path = state.db_path.as_ref().clone();
    let actor_bg = actor.clone();
    let reason_bg = reason.clone();
    let scope_bg = scope.clone();
    let clock_bg = Arc::clone(&state.clock);
    let ks_res = tokio::task::spawn_blocking(move || {
        let mut store =
            open_api_write_store(&db_path, KILL_SWITCH_WRITE_BUSY_MS).map_err(|_| None)?;
        store
            .activate_kill_switch(
                &scope_bg,
                KillSwitchTriggerSource::Manual,
                REASON_MANUAL_ACTIVATION,
                &reason_bg,
                &actor_bg,
                clock_bg.as_ref(),
            )
            .map_err(Some)
    })
    .await;

    match ks_res {
        Ok(Ok(report)) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Activate.label(),
                "accepted",
                "kill_switch_activated",
            );
            json_response(
                StatusCode::OK,
                serde_json::json!({
                    "api_version": "v1",
                    "status_changed": true,
                    "actor": actor,
                    "status": report,
                }),
            )
        }
        Ok(Err(None)) | Err(_) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Activate.label(),
                "rejected",
                "database_unavailable",
            );
            status_unchanged_503()
        }
        Ok(Err(Some(err))) => {
            let code = if is_storage_failure(&err) {
                "database_unavailable"
            } else {
                "invalid_request"
            };
            audit(
                &state,
                &auth.device_id,
                CommandKind::Activate.label(),
                "rejected",
                code,
            );
            if is_storage_failure(&err) {
                status_unchanged_503()
            } else {
                json_error(StatusCode::BAD_REQUEST, code)
            }
        }
    }
}

async fn handle_deactivate(
    State(state): State<ApiState>,
    Extension(body): Extension<ValidatedBody>,
    Extension(auth): Extension<AuthenticatedDevice>,
) -> Response {
    let request: DeactivateRequest = match parse_command_json(&body) {
        Ok(r) => r,
        Err(code) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Deactivate.label(),
                "rejected",
                code,
            );
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    if request.confirm != CONFIRM_TEXT {
        audit(
            &state,
            &auth.device_id,
            CommandKind::Deactivate.label(),
            "rejected",
            "confirm_invalid",
        );
        return json_error(StatusCode::BAD_REQUEST, "confirm_invalid");
    }
    let scope = match parse_api_scope(&request.scope) {
        Ok(s) => s,
        Err(code) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Deactivate.label(),
                "rejected",
                code,
            );
            return json_error(StatusCode::BAD_REQUEST, code);
        }
    };
    let reason = match validate_non_empty_text("reason", &request.reason) {
        Ok(r) => r,
        Err(_) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Deactivate.label(),
                "rejected",
                "invalid_reason",
            );
            return json_error(StatusCode::BAD_REQUEST, "invalid_reason");
        }
    };

    let actor = format!("user:{}", auth.device_id);
    let db_path = state.db_path.as_ref().clone();
    let actor_bg = actor.clone();
    let reason_bg = reason.clone();
    let scope_bg = scope.clone();
    let clock_bg = Arc::clone(&state.clock);
    let ks_res = tokio::task::spawn_blocking(move || {
        let mut store =
            open_api_write_store(&db_path, KILL_SWITCH_WRITE_BUSY_MS).map_err(|_| None)?;
        store
            .deactivate_kill_switch(&scope_bg, &reason_bg, &actor_bg, clock_bg.as_ref())
            .map_err(Some)
    })
    .await;

    match ks_res {
        Ok(Ok(report)) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Deactivate.label(),
                "accepted",
                "kill_switch_deactivated",
            );
            json_response(
                StatusCode::OK,
                serde_json::json!({
                    "api_version": "v1",
                    "status_changed": true,
                    "actor": actor,
                    "status": report,
                }),
            )
        }
        Ok(Err(None)) | Err(_) => {
            audit(
                &state,
                &auth.device_id,
                CommandKind::Deactivate.label(),
                "rejected",
                "database_unavailable",
            );
            status_unchanged_503()
        }
        Ok(Err(Some(err))) => {
            let code = if is_storage_failure(&err) {
                "database_unavailable"
            } else {
                "invalid_request"
            };
            audit(
                &state,
                &auth.device_id,
                CommandKind::Deactivate.label(),
                "rejected",
                code,
            );
            if is_storage_failure(&err) {
                status_unchanged_503()
            } else {
                json_error(StatusCode::BAD_REQUEST, code)
            }
        }
    }
}

// ── Fallback: static file handler + 404 ───────────────────────────────────

async fn handle_fallback(State(state): State<ApiState>, req: Request<Body>) -> Response {
    if let Some(web_dir) = &state.web_dir {
        return serve_static(req.uri().path(), web_dir);
    }
    not_found()
}

fn serve_static(raw_path: &str, web_dir: &Arc<PathBuf>) -> Response {
    let rel = raw_path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };

    let lower = rel.to_lowercase();
    if lower.contains("..") || lower.contains("%2e") || lower.contains("%252e") {
        return not_found();
    }

    let mut target = web_dir.as_ref().clone();
    for component in PathBuf::from(rel).components() {
        match component {
            Component::Normal(c) => {
                let s = c.to_string_lossy();
                if s.starts_with('.') {
                    return not_found();
                }
                if s.eq_ignore_ascii_case("test") || s.eq_ignore_ascii_case("tests") {
                    return not_found();
                }
                target.push(c);
            }
            _ => return not_found(),
        }
    }

    let canonical_web = match std::fs::canonicalize(web_dir.as_ref()) {
        Ok(p) => p,
        Err(_) => return not_found(),
    };
    let canonical_target = match std::fs::canonicalize(&target) {
        Ok(p) => p,
        Err(_) => return not_found(),
    };
    if !canonical_target.starts_with(&canonical_web) {
        return not_found();
    }

    let meta = match std::fs::metadata(&canonical_target) {
        Ok(m) => m,
        Err(_) => return not_found(),
    };
    if !meta.is_file() {
        return not_found();
    }

    let ext = canonical_target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase());
    let content_type = match ext.as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        _ => return not_found(),
    };

    let bytes = match std::fs::read(&canonical_target) {
        Ok(b) => b,
        Err(_) => return not_found(),
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response()
}

// ── Helpers ────────────────────────────────────────────────────────────────

pub(crate) fn open_ro(state: &ApiState) -> Result<SqliteMarketStore, Response> {
    SqliteMarketStore::open_existing_read_only(&state.db_path).map_err(|_| db_err_503())
}

pub(crate) fn api_json<T: serde::Serialize>(body: T) -> Response {
    match serde_json::to_string(&body) {
        Ok(json) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            json,
        )
            .into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "serialization error").into_response(),
    }
}

pub(crate) fn json_response(status: StatusCode, body: serde_json::Value) -> Response {
    let text = serde_json::to_string(&body)
        .unwrap_or_else(|_| "{\"error\":\"serialization_error\"}".to_string());
    let mut resp = (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        text,
    )
        .into_response();
    add_security_headers(resp.headers_mut());
    resp
}

fn json_response_with_cookie(
    status: StatusCode,
    body: serde_json::Value,
    cookie: &str,
) -> Response {
    let text = serde_json::to_string(&body)
        .unwrap_or_else(|_| "{\"error\":\"serialization_error\"}".to_string());
    let mut resp = (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        text,
    )
        .into_response();
    if let Ok(value) = cookie.parse() {
        resp.headers_mut().insert(header::SET_COOKIE, value);
    }
    add_security_headers(resp.headers_mut());
    resp
}

pub(crate) fn json_error(status: StatusCode, code: &'static str) -> Response {
    json_response(status, serde_json::json!({ "error": code }))
}

fn status_unchanged_503() -> Response {
    json_response(
        StatusCode::SERVICE_UNAVAILABLE,
        serde_json::json!({
            "error": "database_unavailable",
            "status_changed": false,
            "message": "status tidak berubah",
        }),
    )
}

/// A4: 503 selalu teks tetap — tidak pernah membocorkan path atau SQL.
pub(crate) fn db_err_503() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "database temporarily unavailable",
    )
        .into_response()
}

pub(crate) fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, msg.to_string()).into_response()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "404 Not Found").into_response()
}

/// Respons sederhana dengan header keamanan (untuk error dari middleware).
fn secure_response(
    status: StatusCode,
    extra: Option<(header::HeaderName, &'static str)>,
    body: &'static str,
) -> Response {
    let mut resp = (status, body).into_response();
    add_security_headers(resp.headers_mut());
    if let Some((k, v)) = extra {
        resp.headers_mut().insert(k, v.parse().unwrap());
    }
    resp
}

/// A1: tambahkan CSP (dengan frame-ancestors), X-Frame-Options, dan nosniff ke headers.
fn add_security_headers(headers: &mut HeaderMap) {
    headers.insert(
        header::HeaderName::from_static("content-security-policy"),
        "default-src 'self'; frame-ancestors 'none'"
            .parse()
            .unwrap(),
    );
    headers.insert(
        header::HeaderName::from_static("x-frame-options"),
        "DENY".parse().unwrap(),
    );
    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        "nosniff".parse().unwrap(),
    );
}

// ── Graceful shutdown ──────────────────────────────────────────────────────

pub(crate) async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    eprintln!("aiges-api shutting down");
}
