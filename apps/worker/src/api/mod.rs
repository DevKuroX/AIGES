//! Engine API server (P14-07 read-only API, P14-10 authentication + kill switch).
//!
//! Loopback only, no TLS. Read endpoints remain sessionless. Command endpoints
//! require device-token login, session cookie, CSRF header, Origin, JSON body.

pub mod auth;
pub mod orders;
pub mod server;
pub use server::{
    serve, serve_with_session_limits, DEFAULT_SESSION_ABSOLUTE_SECONDS,
    DEFAULT_SESSION_IDLE_SECONDS,
};
