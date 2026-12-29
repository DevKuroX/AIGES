//! Engine API server (P14-07, ADR-029).
//!
//! Hanya GET/HEAD, hanya loopback, tidak ada token/CORS/TLS.

pub mod server;
pub use server::serve;
