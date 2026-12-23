//! Strategy exit-event contract (`FR-RESEARCH-22`, `SAKSI-C11`, ROADMAP B-10).
//!
//! A [`ExitEvent`] is issued by the Research Engine for one open position, referenced by
//! its `signal_id` (one candidate `signal_id` is one position; `SaksiTradeResult` is keyed
//! the same way). The event carries its own validity window, a per-`signal_id` sequence
//! number, and a reason. Recording an event is decided by the pure [`validate_exit_event`]
//! against an explicit [`ExitEventSequenceState`] and an explicit `at` instant: no system
//! clock and no I/O are read here.
//!
//! The contract is deliberately execution-free. SAKSI (or any later consumer) executes an
//! accepted event and never runs strategy logic (`SAKSI-C11`); nothing in this module
//! touches prices, orders, or a broker.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Contract version of the [`ExitEvent`] schema. A field or semantics change is a new version.
pub const EXIT_EVENT_CONTRACT_VERSION: &str = "exit-event-v1";
/// Maximum length of `event_id` and `signal_id` (characters).
pub const EXIT_EVENT_ID_MAX_CHARS: usize = 128;
/// Maximum length of the human-readable `reason` (characters).
pub const EXIT_EVENT_REASON_MAX_CHARS: usize = 512;

/// Strategy exit event for the position referenced by `signal_id` (`FR-RESEARCH-22`).
///
/// - `seq` is one-based and consecutive **per `signal_id`**;
/// - the event is valid from `issued_at` until `valid_until`, both included: recorded earlier
///   than `issued_at` it is not yet valid, recorded later than `valid_until` it is expired;
/// - `event_id` identifies one emission. Re-delivering the same event must not apply it twice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExitEvent {
    pub contract_version: String,
    pub event_id: String,
    /// Position reference: the candidate whose simulated position this event closes.
    pub signal_id: String,
    pub seq: u64,
    pub issued_at: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub reason: String,
}

impl ExitEvent {
    /// Builds an event with the current contract version. Fields are checked by
    /// [`ExitEvent::validate_shape`]; this constructor does not fail.
    pub fn new(
        event_id: impl Into<String>,
        signal_id: impl Into<String>,
        seq: u64,
        issued_at: DateTime<Utc>,
        valid_until: DateTime<Utc>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            contract_version: EXIT_EVENT_CONTRACT_VERSION.to_string(),
            event_id: event_id.into(),
            signal_id: signal_id.into(),
            seq,
            issued_at,
            valid_until,
            reason: reason.into(),
        }
    }

    /// Structural validation of the contract itself (no state, no clock).
    pub fn validate_shape(&self) -> crate::DomainResult<()> {
        if self.contract_version != EXIT_EVENT_CONTRACT_VERSION {
            return Err(crate::DomainError::ValidationError(format!(
                "exit event contract_version '{}' is not supported (expected '{}')",
                self.contract_version, EXIT_EVENT_CONTRACT_VERSION
            )));
        }
        for (field, value) in [("event_id", &self.event_id), ("signal_id", &self.signal_id)] {
            let trimmed = value.trim();
            if trimmed.is_empty() || trimmed.len() > EXIT_EVENT_ID_MAX_CHARS {
                return Err(crate::DomainError::ValidationError(format!(
                    "exit event {field} must be 1..={EXIT_EVENT_ID_MAX_CHARS} characters, got {}",
                    value.len()
                )));
            }
            if trimmed != value {
                return Err(crate::DomainError::ValidationError(format!(
                    "exit event {field} must not have leading or trailing whitespace"
                )));
            }
        }
        if self.seq == 0 {
            return Err(crate::DomainError::ValidationError(
                "exit event seq is one-based and must be >= 1".to_string(),
            ));
        }
        if self.valid_until <= self.issued_at {
            return Err(crate::DomainError::ValidationError(
                "exit event valid_until must be later than issued_at".to_string(),
            ));
        }
        let reason = self.reason.trim();
        if reason.is_empty() || reason.len() > EXIT_EVENT_REASON_MAX_CHARS {
            return Err(crate::DomainError::ValidationError(format!(
                "exit event reason must be 1..={EXIT_EVENT_REASON_MAX_CHARS} characters"
            )));
        }
        Ok(())
    }

    /// SHA-256 of the canonical JSON serialisation of the whole event. Equal events have
    /// equal hashes; this is the identity used for duplicate detection in the ledger.
    pub fn payload_hash_sha256(&self) -> crate::DomainResult<String> {
        let text = serde_json::to_string(self).map_err(|e| {
            crate::DomainError::ValidationError(format!("exit event is not serialisable: {e}"))
        })?;
        Ok(hex::encode(Sha256::digest(text.as_bytes())))
    }
}

