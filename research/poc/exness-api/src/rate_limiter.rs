use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use rand::Rng;
use tokio::sync::Mutex;

pub const DEFAULT_HEADROOM: f64 = 0.75; // strictly <= 80%
pub const MAX_CONSECUTIVE_429: u32 = 3;

#[derive(Debug, Clone)]
pub struct BucketSpec {
    pub effective_limit: usize,
    pub window: Duration,
}

#[derive(Debug)]
struct BucketState {
    spec: BucketSpec,
    timestamps: VecDeque<Instant>,
}

impl BucketState {
    fn new(limit: usize, window_sec: f64, headroom: f64) -> Self {
        let clamped_headroom = headroom.clamp(0.1, 0.80);
        let eff = ((limit as f64) * clamped_headroom).floor().max(1.0) as usize;
        Self {
            spec: BucketSpec {
                effective_limit: eff,
                window: Duration::from_secs_f64(window_sec.max(0.1)),
            },
            timestamps: VecDeque::new(),
        }
    }

    fn wait_duration(&mut self, now: Instant) -> Duration {
        while let Some(&front) = self.timestamps.front() {
            if now.saturating_duration_since(front) >= self.spec.window {
                self.timestamps.pop_front();
            } else {
                break;
            }
        }
        if self.timestamps.len() < self.spec.effective_limit {
            Duration::ZERO
        } else if let Some(&oldest) = self.timestamps.front() {
            let elapsed = now.saturating_duration_since(oldest);
            self.spec.window.saturating_sub(elapsed) + Duration::from_millis(25)
        } else {
            Duration::ZERO
        }
    }

    fn record(&mut self, now: Instant) {
        self.timestamps.push_back(now);
    }
}

pub struct DynamicRateLimiter {
    headroom: f64,
    inner: Mutex<LimiterInner>,
}

struct LimiterInner {
    global: BucketState,
    per_op: HashMap<String, BucketState>,
    consecutive_429: u32,
}

impl DynamicRateLimiter {
    pub fn new(headroom: f64) -> Self {
        let h = headroom.clamp(0.1, 0.80);
        Self {
            headroom: h,
            inner: Mutex::new(LimiterInner {
                // Conservative defaults before GET /limits is fetched
                global: BucketState::new(10, 1.0, h),
                per_op: HashMap::new(),
                consecutive_429: 0,
            }),
        }
    }

    pub async fn configure_from_limits_json(&self, limits_json: &serde_json::Value) {
        let mut inner = self.inner.lock().await;
        if let Some(rest) = limits_json.get("rest") {
            if let Some(g) = rest.get("global_account_rate") {
                if let (Some(lim), Some(win)) = (
                    g.get("limit").and_then(|v| v.as_u64()),
                    g.get("window_seconds").and_then(|v| v.as_f64()),
                ) {
                    inner.global = BucketState::new(lim as usize, win, self.headroom);
                }
            }
            if let Some(ops) = rest.get("operations").and_then(|v| v.as_array()) {
                for item in ops {
                    if let (Some(op_id), Some(lim), Some(win)) = (
                        item.get("api_operation_id").and_then(|v| v.as_str()),
                        item.get("limit").and_then(|v| v.as_u64()),
                        item.get("window_seconds").and_then(|v| v.as_f64()),
                    ) {
                        inner.per_op.insert(
                            op_id.to_string(),
                            BucketState::new(lim as usize, win, self.headroom),
                        );
                    }
                }
            }
            if let Some(ops_map) = rest.get("operations").and_then(|v| v.as_object()) {
                for (op_id, item) in ops_map {
                    if let (Some(lim), Some(win)) = (
                        item.get("limit").and_then(|v| v.as_u64()),
                        item.get("window_seconds").and_then(|v| v.as_f64()),
                    ) {
                        inner.per_op.insert(
                            op_id.clone(),
                            BucketState::new(lim as usize, win, self.headroom),
                        );
                    }
                }
            }
        }
    }

    pub async fn acquire(&self, operation_id: &str) {
        loop {
            let sleep_for = {
                let mut inner = self.inner.lock().await;
                let now = Instant::now();
                let wait_g = inner.global.wait_duration(now);
                let wait_op = inner
                    .per_op
                    .entry(operation_id.to_string())
                    .or_insert_with(|| BucketState::new(2, 1.0, self.headroom))
                    .wait_duration(now);
                let wait = wait_g.max(wait_op);
                if wait.is_zero() {
                    inner.global.record(now);
                    if let Some(b) = inner.per_op.get_mut(operation_id) {
                        b.record(now);
                    }
                    Duration::ZERO
                } else {
                    wait
                }
            };
            if sleep_for.is_zero() {
                // Small polite jitter to avoid burst synchronization
                let jitter_ms: u64 = rand::thread_rng().gen_range(10..=40);
                tokio::time::sleep(Duration::from_millis(jitter_ms)).await;
                return;
            }
            tokio::time::sleep(sleep_for).await;
        }
    }

    pub async fn record_success(&self) {
        let mut inner = self.inner.lock().await;
        inner.consecutive_429 = 0;
    }

    pub async fn record_429_and_should_abort(&self) -> (u32, bool) {
        let mut inner = self.inner.lock().await;
        inner.consecutive_429 += 1;
        let count = inner.consecutive_429;
        (count, count >= MAX_CONSECUTIVE_429)
    }

    pub fn backoff_with_jitter(attempt: u32) -> Duration {
        let base_ms = 1000u64.saturating_mul(1u64 << attempt.min(5));
        let jitter_ms: u64 = rand::thread_rng().gen_range(100..=500);
        Duration::from_millis(base_ms + jitter_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_headroom_at_80_percent_and_floors() {
        let b = BucketState::new(2, 1.0, 0.95);
        // 2 * 0.80 = 1.6 -> floor = 1
        assert_eq!(b.spec.effective_limit, 1);

        let b2 = BucketState::new(15, 1.0, 0.80);
        assert_eq!(b2.spec.effective_limit, 12);
    }
}
