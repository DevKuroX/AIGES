//! Blocking weight-based rate limiter for Binance Spot public REST API (A-07, P0A-03).
//!
//! Reads the official `REQUEST_WEIGHT` minute quota from `exchangeInfo.rateLimits` and
//! enforces headroom `<= 0.75` (default 75%, e.g. 4500/6000). Requests are paced evenly
//! within the window so bursty traffic cannot overlap server-side windows. Also observes
//! the server-reported `X-MBX-USED-WEIGHT-1M` header.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Maximum fraction of the server-declared weight quota we consume (`<= 0.75`).
pub const DEFAULT_HEADROOM: f64 = 0.75;

#[derive(Debug)]
pub struct BlockingWeightRateLimiter {
    window: Duration,
    raw_limit: u32,
    effective_limit: u32,
    entries: VecDeque<(Instant, u32)>,
    used_weight: u32,
    server_used_weight: Option<(Instant, u32)>,
    last_record: Option<Instant>,
}

impl BlockingWeightRateLimiter {
    pub fn new(raw_limit_per_minute: u32, headroom: f64) -> Result<Self, String> {
        if raw_limit_per_minute == 0 {
            return Err("raw_limit_per_minute must be > 0".to_string());
        }
        if !(headroom > 0.0 && headroom <= DEFAULT_HEADROOM) {
            return Err(format!(
                "headroom must be in (0, 0.75] (policy <= 0.75), got {headroom}"
            ));
        }
        let effective_limit = ((raw_limit_per_minute as f64) * headroom).floor().max(1.0) as u32;
        Ok(Self {
            window: Duration::from_secs(60),
            raw_limit: raw_limit_per_minute,
            effective_limit,
            entries: VecDeque::new(),
            used_weight: 0,
            server_used_weight: None,
            last_record: None,
        })
    }