/// Whether the position referenced by an exit event is still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PositionState {
    Open,
    Closed,
    /// The signal never became a position (not a candidate, or the order never filled).
    NeverOpened,
}

/// Point-in-time state a validator needs for one `signal_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitEventSequenceState {
    /// Sequence number of the last event applied for this `signal_id` (`None` = none yet).
    pub last_applied_seq: Option<u64>,
    pub position: PositionState,
}

/// Why an event was not applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "rejection", rename_all = "snake_case")]
pub enum ExitEventRejection {
    /// Recorded later than `valid_until`.
    Expired,
    /// `seq` is not exactly `last_applied_seq + 1`.
    OutOfSequence { expected: u64, actual: u64 },
    /// Another event with the same `(signal_id, seq)` was already applied.
    SequenceConflict,
    /// `signal_id` is not a known research record.
    UnknownSignal,
    /// Recorded before `issued_at`: applying it would be look-ahead or a wrong clock.
    NotYetValid,
    /// The signal never had a position to exit.
    NoPosition,
    /// `event_id` already names another applied event.
    EventIdConflict,
}

impl ExitEventRejection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Expired => "expired",
            Self::OutOfSequence { .. } => "out_of_sequence",
            Self::SequenceConflict => "sequence_conflict",
            Self::UnknownSignal => "unknown_signal",
            Self::NotYetValid => "not_yet_valid",
            Self::NoPosition => "no_position",
            Self::EventIdConflict => "event_id_conflict",
        }
    }
}

/// Decision for one delivered event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitEventDisposition {
    /// Valid, in sequence, open position: applied and recorded.
    Applied,
    /// The identical event was already applied; ignored and recorded.
    IgnoredDuplicate,
    /// The referenced position is already closed; recorded as not applicable.
    NotApplicablePositionClosed,
    /// Refused; the refusal is recorded.
    Rejected(ExitEventRejection),
}

impl ExitEventDisposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::IgnoredDuplicate => "ignored_duplicate",
            Self::NotApplicablePositionClosed => "not_applicable_position_closed",
            Self::Rejected(_) => "rejected",
        }
    }

    /// Human-readable detail stored with the decision.
    pub fn detail(&self) -> String {
        match self {
            Self::Applied => "exit event applied".to_string(),
            Self::IgnoredDuplicate => {
                "duplicate exit event ignored: identical event already applied".to_string()
            }
            Self::NotApplicablePositionClosed => {
                "exit event not applicable: referenced position already closed".to_string()
            }
            Self::Rejected(rejection) => match rejection {
                ExitEventRejection::Expired => {
                    "exit event rejected: recorded after valid_until (expired)".to_string()
                }
                ExitEventRejection::OutOfSequence { expected, actual } => format!(
                    "exit event rejected: seq {actual} is out of sequence (expected {expected})"
                ),
                ExitEventRejection::SequenceConflict => {
                    "exit event rejected: another event already occupies this seq for this signal"
                        .to_string()
                }
                ExitEventRejection::UnknownSignal => {
                    "exit event rejected: signal_id is not a known research record".to_string()
                }
                ExitEventRejection::NotYetValid => {
                    "exit event rejected: recorded before issued_at (not yet valid)".to_string()
                }
                ExitEventRejection::NoPosition => {
                    "exit event rejected: the signal never had a position".to_string()
                }
                ExitEventRejection::EventIdConflict => {
                    "exit event rejected: event_id already names another applied event".to_string()
                }
            },
        }
    }
}

