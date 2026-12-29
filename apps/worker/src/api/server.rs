//! Axum HTTP server: GET /v1/status, GET /v1/signals, static --web-dir.
//!
//! Keamanan (NFR-08, FR-PLAT-02):
//!   • Bind selalu 127.0.0.1 — tidak ada opsi lain.
//!   • Host header selain 127.0.0.1:<port> / localhost:<port> → 403 (DNS rebinding).
//!   • Hanya GET dan HEAD; metode lain → 405.
//!   • Path traversal, symlink keluar, folder tersembunyi, folder test → 404.
//!   • DB dibuka read-only per permintaan; tidak pernah mengambil engine.lock.
//!   • Tidak ada CORS, tidak ada TLS, tidak ada token.

use std::net::SocketAddr;
use std::path::{Component, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::Utc;
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::signal;

use aiges_storage::api_read::{load_signals_response, load_status_response};
use aiges_storage::SqliteMarketStore;

// ── State ──────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct ApiState {
    pub db_path: Arc<PathBuf>,
    pub port: u16,
    pub web_dir: Option<Arc<PathBuf>>,
}

// ── Entry point ────────────────────────────────────────────────────────────

/// Start the API server and block until SIGINT/SIGTERM.
/// Returns `Err` jika port sudah terpakai atau DB tidak valid.
pub async fn serve(
    db_path: PathBuf,
    port: u16,
    web_dir: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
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
    let has_web = state.web_dir.is_some();

    let mut app = Router::new()
        .route("/v1/status", get(handle_status))
        .route("/v1/signals", get(handle_signals))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            guard_middleware,
        ))
        .with_state(state.clone());

    if has_web {
        // Static file handler fallback for --web-dir.
        app = app.fallback(move |req: Request<Body>| {
            let st = state.clone();
            async move { handle_static(req, st).await }
        });
    }

    app
}

// ── Middleware: DNS-rebinding guard + method check ─────────────────────────

async fn guard_middleware(
    State(state): State<ApiState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    // Hanya GET dan HEAD.
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "GET, HEAD")],
            "405 Method Not Allowed",
        )
            .into_response();
    }

    // DNS-rebinding guard: Host harus 127.0.0.1:<port> atau localhost:<port>.
    let allowed = [
        format!("127.0.0.1:{}", state.port),
        format!("localhost:{}", state.port),
        "127.0.0.1".to_string(),
        "localhost".to_string(),
    ];
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| allowed.iter().any(|a| a == h))
        .unwrap_or(false);

    if !host_ok {
        return (StatusCode::FORBIDDEN, "403 Forbidden").into_response();
    }

    next.run(req).await
}

// ── /v1/status ─────────────────────────────────────────────────────────────

async fn handle_status(State(state): State<ApiState>) -> Response {
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let store = match open_ro(&state) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match load_status_response(&store, &now) {
        Ok(resp) => api_json(resp),
        Err(e) => db_err_503(&e.to_string()),
    }
}

// ── /v1/signals ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct SignalsParams {
    instrument: Option<String>,
    limit: Option<String>,
    // Catch unknown params via a deny-all approach below.
    #[serde(flatten)]
    extra: std::collections::HashMap<String, String>,
}

async fn handle_signals(
    State(state): State<ApiState>,
    Query(params): Query<SignalsParams>,
) -> Response {
    // Parameter tidak dikenal → 400.
    if !params.extra.is_empty() {
        return bad_request("unknown query parameter");
    }

    // instrument wajib.
    let instrument = match params.instrument {
        Some(i) if !i.trim().is_empty() => i,
        _ => return bad_request("missing required parameter: instrument"),
    };

    // limit: default 100, harus 1..=500.
    let limit: usize = match params.limit {
        None => 100,
        Some(s) => match s.parse::<usize>() {
            Ok(n) if (1..=500).contains(&n) => n,
            _ => return bad_request("limit must be an integer between 1 and 500"),
        },
    };

    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let store = match open_ro(&state) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match load_signals_response(&store, &instrument, limit, &now) {
        Ok(resp) => api_json(resp),
        Err(e) => db_err_503(&e.to_string()),
    }
}

// ── Static file handler ────────────────────────────────────────────────────

async fn handle_static(req: Request<Body>, state: ApiState) -> Response {
    let web_dir = match &state.web_dir {
        Some(d) => d.clone(),
        None => return not_found(),
    };

    let raw_path = req.uri().path();
    // Canonicalize URL path: leading slash, no fragment.
    let rel = raw_path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };

    // Tolak %2e%2e dan literal `..` di path sebelum parse.
    let lower = rel.to_lowercase();
    if lower.contains("..") || lower.contains("%2e") || lower.contains("%252e") {
        return not_found();
    }

    // Susun path komponen per komponen — tolak traversal.
    let mut target = web_dir.as_ref().clone();
    for component in PathBuf::from(rel).components() {
        match component {
            Component::Normal(c) => {
                let s = c.to_string_lossy();
                // Tolak folder tersembunyi (dimulai dengan titik).
                if s.starts_with('.') {
                    return not_found();
                }
                // Tolak folder test.
                if s.eq_ignore_ascii_case("test") || s.eq_ignore_ascii_case("tests") {
                    return not_found();
                }
                target.push(c);
            }
            // Tolak RootDir, ParentDir, Prefix, CurDir.
            _ => return not_found(),
        }
    }

    // Pastikan target masih di dalam web_dir setelah resolusi (simlink keluar).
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

    // Hanya berkas (bukan direktori).
    let meta = match std::fs::metadata(&canonical_target) {
        Ok(m) => m,
        Err(_) => return not_found(),
    };
    if !meta.is_file() {
        return not_found();
    }

    // Hanya ekstensi yang diizinkan: html, css, js, txt.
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

fn open_ro(state: &ApiState) -> Result<SqliteMarketStore, Response> {
    SqliteMarketStore::open_existing_read_only(&state.db_path)
        .map_err(|_| db_err_503("database temporarily unavailable"))
}

fn api_json<T: serde::Serialize>(body: T) -> Response {
    match serde_json::to_string(&body) {
        Ok(json) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
                (
                    header::HeaderName::from_static("content-security-policy"),
                    "default-src 'self'",
                ),
                (
                    header::HeaderName::from_static("x-content-type-options"),
                    "nosniff",
                ),
            ],
            json,
        )
            .into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "serialization error").into_response(),
    }
}

fn db_err_503(msg: &str) -> Response {
    // Jangan bocorkan path atau SQL di pesan.
    let safe = if msg.len() > 80 {
        "database temporarily unavailable"
    } else {
        msg
    };
    (StatusCode::SERVICE_UNAVAILABLE, safe.to_string()).into_response()
}

fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, msg.to_string()).into_response()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "404 Not Found").into_response()
}

// ── Graceful shutdown ──────────────────────────────────────────────────────

async fn shutdown_signal() {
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
