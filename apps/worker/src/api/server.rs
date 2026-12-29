//! Axum HTTP server: GET /v1/status, GET /v1/signals, static --web-dir.
//!
//! Keamanan (NFR-08, FR-PLAT-02, P14-07-FIX):
//!   • Bind selalu 127.0.0.1 — tidak ada opsi lain.
//!   • A1: guard middleware dipasang di SEMUA jalur (termasuk statis dan 404).
//!   • A8: Host HARUS menyertakan port: 127.0.0.1:<port> atau localhost:<port>.
//!   • Hanya GET dan HEAD; metode lain → 405.
//!   • Path traversal, symlink keluar, folder tersembunyi, folder test → 404.
//!   • A3: CSP dan nosniff ada di SEMUA respons termasuk 4xx dan 5xx.
//!   • A4: 503 selalu teks tetap; tidak pernah membocorkan path atau SQL.
//!   • Tidak ada CORS, tidak ada TLS, tidak ada token.

use std::net::SocketAddr;
use std::path::{Component, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::{header, StatusCode};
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
    // A1: guard_middleware dipasang PERTAMA di seluruh router, termasuk fallback.
    Router::new()
        .route("/v1/status", get(handle_status))
        .route("/v1/signals", get(handle_signals))
        .fallback(handle_fallback)
        // A1: layer berlaku untuk SEMUA jalur, termasuk fallback.
        .layer(middleware::from_fn_with_state(
            state.clone(),
            guard_middleware,
        ))
        .with_state(state)
}

// ── Middleware: DNS-rebinding guard + method check ─────────────────────────

async fn guard_middleware(
    State(state): State<ApiState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    // A1+M2: Hanya GET dan HEAD.
    let method = req.method().as_str();
    if method != "GET" && method != "HEAD" {
        return secure_response(
            StatusCode::METHOD_NOT_ALLOWED,
            Some((header::ALLOW, "GET, HEAD")),
            "405 Method Not Allowed",
        );
    }

    // A8: Host HARUS menyertakan port — hanya "127.0.0.1:<port>" atau "localhost:<port>".
    let allowed_with_port = [
        format!("127.0.0.1:{}", state.port),
        format!("localhost:{}", state.port),
    ];
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| allowed_with_port.iter().any(|a| a == h))
        .unwrap_or(false);

    if !host_ok {
        return secure_response(StatusCode::FORBIDDEN, None, "403 Forbidden");
    }

    // A3: jalankan handler lalu tambahkan header keamanan ke seluruh respons.
    let mut resp = next.run(req).await;
    add_security_headers(resp.headers_mut());
    resp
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

    // A2: instrument opsional. None = semua instrumen.
    let instrument: Option<String> = params.instrument.and_then(|s| {
        let s = s.trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    });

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
    match load_signals_response(&store, instrument.as_deref(), limit, &now) {
        Ok(resp) => api_json(resp),
        Err(_) => db_err_503(),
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

    // Tolak %2e%2e dan literal `..` di path sebelum parse.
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

    // Canonicalize: pastikan target masih di dalam web_dir.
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

fn open_ro(state: &ApiState) -> Result<SqliteMarketStore, Response> {
    SqliteMarketStore::open_existing_read_only(&state.db_path).map_err(|_| db_err_503())
}

fn api_json<T: serde::Serialize>(body: T) -> Response {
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

/// A4: 503 selalu teks tetap — tidak pernah membocorkan path atau SQL.
fn db_err_503() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "database temporarily unavailable",
    )
        .into_response()
}

fn bad_request(msg: &str) -> Response {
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

/// A3: tambahkan CSP dan nosniff ke headers.
/// Dipanggil oleh guard_middleware untuk SEMUA respons.
fn add_security_headers(headers: &mut axum::http::HeaderMap) {
    headers.insert(
        header::HeaderName::from_static("content-security-policy"),
        "default-src 'self'".parse().unwrap(),
    );
    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        "nosniff".parse().unwrap(),
    );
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
