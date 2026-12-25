//! Evidence Ledger recording of strategy exit events (ROADMAP B-10, `FR-RESEARCH-22`).
//!
//! Storage only. Every decision is made by the pure `aiges_domain::validate_exit_event`
//! against state loaded inside one IMMEDIATE transaction and an explicit `received_at`
//! instant supplied by the caller (injectable clock; no system clock is read here).
//!
//! - `exit_events`: applied events only, keyed `(signal_id, event_seq)`;
//! - `exit_event_journal`: one append-only row per received event with its disposition, so
//!   ignored, not-applicable and rejected deliveries are recorded too;
//! - both tables refuse `UPDATE`/`DELETE` at the database layer.
//!
//! No strategy logic runs here and nothing is sent to any execution venue.

use aiges_domain::{
    utc_from_text, utc_to_text, validate_exit_event, DomainError, DomainResult, ExitEvent,
    ExitEventDisposition, ExitEventRejection, ExitEventSequenceState, PositionState,
    ResearchDecision, SaksiOutcome,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use crate::SqliteMarketStore;

/// Result of recording one delivered event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitEventRecordOutcome {
    /// Decision taken for this delivery.
    pub disposition: ExitEventDisposition,
    /// Row id of the journal entry that recorded this delivery.
    pub journal_seq: i64,
}

/// One received exit event and how it was decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitEventJournalEntry {
    pub journal_seq: i64,
    pub signal_id: String,
    pub event_id: String,
    pub event_seq: u64,
    pub contract_version: String,
    /// Event exactly as received (serialised), never rewritten.
    pub event_json: String,
    pub payload_hash_sha256: String,
    pub disposition: ExitEventDisposition,
    pub detail: String,
    pub received_at: DateTime<Utc>,
}

fn storage_err(e: impl std::fmt::Display) -> DomainError {
    DomainError::StorageError(e.to_string())
}

/// Loads the validator state for one `signal_id` inside the given connection.
///
/// Position state source (P0, documented assumption): the SAKSI Evidence Ledger. First match:
/// - no decision of this signal is a `SIGNAL_CANDIDATE`: `NeverOpened`;
/// - any ledger row has a closing outcome: `Closed`;
/// - every ledger row ended without a fill (expired or skipped): `NeverOpened`;
/// - a row whose data ended while pending or open, or no row yet: `Open`.
fn load_state(conn: &Connection, signal_id: &str) -> DomainResult<ExitEventSequenceState> {
    let last_applied_seq: Option<i64> = conn
        .query_row(
            "SELECT MAX(event_seq) FROM exit_events WHERE signal_id = ?1",
            params![signal_id],
            |r| r.get(0),
        )
        .map_err(storage_err)?;
    let is_candidate: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM evaluated_research_records
                            WHERE signal_id = ?1 AND research_decision = ?2)
                 OR EXISTS (SELECT 1 FROM research_decision_records
                            WHERE signal_id = ?1 AND research_decision = ?2)",
            params![signal_id, ResearchDecision::SignalCandidate.as_str()],
            |r| r.get(0),
        )
        .map_err(storage_err)?;
    let (rows, not_filled, still_open): (i64, i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE outcome IN (?2, ?3)),
                    COUNT(*) FILTER (WHERE outcome IN (?4, ?5, ?6))
             FROM saksi_evidence_ledger WHERE signal_id = ?1",
            params![
                signal_id,
                SaksiOutcome::UnfilledExpired.as_str(),
                SaksiOutcome::SkippedPortfolioTier2Limit.as_str(),
                SaksiOutcome::PendingAtDataEnd.as_str(),
                SaksiOutcome::OpenAtDataEnd.as_str(),
                SaksiOutcome::FrozenSuspendedStaleMark.as_str(),
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(storage_err)?;
    let position = if !is_candidate {
        PositionState::NeverOpened
    } else if rows > not_filled + still_open {
        PositionState::Closed
    } else if rows > 0 && still_open == 0 {
        PositionState::NeverOpened
    } else {
        PositionState::Open
    };
    Ok(ExitEventSequenceState {
        last_applied_seq: last_applied_seq.map(|v| v as u64),
        position,
    })
}

