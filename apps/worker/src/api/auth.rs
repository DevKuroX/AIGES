//! Authentication primitives for the local Engine API (`P14-10`):
//! random secrets, constant-time comparison, in-memory browser sessions, and
//! the global failed-login delay.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use aiges_storage::{api_device_is_revoked, SqliteMarketStore};
use rand::rngs::OsRng;
use rand::RngCore;

/// Generates `bytes` random bytes from the OS CSPRNG and returns lowercase hex.
pub fn generate_secret_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

/// Compares two byte strings without early-exit data-dependent branching.
/// Length differences return false (all compared secrets here have fixed length).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    Invalid,
    IdleExpired,
    AbsoluteExpired,
    Revoked,
    DatabaseUnavailable,
}

#[derive(Clone)]
pub struct SessionAuth {
    pub session_id: String,
    pub device_id: String,
    pub csrf_token: String,
}

struct Session {
    device_id: String,
    csrf_token: String,
    created_at: Instant,
    last_seen: Instant,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never expose session identifiers or CSRF tokens through Debug.
        f.debug_struct("Session")
            .field("device_id", &self.device_id)
            .finish_non_exhaustive()
    }
}

/// In-memory browser sessions. A server restart loses every session.
pub struct SessionStore {
    sessions: HashMap<String, Session>,
    idle_timeout: Duration,
    absolute_timeout: Duration,
}

impl SessionStore {
    pub fn new(idle_timeout: Duration, absolute_timeout: Duration) -> Self {
        Self {
            sessions: HashMap::new(),
            idle_timeout,
            absolute_timeout,
        }
    }

    pub fn create(&mut self, device_id: String, csrf_token: String, now: Instant) -> String {
        let session_id = generate_secret_hex(32);
        self.sessions.insert(
            session_id.clone(),
            Session {
                device_id,
                csrf_token,
                created_at: now,
                last_seen: now,
            },
        );
        session_id
    }

    pub fn validate(
        &mut self,
        session_id: Option<&str>,
        now: Instant,
        db_path: &Path,
    ) -> Result<SessionAuth, SessionError> {
        let Some(sid) = session_id else {
            return Err(SessionError::Invalid);
        };
        let mut found_key: Option<String> = None;
        for key in self.sessions.keys() {
            if constant_time_eq(key.as_bytes(), sid.as_bytes()) {
                found_key = Some(key.clone());
            }
        }
        let Some(key) = found_key else {
            return Err(SessionError::Invalid);
        };
        let (device_id, csrf_token, created_at, last_seen) = {
            let session = self.sessions.get(&key).expect("key just found");
            (
                session.device_id.clone(),
                session.csrf_token.clone(),
                session.created_at,
                session.last_seen,
            )
        };

        if now.saturating_duration_since(created_at) >= self.absolute_timeout {
            self.sessions.remove(&key);
            return Err(SessionError::AbsoluteExpired);
        }
        if now.saturating_duration_since(last_seen) >= self.idle_timeout {
            self.sessions.remove(&key);
            return Err(SessionError::IdleExpired);
        }

        let store = SqliteMarketStore::open_existing_read_only(db_path)
            .map_err(|_| SessionError::DatabaseUnavailable)?;
        let revoked = api_device_is_revoked(&store, &device_id)
            .map_err(|_| SessionError::DatabaseUnavailable)?;
        if revoked {
            self.sessions.remove(&key);
            return Err(SessionError::Revoked);
        }

        if let Some(session) = self.sessions.get_mut(&key) {
            session.last_seen = now;
        }
        Ok(SessionAuth {
            session_id: key,
            device_id,
            csrf_token,
        })
    }

    pub fn remove(&mut self, session_id: &str) {
        let mut found_key: Option<String> = None;
        for key in self.sessions.keys() {
            if constant_time_eq(key.as_bytes(), session_id.as_bytes()) {
                found_key = Some(key.clone());
            }
        }
        if let Some(key) = found_key {
            self.sessions.remove(&key);
        }
    }
}

/// Global failed-login backoff: each failure increases the delay before the
/// uniform failure response is returned. Reset after a successful login.
pub struct LoginRateLimiter {
    failures: AtomicU32,
}

impl Default for LoginRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl LoginRateLimiter {
    pub fn new() -> Self {
        Self {
            failures: AtomicU32::new(0),
        }
    }

    pub fn record_failure(&self) -> Duration {
        let n = self.failures.fetch_add(1, Ordering::SeqCst) + 1;
        let exponent = (n - 1).min(4);
        let millis = 100u64.saturating_mul(1u64 << exponent);
        Duration::from_millis(millis.min(2_000))
    }

    pub fn reset(&self) {
        self.failures.store(0, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_rate_limiter_backoff_increases_caps_and_resets() {
        let limiter = LoginRateLimiter::new();
        for ms in [100u64, 200, 400, 800, 1600, 1600] {
            assert_eq!(
                limiter.record_failure(),
                Duration::from_millis(ms),
                "backoff at step should be {ms} ms"
            );
        }
        limiter.reset();
        assert_eq!(
            limiter.record_failure(),
            Duration::from_millis(100),
            "successful login reset must return delay to 100 ms"
        );
    }
}