/// Pure decision for one event delivered at `at`.
///
/// Precedence (first match wins):
/// 1. same `(signal_id, seq)` already applied: identical event -> [`ExitEventDisposition::IgnoredDuplicate`],
///    different content -> [`ExitEventRejection::SequenceConflict`];
/// 2. `at < issued_at` -> [`ExitEventRejection::NotYetValid`];
/// 3. `at > valid_until` -> [`ExitEventRejection::Expired`];
/// 4. position never opened -> [`ExitEventRejection::NoPosition`];
/// 5. position closed -> [`ExitEventDisposition::NotApplicablePositionClosed`];
/// 6. `seq != last_applied_seq + 1` -> [`ExitEventRejection::OutOfSequence`];
/// 7. otherwise [`ExitEventDisposition::Applied`].
///
/// [`ExitEventRejection::UnknownSignal`] and [`ExitEventRejection::EventIdConflict`] need the
/// whole ledger and are decided by the recorder before this function.
///
/// `at` is supplied by the caller (injectable clock) and is never read from the system.
pub fn validate_exit_event(
    event: &ExitEvent,
    state: &ExitEventSequenceState,
    applied_same_seq: Option<&ExitEvent>,
    at: DateTime<Utc>,
) -> ExitEventDisposition {
    if let Some(prior) = applied_same_seq {
        if prior == event {
            return ExitEventDisposition::IgnoredDuplicate;
        }
        return ExitEventDisposition::Rejected(ExitEventRejection::SequenceConflict);
    }
    if at < event.issued_at {
        return ExitEventDisposition::Rejected(ExitEventRejection::NotYetValid);
    }
    if at > event.valid_until {
        return ExitEventDisposition::Rejected(ExitEventRejection::Expired);
    }
    match state.position {
        PositionState::Open => {}
        PositionState::NeverOpened => {
            return ExitEventDisposition::Rejected(ExitEventRejection::NoPosition);
        }
        PositionState::Closed => return ExitEventDisposition::NotApplicablePositionClosed,
    }
    let expected = state.last_applied_seq.unwrap_or(0) + 1;
    if event.seq != expected {
        return ExitEventDisposition::Rejected(ExitEventRejection::OutOfSequence {
            expected,
            actual: event.seq,
        });
    }
    ExitEventDisposition::Applied
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{utc_from_text, DomainError};

    fn ts(text: &str) -> DateTime<Utc> {
        utc_from_text(text).unwrap()
    }

    fn event(seq: u64) -> ExitEvent {
        ExitEvent::new(
            format!("event-{seq}"),
            "signal-1",
            seq,
            ts("2026-01-18T00:00:00Z"),
            ts("2026-01-18T01:00:00Z"),
            "strategy reversal on close",
        )
    }

    fn open(last: Option<u64>) -> ExitEventSequenceState {
        ExitEventSequenceState {
            last_applied_seq: last,
            position: PositionState::Open,
        }
    }

    #[test]
    fn shape_rejects_invalid_contract_fields() {
        assert!(event(1).validate_shape().is_ok());

        let mut bad = event(1);
        bad.contract_version = "exit-event-v0".to_string();
        assert!(matches!(
            bad.validate_shape(),
            Err(DomainError::ValidationError(_))
        ));

        let mut bad = event(0);
        bad.seq = 0;
        assert!(bad.validate_shape().is_err());

        let mut bad = event(1);
        bad.valid_until = bad.issued_at;
        assert!(bad.validate_shape().is_err());

        let mut bad = event(1);
        bad.reason = "  ".to_string();
        assert!(bad.validate_shape().is_err());

        let mut bad = event(1);
        bad.signal_id = " signal-1".to_string();
        assert!(bad.validate_shape().is_err());

        let mut bad = event(1);
        bad.event_id = "x".repeat(EXIT_EVENT_ID_MAX_CHARS + 1);
        assert!(bad.validate_shape().is_err());
    }

    #[test]
    fn first_in_sequence_event_is_applied() {
        assert_eq!(
            validate_exit_event(&event(1), &open(None), None, ts("2026-01-18T00:30:00Z")),
            ExitEventDisposition::Applied
        );
        assert_eq!(
            validate_exit_event(&event(2), &open(Some(1)), None, ts("2026-01-18T00:30:00Z")),
            ExitEventDisposition::Applied
        );
    }

    #[test]
    fn duplicate_is_ignored_and_sequence_conflict_is_rejected() {
        let prior = event(1);
        assert_eq!(
            validate_exit_event(
                &prior.clone(),
                &open(Some(1)),
                Some(&prior),
                ts("2026-01-18T00:30:00Z")
            ),
            ExitEventDisposition::IgnoredDuplicate
        );
        let mut other = event(1);
        other.event_id = "event-1-other".to_string();
        assert_eq!(
            validate_exit_event(
                &other,
                &open(Some(1)),
                Some(&prior),
                ts("2026-01-18T00:30:00Z")
            ),
            ExitEventDisposition::Rejected(ExitEventRejection::SequenceConflict)
        );
    }

    #[test]
    fn out_of_sequence_is_rejected_in_both_directions() {
        assert_eq!(
            validate_exit_event(&event(3), &open(Some(1)), None, ts("2026-01-18T00:30:00Z")),
            ExitEventDisposition::Rejected(ExitEventRejection::OutOfSequence {
                expected: 2,
                actual: 3
            })
        );
        assert_eq!(
            validate_exit_event(&event(1), &open(Some(2)), None, ts("2026-01-18T00:30:00Z")),
            ExitEventDisposition::Rejected(ExitEventRejection::OutOfSequence {
                expected: 3,
                actual: 1
            })
        );
    }

    #[test]
    fn expired_event_is_rejected_at_or_after_valid_until() {
        let state = open(None);
        assert_eq!(
            validate_exit_event(&event(1), &state, None, ts("2026-01-18T01:00:00Z")),
            ExitEventDisposition::Applied
        );
        assert_eq!(
            validate_exit_event(&event(1), &state, None, ts("2026-01-18T01:00:00.000001Z")),
            ExitEventDisposition::Rejected(ExitEventRejection::Expired)
        );
    }

    #[test]
    fn closed_position_is_recorded_not_applicable_even_when_out_of_sequence() {
        let state = ExitEventSequenceState {
            last_applied_seq: Some(1),
            position: PositionState::Closed,
        };
        assert_eq!(
            validate_exit_event(&event(2), &state, None, ts("2026-01-18T00:30:00Z")),
            ExitEventDisposition::NotApplicablePositionClosed
        );
        assert_eq!(
            validate_exit_event(&event(9), &state, None, ts("2026-01-18T00:30:00Z")),
            ExitEventDisposition::NotApplicablePositionClosed
        );
        // Expiry still wins over a closed position: an expired event is never applied.
        assert_eq!(
            validate_exit_event(&event(2), &state, None, ts("2026-01-18T02:00:00Z")),
            ExitEventDisposition::Rejected(ExitEventRejection::Expired)
        );
    }

    #[test]
    fn decision_depends_on_supplied_instant_not_system_clock() {
        // The same event and state decide differently only because `at` differs.
        let state = open(None);
        let early = validate_exit_event(&event(1), &state, None, ts("2026-01-18T00:10:00Z"));
        let late = validate_exit_event(&event(1), &state, None, ts("2026-02-18T00:10:00Z"));
        assert_eq!(early, ExitEventDisposition::Applied);
        assert_eq!(
            late,
            ExitEventDisposition::Rejected(ExitEventRejection::Expired)
        );
    }

    #[test]
    fn payload_hash_is_stable_and_content_sensitive() {
        let a = event(1);
        let b = event(1);
        assert_eq!(
            a.payload_hash_sha256().unwrap(),
            b.payload_hash_sha256().unwrap()
        );
        assert_eq!(a.payload_hash_sha256().unwrap().len(), 64);
        let mut c = event(1);
        c.reason = "different".to_string();
        assert_ne!(
            a.payload_hash_sha256().unwrap(),
            c.payload_hash_sha256().unwrap()
        );
        // Serialisation round trip keeps the hash (stored and reloaded events compare equal).
        let text = serde_json::to_string(&a).unwrap();
        let back: ExitEvent = serde_json::from_str(&text).unwrap();
        assert_eq!(back, a);
        assert_eq!(
            back.payload_hash_sha256().unwrap(),
            a.payload_hash_sha256().unwrap()
        );
    }

    #[test]
    fn not_yet_valid_ends_exactly_at_issued_at() {
        let decide = |at: &str| validate_exit_event(&event(1), &open(None), None, ts(at));
        assert_eq!(
            decide("2026-01-17T23:59:59.999999Z"),
            ExitEventDisposition::Rejected(ExitEventRejection::NotYetValid)
        );
        assert_eq!(
            decide("2026-01-18T00:00:00Z"),
            ExitEventDisposition::Applied
        );
    }

    #[test]
    fn signal_without_position_is_rejected() {
        let state = ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::NeverOpened,
        };
        assert_eq!(
            validate_exit_event(&event(1), &state, None, ts("2026-01-18T00:30:00Z")),
            ExitEventDisposition::Rejected(ExitEventRejection::NoPosition)
        );
    }
}
