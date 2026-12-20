//! Synchronous blocking rate limiter for Exness Trader API (ADR-030: core stays sync).
//!
//! Reads per-operation quotas from `GET /limits` and enforces headroom `<= 0.75`.
//! Tracks consecutive HTTP 429 responses and aborts when repeated 429s occur.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Maximum fraction of server-declared quota we consume (<= 0.75 per A-06 requirement).
pub const DEFAULT_HEADROOM: f64 = 0.75;
/// Abort if we hit this many consecutive HTTP 429 responses.
pub const MAX_CONSECUTIVE_429: u32 = 5;

#[derive(Debug, Clone)]
pub struct BucketPolicy {
    pub raw_limit: u32,
    pub effective_limit: u32,
    pub window: Duration,
}

struct LimiterState {
    headroom: f64,
    buckets: HashMap<String, (BucketPolicy, VecDeque<Instant>)>,
    consecutive_429: u32,
    total_429: u64,
    total_requests: u64,
}

pub struct BlockingRateLimiter {
    state: Mutex<LimiterState>,
}

impl BlockingRateLimiter {
    pub fn new(headroom: f64) -> Self {
        let clamped = headroom.clamp(0.10, DEFAULT_HEADROOM);
        let mut buckets = HashMap::new();
        // Conservative default before GET /limits is fetched.
        buckets.insert(
            "__default__".to_string(),
            (
                Self::policy_for(10, Duration::from_secs(1), clamped),
                VecDeque::new(),
            ),
        );
        Self {
            state: Mutex::new(LimiterState {
                headroom: clamped,
                buckets,
                consecutive_429: 0,
                total_429: 0,
                total_requests: 0,
            }),
        }
    }

    pub fn policy_for(raw_limit: u32, window: Duration, headroom: f64) -> BucketPolicy {
        let effective = ((raw_limit as f64) * headroom).floor().max(1.0) as u32;
        BucketPolicy {
            raw_limit,
            effective_limit: effective,
            window,
        }
    }

    pub fn effective_limit_for(&self, operation_id: &str) -> Option<u32> {
        let guard = self.state.lock().expect("rate limiter mutex");
        guard
            .buckets
            .get(operation_id)
            .or_else(|| guard.buckets.get("__default__"))
            .map(|(p, _)| p.effective_limit)
    }

    pub fn configure_from_limits_json(&self, limits_json: &serde_json::Value) {
        let mut guard = self.state.lock().expect("rate limiter mutex");
        let headroom = guard.headroom;

        if let Some(rest_arr) = limits_json
            .get("rest")
            .or_else(|| limits_json.get("rest_limits"))
            .and_then(|v| v.as_array())
        {
            for item in rest_arr {
                let op = item
                    .get("operation_id")
                    .or_else(|| item.get("operation"))
                    .or_else(|| item.get("endpoint"))
                    .and_then(|v| v.as_str());
                let limit = item
                    .get("limit")
                    .or_else(|| item.get("requests"))
                    .or_else(|| item.get("max_requests"))
                    .and_then(|v| v.as_u64());
                let window_sec = item
                    .get("window_seconds")
                    .or_else(|| item.get("period_seconds"))
                    .or_else(|| item.get("interval_seconds"))
                    .or_else(|| item.get("window"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1)
                    .max(1);

                if let (Some(op_name), Some(lim)) = (op, limit) {
                    let pol = Self::policy_for(
                        lim.min(u32::MAX as u64) as u32,
                        Duration::from_secs(window_sec),
                        headroom,
                    );
                    guard
                        .buckets
                        .insert(op_name.to_string(), (pol, VecDeque::new()));
                }
            }
        }
    }

    /// Computes how long to sleep before allowing `operation_id` at `now`, and records
    /// the slot when ready. Separated from `std::thread::sleep` so unit tests can verify
    /// headroom enforcement deterministically without wall-clock delays.
    pub fn try_acquire_at(&self, operation_id: &str, now: Instant) -> Result<(), Duration> {
        let mut guard = self.state.lock().expect("rate limiter mutex");
        let key = if guard.buckets.contains_key(operation_id) {
            operation_id.to_string()
        } else {
            "__default__".to_string()
        };
        let (policy, timestamps) = guard
            .buckets
            .get_mut(&key)
            .expect("default rate limit bucket must exist");

        while let Some(&front) = timestamps.front() {
            if now.saturating_duration_since(front) >= policy.window {
                timestamps.pop_front();
            } else {
                break;
            }
        }

        if timestamps.len() < policy.effective_limit as usize {
            timestamps.push_back(now);
            guard.total_requests += 1;
            Ok(())
        } else {
            let oldest = *timestamps.front().expect("non-empty bucket");
            let wait = policy
                .window
                .saturating_sub(now.saturating_duration_since(oldest))
                + Duration::from_millis(10);
            Err(wait)
        }
    }

    pub fn acquire_blocking(&self, operation_id: &str) {
        loop {
            match self.try_acquire_at(operation_id, Instant::now()) {
                Ok(()) => return,
                Err(wait) => std::thread::sleep(wait),
            }
        }
    }

    pub fn record_429_and_should_abort(&self) -> (u32, bool) {
        let mut guard = self.state.lock().expect("rate limiter mutex");
        guard.consecutive_429 += 1;
        guard.total_429 += 1;
        let cnt = guard.consecutive_429;
        (cnt, cnt >= MAX_CONSECUTIVE_429)
    }

    pub fn record_success(&self) {
        let mut guard = self.state.lock().expect("rate limiter mutex");
        guard.consecutive_429 = 0;
    }

    pub fn stats(&self) -> (u64, u64) {
        let guard = self.state.lock().expect("rate limiter mutex");
        (guard.total_requests, guard.total_429)
    }

    /// Exponential backoff with deterministic-free sub-second jitter (no external RNG crate).
    pub fn backoff_with_jitter(attempt: u32) -> Duration {
        let base_ms: u64 = 500u64.saturating_mul(1u64 << attempt.min(5));
        let jitter_ms: u64 = u64::from(chrono::Utc::now().timestamp_subsec_nanos() % 250);
        Duration::from_millis((base_ms + jitter_ms).min(15_000))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn headroom_caps_effective_limit_at_75_percent_and_blocks_excess() {
        let limiter = BlockingRateLimiter::new(0.75);
        limiter.configure_from_limits_json(&json!({
            "rest": [
                { "operation_id": "getCandleHistory", "limit": 4, "window_seconds": 1 }
            ]
        }));
        // floor(4 * 0.75) == 3
        assert_eq!(limiter.effective_limit_for("getCandleHistory"), Some(3));

        let t0 = Instant::now();
        assert!(limiter.try_acquire_at("getCandleHistory", t0).is_ok());
        assert!(limiter.try_acquire_at("getCandleHistory", t0).is_ok());
        assert!(limiter.try_acquire_at("getCandleHistory", t0).is_ok());
        // 4th request inside the same 1s window must be throttled!
        let wait = limiter
            .try_acquire_at("getCandleHistory", t0)
            .expect_err("4th request must exceed 0.75 headroom on limit=4");
        assert!(wait >= Duration::from_secs(1));
    }

    #[test]
    fn repeated_429_triggers_abort_threshold() {
        let limiter = BlockingRateLimiter::new(0.75);
        for i in 1..MAX_CONSECUTIVE_429 {
            let (cnt, abort) = limiter.record_429_and_should_abort();
            assert_eq!(cnt, i);
            assert!(!abort);
        }
        let (cnt, abort) = limiter.record_429_and_should_abort();
        assert_eq!(cnt, MAX_CONSECUTIVE_429);
        assert!(abort);
    }
}
