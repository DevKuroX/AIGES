use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Weight-based sliding-window rate limiter for Binance Spot public REST API.
///
/// Enforces a conservative headroom cap (`<= 0.75` of official 1-minute weight limit,
/// e.g. `4500 / 6000`) and incorporates server-reported `X-MBX-USED-WEIGHT-1M`.
#[derive(Debug)]
pub struct WeightRateLimiter {
    window: Duration,
    raw_limit_per_window: u32,
    effective_limit: u32,
    entries: VecDeque<(Instant, u32)>,
    used_weight: u32,
    last_server_weight: Option<u32>,
}

impl WeightRateLimiter {
    pub fn new(raw_limit_per_minute: u32, headroom_pct: u32) -> Result<Self, String> {
        if raw_limit_per_minute == 0 {
            return Err("raw_limit_per_minute must be > 0".to_string());
        }
        if headroom_pct == 0 || headroom_pct > 75 {
            return Err(format!(
                "headroom_pct must be in 1..=75 (policy <= 0.75), got {headroom_pct}"
            ));
        }
        let effective_limit =
            ((raw_limit_per_minute as u64 * headroom_pct as u64) / 100).max(1) as u32;
        Ok(Self {
            window: Duration::from_secs(60),
            raw_limit_per_window: raw_limit_per_minute,
            effective_limit,
            entries: VecDeque::new(),
            used_weight: 0,
            last_server_weight: None,
        })
    }

    pub fn raw_limit(&self) -> u32 {
        self.raw_limit_per_window
    }

    pub fn effective_limit(&self) -> u32 {
        self.effective_limit
    }

    #[cfg(test)]
    pub fn used_weight(&self) -> u32 {
        self.used_weight
    }

    pub fn observe_server_weight(&mut self, server_weight: u32) {
        self.last_server_weight = Some(server_weight);
    }

    fn evict_expired(&mut self, now: Instant) {
        while let Some((ts, w)) = self.entries.front() {
            if now.duration_since(*ts) >= self.window {
                self.used_weight = self.used_weight.saturating_sub(*w);
                self.entries.pop_front();
            } else {
                break;
            }
        }
    }

    /// Attempts to reserve `weight` units at `now`. Returns `Ok(())` if within effective cap,
    /// or `Err(wait_duration)` if adding `weight` would exceed `effective_limit`.
    pub fn try_acquire_at(&mut self, weight: u32, now: Instant) -> Result<(), Duration> {
        if weight == 0 {
            return Ok(());
        }
        self.evict_expired(now);
        let effective_used = self.used_weight.max(self.last_server_weight.unwrap_or(0));
        if effective_used.saturating_add(weight) > self.effective_limit {
            let wait = self
                .entries
                .front()
                .map(|(ts, _)| self.window.saturating_sub(now.duration_since(*ts)))
                .unwrap_or(Duration::from_secs(1))
                .max(Duration::from_millis(50));
            return Err(wait);
        }
        self.entries.push_back((now, weight));
        self.used_weight = self.used_weight.saturating_add(weight);
        Ok(())
    }

    pub async fn acquire(&mut self, weight: u32) {
        loop {
            match self.try_acquire_at(weight, Instant::now()) {
                Ok(()) => return,
                Err(wait) => tokio::time::sleep(wait).await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_enforces_headroom_and_request_weight() {
        // Headroom > 75% is rejected fail-closed.
        assert!(WeightRateLimiter::new(6000, 80).is_err());

        // Raw 100/min at 75% headroom -> effective limit 75.
        let mut lim = WeightRateLimiter::new(100, 75).unwrap();
        assert_eq!(lim.effective_limit(), 75);

        let t0 = Instant::now();
        // Heavy request of weight 50 succeeds (used = 50 <= 75).
        assert!(lim.try_acquire_at(50, t0).is_ok());
        assert_eq!(lim.used_weight(), 50);

        // Second request of weight 30 exceeds 75 -> must be blocked (catches M2).
        assert!(lim.try_acquire_at(30, t0).is_err());

        // Smaller request of weight 25 fits exactly (50 + 25 = 75 <= 75).
        assert!(lim.try_acquire_at(25, t0).is_ok());
        assert_eq!(lim.used_weight(), 75);

        // Even weight 1 is now blocked until window expires.
        assert!(lim.try_acquire_at(1, t0).is_err());

        // After 61 seconds window clears and weight 50 succeeds again.
        let t1 = t0 + Duration::from_secs(61);
        assert!(lim.try_acquire_at(50, t1).is_ok());
    }
}