    /// Reads `rateLimits` from Binance `GET /api/v3/exchangeInfo`:
    /// `{"rateLimits":[{"rateLimitType":"REQUEST_WEIGHT","interval":"MINUTE","limit":6000}]}`.
    /// Fails closed when no `REQUEST_WEIGHT`/`MINUTE` entry exists.
    pub fn from_exchange_info(
        exchange_info: &serde_json::Value,
        headroom: f64,
    ) -> Result<Self, String> {
        let limits = exchange_info
            .get("rateLimits")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "exchangeInfo missing 'rateLimits' array (fail-closed)".to_string())?;
        let mut raw_limit: Option<u32> = None;
        for item in limits {
            let kind = item.get("rateLimitType").and_then(|v| v.as_str());
            let interval = item.get("interval").and_then(|v| v.as_str());
            if kind == Some("REQUEST_WEIGHT") && interval == Some("MINUTE") {
                raw_limit = item
                    .get("limit")
                    .and_then(|v| v.as_u64())
                    .map(|v| v.min(u32::MAX as u64) as u32);
                break;
            }
        }
        let raw = raw_limit.ok_or_else(|| {
            "exchangeInfo rateLimits missing REQUEST_WEIGHT/MINUTE entry (fail-closed)".to_string()
        })?;
        Self::new(raw, headroom)
    }

    pub fn raw_limit(&self) -> u32 {
        self.raw_limit
    }

    pub fn effective_limit(&self) -> u32 {
        self.effective_limit
    }

    pub fn observe_server_weight(&mut self, used_weight: u32) {
        self.observe_server_weight_at(used_weight, Instant::now());
    }

    pub fn observe_server_weight_at(&mut self, used_weight: u32, now: Instant) {
        self.server_used_weight = Some((now, used_weight));
    }

    fn evict_expired(&mut self, now: Instant) {
        while let Some((ts, w)) = self.entries.front() {
            if now.saturating_duration_since(*ts) >= self.window {
                self.used_weight = self.used_weight.saturating_sub(*w);
                self.entries.pop_front();
            } else {
                break;
            }
        }
        if let Some((ts, _)) = self.server_used_weight {
            if now.saturating_duration_since(ts) >= self.window {
                self.server_used_weight = None;
            }
        }
    }

    fn min_gap_for_weight(&self, weight: u32) -> Duration {
        // Pace proportionally to the weight consumed: a weight-2 request waits 2 slots.
        let window_ms = self.window.as_millis() as u64;
        let per_unit = window_ms / u64::from(self.effective_limit.max(1));
        Duration::from_millis(per_unit.saturating_mul(u64::from(weight.max(1))))
    }

    /// Reserves `weight` units at `now`; returns `Err(wait)` when the request must wait.
    pub fn try_acquire_at(&mut self, weight: u32, now: Instant) -> Result<(), Duration> {
        if weight == 0 {
            return Ok(());
        }
        self.evict_expired(now);
        let server_used = self.server_used_weight.map(|(_, w)| w).unwrap_or(0);
        let effective_used = self.used_weight.max(server_used);
        let window_wait = if effective_used.saturating_add(weight) > self.effective_limit {
            let wait_from_entries = self
                .entries
                .front()
                .map(|(ts, _)| {
                    self.window
                        .saturating_sub(now.saturating_duration_since(*ts))
                })
                .unwrap_or_else(|| Duration::from_secs(1));
            wait_from_entries.max(Duration::from_millis(50))
        } else {
            Duration::ZERO
        };
        let pace_wait = self
            .last_record
            .map(|last| {
                self.min_gap_for_weight(weight)
                    .saturating_sub(now.saturating_duration_since(last))
            })
            .unwrap_or(Duration::ZERO);
        let wait = window_wait.max(pace_wait);
        if !wait.is_zero() {
            return Err(wait);
        }
        self.entries.push_back((now, weight));
        self.used_weight = self.used_weight.saturating_add(weight);
        self.last_record = Some(now);
        Ok(())
    }

    pub fn acquire(&mut self, weight: u32) {
        loop {
            match self.try_acquire_at(weight, Instant::now()) {
                Ok(()) => return,
                Err(wait) => std::thread::sleep(wait),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headroom_above_75_percent_is_rejected_fail_closed() {
        assert!(BlockingWeightRateLimiter::new(6000, 0.80).is_err());
        assert!(BlockingWeightRateLimiter::new(0, 0.75).is_err());
        let lim = BlockingWeightRateLimiter::new(6000, 0.75).unwrap();
        assert_eq!(lim.raw_limit(), 6000);
        assert_eq!(lim.effective_limit(), 4500);
    }

    #[test]
    fn limiter_reads_request_weight_from_exchange_info() {
        let info = serde_json::json!({
            "rateLimits": [
                {"rateLimitType": "REQUEST_WEIGHT", "interval": "MINUTE", "intervalNum": 1, "limit": 6000},
                {"rateLimitType": "ORDERS", "interval": "SECOND", "intervalNum": 10, "limit": 100}
            ]
        });
        let lim = BlockingWeightRateLimiter::from_exchange_info(&info, 0.75).unwrap();
        assert_eq!(lim.effective_limit(), 4500);

        let missing = serde_json::json!({"rateLimits": []});
        assert!(BlockingWeightRateLimiter::from_exchange_info(&missing, 0.75).is_err());
        assert!(
            BlockingWeightRateLimiter::from_exchange_info(&serde_json::json!({}), 0.75).is_err()
        );
    }

    #[test]
    fn limiter_enforces_request_weight_and_headroom() {
        // Raw 100/min at 75% headroom -> effective 75 weight units per minute.
        let mut lim = BlockingWeightRateLimiter::new(100, 0.75).unwrap();
        assert_eq!(lim.effective_limit(), 75);
        let t0 = Instant::now();
        // First request of weight 50 at t0 is accepted.
        assert!(lim.try_acquire_at(50, t0).is_ok());
        // Immediately after, pacing requires wait proportional to weight (not zero).
        assert!(lim.try_acquire_at(1, t0).is_err());
        // At t0 + 61s the window has cleared; weight 50 fits again.
        let t1 = t0 + Duration::from_secs(61);
        assert!(lim.try_acquire_at(50, t1).is_ok());
        // Heavy request exceeding effective limit is rejected even after full window.
        let t2 = t1 + Duration::from_secs(61);
        assert!(lim.try_acquire_at(80, t2).is_err());
        // Exactly the remaining headroom (75) is allowed.
        assert!(lim.try_acquire_at(75, t2).is_ok());
        // Weight must consume `weight` units, not 1 (catches M5 weight-ignored mutant):
        // 50 used + 26 requested = 76 > 75 -> blocked inside the same window even after pacing.
        let mut lim2 = BlockingWeightRateLimiter::new(100, 0.75).unwrap();
        let t = Instant::now();
        assert!(lim2.try_acquire_at(50, t).is_ok());
        let t_mid = t + Duration::from_secs(50);
        assert!(lim2.try_acquire_at(26, t_mid).is_err());
        let t_clear = t + Duration::from_secs(61);
        assert!(lim2.try_acquire_at(25, t_clear).is_ok());
    }

    #[test]
    fn observed_server_weight_expires_after_window_preventing_livelock() {
        // Regression P0A-03-A1: server-reported weight at the cap must block within the
        // window, and expire after `window` (60s) so `acquire()` never livelocks forever.
        let mut lim = BlockingWeightRateLimiter::new(100, 0.75).unwrap();
        let t0 = Instant::now();
        lim.observe_server_weight_at(75, t0);
        assert!(lim.try_acquire_at(2, t0 + Duration::from_secs(10)).is_err());
        assert!(lim.try_acquire_at(2, t0 + Duration::from_secs(61)).is_ok());
    }
}