fn load_applied_same_seq(
    conn: &Connection,
    signal_id: &str,
    seq: u64,
) -> DomainResult<Option<ExitEvent>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT event_json FROM exit_events WHERE signal_id = ?1 AND event_seq = ?2",
            params![signal_id, seq as i64],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_err)?;
    raw.map(|text| {
        serde_json::from_str(&text)
            .map_err(|e| storage_err(format!("corrupt exit_events row: {e}")))
    })
    .transpose()
}

impl SqliteMarketStore {
    /// Current validator state for one `signal_id` (see [`load_state`] for the position rule).
    pub fn exit_event_sequence_state(
        &self,
        signal_id: &str,
    ) -> DomainResult<ExitEventSequenceState> {
        load_state(&self.conn, signal_id)
    }

    /// Validates and records one delivered exit event at `received_at`.
    ///
    /// The event is validated structurally first (a malformed contract is an error and is not
    /// recorded). Every decided delivery adds exactly one journal row; only
    /// [`ExitEventDisposition::Applied`] adds an `exit_events` row. Recording the same event
    /// again leaves `exit_events` unchanged (`IgnoredDuplicate`), also across process
    /// restarts, because the decision state lives in the database.
    pub fn record_exit_event(
        &mut self,
        event: &ExitEvent,
        received_at: DateTime<Utc>,
    ) -> DomainResult<ExitEventRecordOutcome> {
        event.validate_shape().map_err(|e| {
            DomainError::ValidationError(format!("exit event rejected before recording: {e}"))
        })?;
        let payload_hash = event.payload_hash_sha256()?;
        let event_json = serde_json::to_string(event).map_err(storage_err)?;
        let received_at_text = utc_to_text(&received_at);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;

        let known: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM evaluated_research_records WHERE signal_id = ?1",
                params![event.signal_id],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        let disposition = if known == 0 {
            ExitEventDisposition::Rejected(ExitEventRejection::UnknownSignal)
        } else {
            let state = load_state(&tx, &event.signal_id)?;
            let applied_same_seq = load_applied_same_seq(&tx, &event.signal_id, event.seq)?;
            let event_id_used: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM exit_events WHERE event_id = ?1)",
                    params![event.event_id],
                    |r| r.get(0),
                )
                .map_err(storage_err)?;
            if applied_same_seq.is_none() && event_id_used {
                // The id already names an applied event of another seq or signal.
                ExitEventDisposition::Rejected(ExitEventRejection::EventIdConflict)
            } else {
                validate_exit_event(event, &state, applied_same_seq.as_ref(), received_at)
            }
        };

        if disposition == ExitEventDisposition::Applied {
            tx.execute(
                "INSERT INTO exit_events
                 (signal_id, event_seq, event_id, contract_version, issued_at, valid_until,
                  reason, event_json, payload_hash_sha256, received_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    event.signal_id,
                    event.seq as i64,
                    event.event_id,
                    event.contract_version,
                    utc_to_text(&event.issued_at),
                    utc_to_text(&event.valid_until),
                    event.reason,
                    event_json,
                    payload_hash,
                    received_at_text,
                ],
            )
            .map_err(storage_err)?;
        }

        let (rejection_reason, rejection_expected, rejection_actual) = match &disposition {
            ExitEventDisposition::Rejected(rejection) => match rejection {
                ExitEventRejection::Expired => (Some("expired"), None, None),
                ExitEventRejection::OutOfSequence { expected, actual } => (
                    Some("out_of_sequence"),
                    Some(*expected as i64),
                    Some(*actual as i64),
                ),
                ExitEventRejection::SequenceConflict => (Some("sequence_conflict"), None, None),
                ExitEventRejection::UnknownSignal
                | ExitEventRejection::NotYetValid
                | ExitEventRejection::NoPosition
                | ExitEventRejection::EventIdConflict => (Some(rejection.as_str()), None, None),
            },
            _ => (None, None, None),
        };
        tx.execute(
            "INSERT INTO exit_event_journal
             (signal_id, event_id, event_seq, contract_version, event_json, payload_hash_sha256,
              disposition, rejection_reason, rejection_expected, rejection_actual, detail, received_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                event.signal_id,
                event.event_id,
                event.seq as i64,
                event.contract_version,
                event_json,
                payload_hash,
                disposition.as_str(),
                rejection_reason,
                rejection_expected,
                rejection_actual,
                disposition.detail(),
                received_at_text,
            ],
        )
        .map_err(storage_err)?;
        let journal_seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(journal_seq), 0) FROM exit_event_journal",
                [],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        tx.commit().map_err(storage_err)?;
        Ok(ExitEventRecordOutcome {
            disposition,
            journal_seq,
        })
    }

    /// Applied exit events for one `signal_id` in sequence order.
    pub fn load_exit_events(&self, signal_id: &str) -> DomainResult<Vec<ExitEvent>> {
        let mut stmt = self
            .conn
            .prepare("SELECT event_json FROM exit_events WHERE signal_id = ?1 ORDER BY event_seq")
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![signal_id], |row| row.get::<_, String>(0))
            .map_err(storage_err)?;
        let mut events = Vec::new();
        for row in rows {
            let text = row.map_err(storage_err)?;
            events.push(
                serde_json::from_str(&text)
                    .map_err(|e| storage_err(format!("corrupt exit_events row: {e}")))?,
            );
        }
        Ok(events)
    }

    /// Journal entries for one `signal_id` in receipt order.
    pub fn load_exit_event_journal(
        &self,
        signal_id: &str,
    ) -> DomainResult<Vec<ExitEventJournalEntry>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT journal_seq, event_id, event_seq, contract_version, event_json,
                        payload_hash_sha256, disposition, rejection_reason, rejection_expected,
                        rejection_actual, detail, received_at
                 FROM exit_event_journal WHERE signal_id = ?1 ORDER BY journal_seq",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![signal_id], |row| {
                Ok(JournalRow {
                    journal_seq: row.get(0)?,
                    event_id: row.get(1)?,
                    event_seq: row.get(2)?,
                    contract_version: row.get(3)?,
                    event_json: row.get(4)?,
                    payload_hash_sha256: row.get(5)?,
                    disposition: row.get(6)?,
                    rejection_reason: row.get(7)?,
                    rejection_expected: row.get(8)?,
                    rejection_actual: row.get(9)?,
                    detail: row.get(10)?,
                    received_at: row.get(11)?,
                })
            })
            .map_err(storage_err)?;
        let mut entries = Vec::new();
        for row in rows {
            let row = row.map_err(storage_err)?;
            let disposition = parse_disposition(&row)?;
            entries.push(ExitEventJournalEntry {
                journal_seq: row.journal_seq,
                signal_id: signal_id.to_string(),
                event_id: row.event_id,
                event_seq: row.event_seq as u64,
                contract_version: row.contract_version,
                event_json: row.event_json,
                payload_hash_sha256: row.payload_hash_sha256,
                disposition,
                detail: row.detail,
                received_at: utc_from_text(&row.received_at).map_err(storage_err)?,
            });
        }
        Ok(entries)
    }
}

