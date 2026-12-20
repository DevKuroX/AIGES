-- 0007 strategy exit-event contract (FR-RESEARCH-22, SAKSI-C11, ROADMAP B-10)
-- exit_events: one row per APPLIED event; the (signal_id, event_seq) key makes a duplicate
--   delivery impossible to apply twice and keeps the per-signal sequence contiguous.
-- exit_event_journal: one row per RECEIVED event with its disposition, including ignored,
--   not-applicable and rejected deliveries, so every decision is auditable.
-- Both tables are append-only. No strategy logic, price, or order lives here.

CREATE TABLE exit_events (
    signal_id           TEXT NOT NULL,
    event_seq           INTEGER NOT NULL,
    event_id            TEXT NOT NULL UNIQUE,
    contract_version    TEXT NOT NULL,
    issued_at           TEXT NOT NULL,
    valid_until         TEXT NOT NULL,
    reason              TEXT NOT NULL,
    event_json          TEXT NOT NULL,
    payload_hash_sha256 TEXT NOT NULL,
    received_at         TEXT NOT NULL,
    PRIMARY KEY (signal_id, event_seq),
    FOREIGN KEY (signal_id) REFERENCES evaluated_research_records(signal_id)
);

CREATE TABLE exit_event_journal (
    journal_seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    signal_id           TEXT NOT NULL,
    event_id            TEXT NOT NULL,
    event_seq           INTEGER NOT NULL,
    contract_version    TEXT NOT NULL,
    event_json          TEXT NOT NULL,
    payload_hash_sha256 TEXT NOT NULL,
    disposition         TEXT NOT NULL CHECK (disposition IN (
                            'applied',
                            'ignored_duplicate',
                            'not_applicable_position_closed',
                            'rejected')),
    rejection_reason    TEXT CHECK (rejection_reason IS NULL OR rejection_reason IN (
                            'expired',
                            'out_of_sequence',
                            'sequence_conflict',
                            'unknown_signal')),
    rejection_expected  INTEGER,
    rejection_actual    INTEGER,
    detail              TEXT NOT NULL,
    received_at         TEXT NOT NULL,
    CHECK ((disposition = 'rejected') = (rejection_reason IS NOT NULL)),
    CHECK (rejection_reason <> 'out_of_sequence'
           OR (rejection_expected IS NOT NULL AND rejection_actual IS NOT NULL))
);

CREATE INDEX idx_exit_event_journal_signal
    ON exit_event_journal(signal_id, journal_seq);

CREATE TRIGGER trg_exit_events_no_update
BEFORE UPDATE ON exit_events
BEGIN
    SELECT RAISE(ABORT, 'exit_events is append-only');
END;

CREATE TRIGGER trg_exit_events_no_delete
BEFORE DELETE ON exit_events
BEGIN
    SELECT RAISE(ABORT, 'exit_events is append-only');
END;

CREATE TRIGGER trg_exit_event_journal_no_update
BEFORE UPDATE ON exit_event_journal
BEGIN
    SELECT RAISE(ABORT, 'exit_event_journal is append-only');
END;

CREATE TRIGGER trg_exit_event_journal_no_delete
BEFORE DELETE ON exit_event_journal
BEGIN
    SELECT RAISE(ABORT, 'exit_event_journal is append-only');
END;
