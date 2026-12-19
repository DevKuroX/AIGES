//! Engine host I/O-boundary clock (ARCHITECTURE Bab 5.4, ADR-030).
//!
//! Core crates (`research`, `risk-event`, `saksi-stats`, `domain` logic) never read the
//! system clock; the worker injects this clock at the I/O boundary.

use aiges_domain::Clock;
use chrono::{DateTime, Utc};

/// Wall-clock time source for the engine host process.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