#[derive(Debug)]
struct JournalRow {
    journal_seq: i64,
    event_id: String,
    event_seq: i64,
    contract_version: String,
    event_json: String,
    payload_hash_sha256: String,
    disposition: String,
    rejection_reason: Option<String>,
    rejection_expected: Option<i64>,
    rejection_actual: Option<i64>,
    detail: String,
    received_at: String,
}

fn parse_disposition(row: &JournalRow) -> DomainResult<ExitEventDisposition> {
    let bad = |message: String| storage_err(format!("corrupt exit_event_journal: {message}"));
    let rejection = match row.rejection_reason.as_deref() {
        None => None,
        Some("expired") => Some(ExitEventRejection::Expired),
        Some("out_of_sequence") => match (row.rejection_expected, row.rejection_actual) {
            (Some(expected), Some(actual)) => Some(ExitEventRejection::OutOfSequence {
                expected: expected as u64,
                actual: actual as u64,
            }),
            _ => {
                return Err(bad(
                    "out_of_sequence row without expected/actual".to_string()
                ))
            }
        },
        Some("sequence_conflict") => Some(ExitEventRejection::SequenceConflict),
        Some("unknown_signal") => Some(ExitEventRejection::UnknownSignal),
        Some("not_yet_valid") => Some(ExitEventRejection::NotYetValid),
        Some("no_position") => Some(ExitEventRejection::NoPosition),
        Some("event_id_conflict") => Some(ExitEventRejection::EventIdConflict),
        Some(other) => return Err(bad(format!("rejection_reason '{other}'"))),
    };
    Ok(match row.disposition.as_str() {
        "applied" => ExitEventDisposition::Applied,
        "ignored_duplicate" => ExitEventDisposition::IgnoredDuplicate,
        "not_applicable_position_closed" => ExitEventDisposition::NotApplicablePositionClosed,
        "rejected" => ExitEventDisposition::Rejected(
            rejection.ok_or_else(|| bad("rejected row without rejection_reason".to_string()))?,
        ),
        other => return Err(bad(format!("disposition '{other}'"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_600_000_000 + secs, 0).unwrap()
    }

    fn temp_path(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "aiges-exit-events-{label}-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn cleanup(path: &std::path::Path) {
        let _ = std::fs::remove_file(path);
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_os_string();
            sidecar.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(sidecar));
        }
    }

    fn insert_signal(conn: &Connection, signal_id: &str) {
        conn.execute(
            "INSERT INTO evaluated_research_records
             (signal_id, decision_date, listing_id, symbol, venue_segment, engine_version, pattern_id,
              pattern_version, profile_version, research_decision, risk_decision,
              event_decision, eligible_for_saksi_primary, counterfactual_eligible,
              planned_risk_idr, stressed_risk_idr, allocated_capital_idr,
              net_tp_idr, net_rr, payload_json)
             VALUES (?1, '2021-01-18', 'bei:IDX:BBCA:MB', 'BBCA', 'main_board', 'engine',
                     'pattern', '1', 'profile', 'SIGNAL_CANDIDATE', 'ALLOW',
                     'CLEAR', 1, 0, 1, 1, 1, 1, 1, '{}')",
            params![signal_id],
        )
        .unwrap();
    }

    fn store_with_open_signal() -> SqliteMarketStore {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        insert_signal(&store.conn, "signal-1");
        store
    }

    /// Valid event for `signal-1`, valid from ts(0) until ts(1_000).
    fn event(seq: u64) -> ExitEvent {
        ExitEvent::new(
            format!("event-{seq}"),
            "signal-1",
            seq,
            ts(0),
            ts(1_000),
            "strategy reversal on close",
        )
    }

    fn dispositions(store: &SqliteMarketStore) -> Vec<ExitEventDisposition> {
        store
            .load_exit_event_journal("signal-1")
            .unwrap()
            .into_iter()
            .map(|entry| entry.disposition)
            .collect()
    }

    #[test]
    fn applied_events_are_recorded_unmodified_in_sequence() {
        let mut store = store_with_open_signal();
        for seq in [1, 2] {
            let outcome = store.record_exit_event(&event(seq), ts(10)).unwrap();
            assert_eq!(outcome.disposition, ExitEventDisposition::Applied);
        }
        assert_eq!(
            store.load_exit_events("signal-1").unwrap(),
            vec![event(1), event(2)]
        );
        assert_eq!(
            store.exit_event_sequence_state("signal-1").unwrap(),
            ExitEventSequenceState {
                last_applied_seq: Some(2),
                position: PositionState::Open,
            }
        );
        let journal = store.load_exit_event_journal("signal-1").unwrap();
        assert_eq!(journal.len(), 2);
        for (entry, event) in journal.iter().zip([event(1), event(2)]) {
            // The event is stored exactly as received and reloads equal.
            assert_eq!(entry.event_json, serde_json::to_string(&event).unwrap());
            assert_eq!(
                entry.payload_hash_sha256,
                event.payload_hash_sha256().unwrap()
            );
            assert_eq!(entry.received_at, ts(10));
            assert_eq!(entry.contract_version, EXIT_EVENT_CONTRACT_VERSION_FOR_TEST);
        }
        assert_eq!(
            dispositions(&store),
            vec![ExitEventDisposition::Applied, ExitEventDisposition::Applied]
        );
    }

    #[test]
    fn same_event_recorded_twice_is_ignored_recorded_and_not_doubled_across_restart() {
        let path = temp_path("duplicate");
        let first = event(1);

        // First delivery: applied.
        {
            let mut store = SqliteMarketStore::open(&path).unwrap();
            insert_signal(&store.conn, "signal-1");
            assert_eq!(
                store.record_exit_event(&first, ts(10)).unwrap().disposition,
                ExitEventDisposition::Applied
            );
            // Same event again in the same process: ignored and recorded.
            let again = store.record_exit_event(&first, ts(20)).unwrap();
            assert_eq!(again.disposition, ExitEventDisposition::IgnoredDuplicate);
            assert_eq!(
                store.load_exit_events("signal-1").unwrap(),
                vec![first.clone()]
            );
            assert_eq!(
                dispositions(&store),
                vec![
                    ExitEventDisposition::Applied,
                    ExitEventDisposition::IgnoredDuplicate
                ]
            );
        }
        // Restart: the identical delivery is still a duplicate; nothing is doubled.
        {
            let mut store = SqliteMarketStore::open(&path).unwrap();
            let replay = store.record_exit_event(&first, ts(30)).unwrap();
            assert_eq!(replay.disposition, ExitEventDisposition::IgnoredDuplicate);
            assert_eq!(
                store.load_exit_events("signal-1").unwrap(),
                vec![first.clone()]
            );
            let journal = store.load_exit_event_journal("signal-1").unwrap();
            assert_eq!(journal.len(), 3);
            assert_eq!(journal[1].journal_seq + 1, journal[2].journal_seq);
            // The sequence state is derived from the database, so the next event continues.
            assert_eq!(
                store
                    .record_exit_event(&event(2), ts(31))
                    .unwrap()
                    .disposition,
                ExitEventDisposition::Applied
            );
        }
        cleanup(&path);
    }

    #[test]
    fn out_of_sequence_is_rejected_and_recorded_then_the_correct_seq_applies() {
        let mut store = store_with_open_signal();
        let outcome = store.record_exit_event(&event(3), ts(10)).unwrap();
        assert_eq!(
            outcome.disposition,
            ExitEventDisposition::Rejected(ExitEventRejection::OutOfSequence {
                expected: 1,
                actual: 3
            })
        );
        assert!(store.load_exit_events("signal-1").unwrap().is_empty());

        assert_eq!(
            store
                .record_exit_event(&event(1), ts(11))
                .unwrap()
                .disposition,
            ExitEventDisposition::Applied
        );
        // Re-delivery of the applied event is a duplicate, not out of sequence.
        let lower = store.record_exit_event(&event(1), ts(12)).unwrap();
        assert_eq!(lower.disposition, ExitEventDisposition::IgnoredDuplicate);
        // A different event trying to reuse the applied seq is a sequence conflict.
        let mut other_first = event(1);
        other_first.event_id = "event-1-reissued".to_string();
        assert_eq!(
            store
                .record_exit_event(&other_first, ts(13))
                .unwrap()
                .disposition,
            ExitEventDisposition::Rejected(ExitEventRejection::SequenceConflict)
        );

        let journal = store.load_exit_event_journal("signal-1").unwrap();
        assert_eq!(
            journal
                .iter()
                .map(|e| e.disposition.clone())
                .collect::<Vec<_>>(),
            vec![
                ExitEventDisposition::Rejected(ExitEventRejection::OutOfSequence {
                    expected: 1,
                    actual: 3
                }),
                ExitEventDisposition::Applied,
                ExitEventDisposition::IgnoredDuplicate,
                ExitEventDisposition::Rejected(ExitEventRejection::SequenceConflict),
            ]
        );
        assert!(journal[0].detail.contains("expected 1"));
        assert_eq!(store.load_exit_events("signal-1").unwrap(), vec![event(1)]);
    }

    #[test]
    fn closed_position_is_recorded_as_not_applicable() {
        let mut store = store_with_open_signal();
        // A final SAKSI ledger row for the signal marks the position as closed.
        store
            .conn
            .execute(
                "INSERT INTO saksi_runs (run_id, simulator_version, engine_version, rules_version,
                    cost_model_version, data_origin_class, golden_replay_digest_sha256,
                    manifest_json, report_json)
                 VALUES ('run-1', 'sim', 'engine', 'rules', 'cost', 'synthetic_fixture',
                         'digest', '{}', '{}')",
                [],
            )
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO saksi_evidence_ledger
                 (run_id, signal_id, cohort, lifecycle_final, listing_id, symbol, venue_segment,
                  decision_date, outcome, is_ambiguous, exposure_retained_while_suspended, lots, shares,
                  gross_pnl_idr, total_cost_idr, net_pnl_idr, planned_risk_idr,
                  actual_simulated_risk_idr, bars_held, pre_signal_json, payload_json)
                 VALUES ('run-1', 'signal-1', 'primary_portfolio_constrained', 'closed_tp',
                         'bei:IDX:BBCA:MB', 'BBCA', 'main_board', '2021-01-18', 'tp_hit', 0, 0,
                         1, 100, 1, 0, 1, 1, 1, 5, '{}', '{}')",
                [],
            )
            .unwrap();
        assert_eq!(
            store
                .exit_event_sequence_state("signal-1")
                .unwrap()
                .position,
            PositionState::Closed
        );
        let outcome = store.record_exit_event(&event(1), ts(10)).unwrap();
        assert_eq!(
            outcome.disposition,
            ExitEventDisposition::NotApplicablePositionClosed
        );
        assert!(store.load_exit_events("signal-1").unwrap().is_empty());
        assert_eq!(
            dispositions(&store),
            vec![ExitEventDisposition::NotApplicablePositionClosed]
        );
    }

    #[test]
    fn expired_event_is_rejected_and_recorded() {
        let mut store = store_with_open_signal();
        let outcome = store.record_exit_event(&event(1), ts(1_001)).unwrap();
        assert_eq!(
            outcome.disposition,
            ExitEventDisposition::Rejected(ExitEventRejection::Expired)
        );
        assert!(store.load_exit_events("signal-1").unwrap().is_empty());
        assert_eq!(
            dispositions(&store),
            vec![ExitEventDisposition::Rejected(ExitEventRejection::Expired)]
        );
        // Exactly at valid_until it is still valid; a later event in sequence then applies.
        assert_eq!(
            store
                .record_exit_event(&event(1), ts(1_000))
                .unwrap()
                .disposition,
            ExitEventDisposition::Applied
        );
    }

    #[test]
    fn unknown_signal_is_rejected_and_recorded_without_touching_other_signals() {
        let mut store = store_with_open_signal();
        let mut unknown = event(1);
        unknown.signal_id = "signal-unknown".to_string();
        let outcome = store.record_exit_event(&unknown, ts(10)).unwrap();
        assert_eq!(
            outcome.disposition,
            ExitEventDisposition::Rejected(ExitEventRejection::UnknownSignal)
        );
        assert!(
            store
                .load_exit_event_journal("signal-unknown")
                .unwrap()
                .len()
                == 1
        );
        assert!(store.load_exit_events("signal-1").unwrap().is_empty());
    }

    #[test]
    fn malformed_event_is_an_error_and_nothing_is_recorded() {
        let mut store = store_with_open_signal();
        let mut bad = event(0);
        bad.seq = 0;
        let err = store.record_exit_event(&bad, ts(10)).unwrap_err();
        assert!(matches!(err, DomainError::ValidationError(_)));
        let mut unsupported = event(1);
        unsupported.contract_version = "exit-event-v0".to_string();
        assert!(store.record_exit_event(&unsupported, ts(10)).is_err());
        assert!(store
            .load_exit_event_journal("signal-1")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn database_refuses_update_or_delete_on_exit_event_tables() {
        let mut store = store_with_open_signal();
        store.record_exit_event(&event(1), ts(10)).unwrap();
        for sql in [
            "UPDATE exit_events SET reason = 'tampered' WHERE signal_id = 'signal-1'",
            "DELETE FROM exit_events WHERE signal_id = 'signal-1'",
            "UPDATE exit_event_journal SET disposition = 'applied'",
            "DELETE FROM exit_event_journal",
        ] {
            let err = store.conn.execute(sql, []).unwrap_err();
            assert!(
                err.to_string().contains("append-only"),
                "{sql} must be refused, got {err}"
            );
        }
        assert_eq!(store.load_exit_events("signal-1").unwrap(), vec![event(1)]);
    }

    #[test]
    fn sequences_are_independent_per_signal() {
        let mut store = store_with_open_signal();
        insert_signal(&store.conn, "signal-2");
        let mut for_two = event(1);
        for_two.signal_id = "signal-2".to_string();
        for_two.event_id = "event-s2-1".to_string();
        assert_eq!(
            store
                .record_exit_event(&event(1), ts(10))
                .unwrap()
                .disposition,
            ExitEventDisposition::Applied
        );
        assert_eq!(
            store
                .record_exit_event(&for_two, ts(10))
                .unwrap()
                .disposition,
            ExitEventDisposition::Applied
        );
        assert_eq!(store.load_exit_events("signal-1").unwrap().len(), 1);
        assert_eq!(store.load_exit_events("signal-2").unwrap().len(), 1);
        assert_eq!(store.load_exit_event_journal("signal-1").unwrap().len(), 1);
        assert_eq!(store.load_exit_event_journal("signal-2").unwrap().len(), 1);
    }

    const EXIT_EVENT_CONTRACT_VERSION_FOR_TEST: &str = aiges_domain::EXIT_EVENT_CONTRACT_VERSION;

    /// AUD-P0-RESEARCH-09: valid from `issued_at` (included), never before it.
    #[test]
    fn event_before_issued_at_is_rejected_and_recorded() {
        let mut store = store_with_open_signal();
        let early = ts(0) - chrono::Duration::microseconds(1);
        let expected = ExitEventDisposition::Rejected(ExitEventRejection::NotYetValid);
        let outcome = store.record_exit_event(&event(1), early).unwrap();
        assert_eq!(outcome.disposition, expected);
        assert!(store.load_exit_events("signal-1").unwrap().is_empty());
        let at_issue = store.record_exit_event(&event(1), ts(0)).unwrap();
        assert_eq!(at_issue.disposition, ExitEventDisposition::Applied);
        assert_eq!(
            dispositions(&store),
            vec![expected, ExitEventDisposition::Applied]
        );
    }

    fn insert_ledger_row(store: &SqliteMarketStore, cohort: &str, outcome: SaksiOutcome) {
        store
            .conn
            .execute_batch(&format!(
                "INSERT INTO saksi_runs (run_id, simulator_version, engine_version,
                    rules_version, cost_model_version, data_origin_class,
                    golden_replay_digest_sha256, manifest_json, report_json)
                 SELECT 'run-1', 's', 'e', 'r', 'c', 'synthetic_fixture', 'd', '{{}}', '{{}}'
                 WHERE NOT EXISTS (
                     SELECT 1 FROM saksi_runs WHERE run_id = 'run-1'
                 );
                 INSERT INTO saksi_evidence_ledger
                 (run_id, signal_id, cohort, lifecycle_final, listing_id, symbol, venue_segment,
                  decision_date, outcome, is_ambiguous, exposure_retained_while_suspended, lots,
                  shares, gross_pnl_idr, total_cost_idr, net_pnl_idr, planned_risk_idr,
                  actual_simulated_risk_idr, bars_held, pre_signal_json, payload_json)
                 VALUES ('run-1', 'signal-1', '{cohort}', 'x', 'bei:IDX:BBCA:MB', 'BBCA', 'MB',
                         '2021-01-18', '{}', 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, '{{}}', '{{}}')",
                outcome.as_str()
            ))
            .unwrap();
    }

    /// AUD-P0-RESEARCH-10: an exit event needs a signal that can have, or had, a position.
    #[test]
    fn signal_without_a_position_rejects_the_event_and_records_it() {
        let no_position = ExitEventDisposition::Rejected(ExitEventRejection::NoPosition);
        let mut store = store_with_open_signal();
        store
            .conn
            .execute_batch(
                "INSERT INTO evaluated_research_records
                 SELECT 'signal-abstain', decision_date, listing_id, symbol, isin, venue_segment,
                        engine_version, pattern_id, pattern_version, profile_version,
                        'ABSTAIN_NO_SETUP', risk_decision, event_decision, 0, 0, planned_risk_idr,
                        stressed_risk_idr, allocated_capital_idr, net_tp_idr, net_rr, payload_json
                 FROM evaluated_research_records WHERE signal_id = 'signal-1'",
            )
            .unwrap();
        let mut abstain = event(1);
        abstain.signal_id = "signal-abstain".to_string();
        abstain.event_id = "event-abstain".to_string();
        let outcome = store.record_exit_event(&abstain, ts(10)).unwrap();
        assert_eq!(outcome.disposition, no_position);
        let journal = store.load_exit_event_journal("signal-abstain").unwrap();
        assert_eq!(journal.len(), 1);
        assert_eq!(journal[0].disposition, no_position);

        // A candidate whose order expired unfilled, or was skipped, never had a position.
        insert_ledger_row(&store, "a", SaksiOutcome::UnfilledExpired);
        insert_ledger_row(&store, "b", SaksiOutcome::SkippedPortfolioTier2Limit);
        let outcome = store.record_exit_event(&event(1), ts(10)).unwrap();
        assert_eq!(outcome.disposition, no_position);
        // Data that ended while the position was open does not close it.
        let state = |s: &SqliteMarketStore| s.exit_event_sequence_state("signal-1").unwrap();
        insert_ledger_row(&store, "c", SaksiOutcome::OpenAtDataEnd);
        assert_eq!(state(&store).position, PositionState::Open);
        insert_ledger_row(&store, "d", SaksiOutcome::StopLossHit);
        assert_eq!(state(&store).position, PositionState::Closed);
        assert!(store.load_exit_events("signal-1").unwrap().is_empty());
    }

    /// AUD-P0-RESEARCH-11 / STORAGE-16: a reused `event_id` is a recorded rejection.
    #[test]
    fn reused_event_id_is_rejected_and_recorded_for_other_seq_and_other_signal() {
        let mut store = store_with_open_signal();
        insert_signal(&store.conn, "signal-2");
        let conflict = ExitEventDisposition::Rejected(ExitEventRejection::EventIdConflict);
        store.record_exit_event(&event(1), ts(10)).unwrap();
        let mut other_seq = event(2);
        other_seq.event_id = "event-1".to_string();
        let outcome = store.record_exit_event(&other_seq, ts(20)).unwrap();
        assert_eq!(outcome.disposition, conflict);
        assert_eq!(
            dispositions(&store),
            vec![ExitEventDisposition::Applied, conflict.clone()]
        );
        let mut other_signal = event(1);
        other_signal.signal_id = "signal-2".to_string();
        let outcome = store.record_exit_event(&other_signal, ts(20)).unwrap();
        assert_eq!(outcome.disposition, conflict);
        assert_eq!(store.load_exit_event_journal("signal-2").unwrap().len(), 1);
        assert!(store.load_exit_events("signal-2").unwrap().is_empty());
        // The original event is still only a duplicate, and the next seq still applies.
        let again = store.record_exit_event(&event(1), ts(30)).unwrap();
        assert_eq!(again.disposition, ExitEventDisposition::IgnoredDuplicate);
        let next = store.record_exit_event(&event(2), ts(30)).unwrap();
        assert_eq!(next.disposition, ExitEventDisposition::Applied);
    }
}
