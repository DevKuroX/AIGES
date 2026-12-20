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

    /// Applies the quotas from an Exness `GET /limits` response.
    ///
    /// Expected shape (Exness Trader API, verified in PoC-05):
    /// `{"rest": {"global_account_rate": {"limit", "window_seconds"},
    ///            "methods": [{"api_operation_id", "rate_limit": {"limit", "window_seconds"}}]}}`.
    ///
    /// The global account rate becomes the `__global__` bucket (checked on every request) and
    /// replaces the pre-limits `__default__`. Returns the number of per-operation quotas applied.
    /// Fails closed with an error when neither the global rate nor any operation quota can be
    /// read, so a schema change can never silently fall back to an unverified default.
    pub fn configure_from_limits_json(
        &self,
        limits_json: &serde_json::Value,
    ) -> Result<usize, String> {
        let mut guard = self.state.lock().expect("rate limiter mutex");
        let headroom = guard.headroom;
        // Exness `GET /limits` wraps `"rest"` inside an outer `"limits"` object:
        // `{"limits": {"rest": {...}, "ws": {...}}}` (F-32). Accept both wrapped and unwrapped.
        let root = limits_json.get("limits").unwrap_or(limits_json);
        let rest = root
            .get("rest")
            .ok_or_else(|| "GET /limits response has no 'rest' object".to_string())?;

        let read_rate = |v: &serde_json::Value| -> Option<(u32, Duration)> {
            let limit = v.get("limit").and_then(|x| x.as_u64())?;
            let window = v.get("window_seconds").and_then(|x| x.as_u64())?;
            if limit == 0 || window == 0 {
                return None;
            }
            Some((
                limit.min(u32::MAX as u64) as u32,
                Duration::from_secs(window),
            ))
        };

        let global = rest.get("global_account_rate").and_then(read_rate);
        let mut applied = 0usize;
        if let Some(methods) = rest.get("methods").and_then(|v| v.as_array()) {
            for item in methods {
                let op = item.get("api_operation_id").and_then(|v| v.as_str());
                let rate = item.get("rate_limit").and_then(read_rate);
                if let (Some(op_name), Some((lim, win))) = (op, rate) {
                    guard.buckets.insert(
                        op_name.to_string(),
                        (Self::policy_for(lim, win, headroom), VecDeque::new()),
                    );
                    applied += 1;
                }
            }
        }

        match global {
            Some((lim, win)) => {
                let pol = Self::policy_for(lim, win, headroom);
                guard
                    .buckets
                    .insert("__global__".to_string(), (pol.clone(), VecDeque::new()));
                guard
                    .buckets
                    .insert("__default__".to_string(), (pol, VecDeque::new()));
            }
            None if applied == 0 => {
                return Err(
                    "GET /limits: no global_account_rate and no methods[].rate_limit could be read (fail-closed)"
                        .to_string(),
                );
            }
            None => {}
        }
        Ok(applied)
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
        let mut keys = vec![key];
        if guard.buckets.contains_key("__global__") && keys[0] != "__global__" {
            keys.push("__global__".to_string());
        }

        // First pass: prune and find the longest required wait across all applicable buckets.
        let mut max_wait: Option<Duration> = None;
        for k in &keys {
            let (policy, timestamps) = guard
                .buckets
                .get_mut(k)
                .expect("rate limit bucket must exist");
            while let Some(&front) = timestamps.front() {
                if now.saturating_duration_since(front) >= policy.window {
                    timestamps.pop_front();
                } else {
                    break;
                }
            }
            if timestamps.len() >= policy.effective_limit as usize {
                let oldest = *timestamps.front().expect("non-empty bucket");
                let wait = policy
                    .window
                    .saturating_sub(now.saturating_duration_since(oldest))
                    + Duration::from_millis(10);
                max_wait = Some(max_wait.map_or(wait, |w| w.max(wait)));
            }
        }
        if let Some(wait) = max_wait {
            return Err(wait);
        }
        // Second pass: every bucket has room; record the slot in all of them.
        for k in &keys {
            if let Some((_, timestamps)) = guard.buckets.get_mut(k) {
                timestamps.push_back(now);
            }
        }
        guard.total_requests += 1;
        Ok(())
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

/// Extracts the WebSocket strike threshold from an Exness `GET /limits` payload
/// (`limits.ws.strikes.threshold`, defaulting conservatively to `10` if absent).
pub fn extract_ws_strike_threshold(limits_json: &serde_json::Value) -> u32 {
    let root = limits_json.get("limits").unwrap_or(limits_json);
    root.get("ws")
        .and_then(|ws| ws.get("strikes"))
        .and_then(|s| s.get("threshold"))
        .and_then(|v| v.as_u64())
        .map(|v| v.clamp(1, 100) as u32)
        .unwrap_or(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Shape copied from the real Exness `GET /limits` response recorded in PoC-05
    /// (`research/poc/exness-api/results/rest_probe_summary.json`), trimmed to the fields used.
    fn exness_limits_fixture() -> serde_json::Value {
        json!({
            "rest": {
                "global_account_rate": { "limit": 15, "window_seconds": 1 },
                "methods": [
                    { "api_operation_id": "getCandleHistory", "http_method": "GET",
                      "rate_limit": { "limit": 2, "window_seconds": 1 } },
                    { "api_operation_id": "getAccountDetails", "http_method": "GET",
                      "rate_limit": { "limit": 4, "window_seconds": 1 } }
                ]
            }
        })
    }

    #[test]
    fn headroom_caps_effective_limit_at_75_percent_and_blocks_excess() {
        let limiter = BlockingRateLimiter::new(0.75);
        let applied = limiter
            .configure_from_limits_json(&exness_limits_fixture())
            .expect("real Exness limits shape must parse");
        assert_eq!(applied, 2);
        // floor(4 * 0.75) == 3; floor(2 * 0.75) == 1; global floor(15 * 0.75) == 11.
        assert_eq!(limiter.effective_limit_for("getAccountDetails"), Some(3));
        assert_eq!(limiter.effective_limit_for("getCandleHistory"), Some(1));
        assert_eq!(limiter.effective_limit_for("__global__"), Some(11));

        let t0 = Instant::now();
        assert!(limiter.try_acquire_at("getAccountDetails", t0).is_ok());
        assert!(limiter.try_acquire_at("getAccountDetails", t0).is_ok());
        assert!(limiter.try_acquire_at("getAccountDetails", t0).is_ok());
        let wait = limiter
            .try_acquire_at("getAccountDetails", t0)
            .expect_err("4th request must exceed 0.75 headroom on limit=4");
        assert!(wait >= Duration::from_secs(1));

        // Candles: limit 2/s -> only 1 request per second at 0.75 headroom.
        assert!(limiter.try_acquire_at("getCandleHistory", t0).is_ok());
        assert!(limiter.try_acquire_at("getCandleHistory", t0).is_err());
    }

    #[test]
    fn global_account_rate_applies_across_operations() {
        let limiter = BlockingRateLimiter::new(0.75);
        limiter
            .configure_from_limits_json(&json!({
                "rest": {
                    "global_account_rate": { "limit": 4, "window_seconds": 1 },
                    "methods": [
                        { "api_operation_id": "a", "rate_limit": { "limit": 100, "window_seconds": 1 } },
                        { "api_operation_id": "b", "rate_limit": { "limit": 100, "window_seconds": 1 } }
                    ]
                }
            }))
            .unwrap();
        let t0 = Instant::now();
        // global floor(4 * 0.75) == 3 shared by both operations.
        assert!(limiter.try_acquire_at("a", t0).is_ok());
        assert!(limiter.try_acquire_at("b", t0).is_ok());
        assert!(limiter.try_acquire_at("a", t0).is_ok());
        assert!(limiter.try_acquire_at("b", t0).is_err());
        // Operations unknown to /limits fall under the global rate as well.
        assert!(limiter.try_acquire_at("unknownOp", t0).is_err());
    }

    #[test]
    fn unreadable_limits_fail_closed_instead_of_silent_default() {
        let limiter = BlockingRateLimiter::new(0.75);
        // The old (wrong) assumed shape must be rejected, not silently ignored.
        let err = limiter
            .configure_from_limits_json(&json!({
                "rest": [ { "operation_id": "getCandleHistory", "limit": 4, "window_seconds": 1 } ]
            }))
            .expect_err("unreadable limits must fail closed");
        assert!(err.contains("fail-closed"));
        assert!(limiter.configure_from_limits_json(&json!({})).is_err());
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

    #[test]
    fn wrapped_limits_envelope_f32_parses_rest_and_ws_strikes() {
        let wrapped = json!({
            "limits": {
                "rest": {
                    "global_account_rate": { "limit": 15, "window_seconds": 1 },
                    "methods": [
                        {
                            "api_operation_id": "getCandleHistory",
                            "http_method": "GET",
                            "rate_limit": { "limit": 2, "window_seconds": 1 }
                        }
                    ]
                },
                "ws": {
                    "strikes": { "threshold": 10 }
                }
            }
        });
        let limiter = BlockingRateLimiter::new(0.75);
        let applied = limiter
            .configure_from_limits_json(&wrapped)
            .expect("wrapped Exness GET /limits envelope must parse");
        assert_eq!(applied, 1);
        assert_eq!(limiter.effective_limit_for("getCandleHistory"), Some(1));
        assert_eq!(limiter.effective_limit_for("__global__"), Some(11));
        assert_eq!(extract_ws_strike_threshold(&wrapped), 10);
    }
}
