-- P21-04-FIX (A2, A4):
-- 1. Append-only stop-loss change log per broker position. Reconciliation reads the
--    latest CONFIRMED row; uncertain outcomes are resolved from the broker snapshot.
-- 2. Append-only evidence of the original (raw) risk assessment hashes for each order,
--    alongside the display-based hashes the user confirmed.

CREATE TABLE position_stop_loss_changes (
    change_seq           INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id           TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    broker_position_id   TEXT NOT NULL CHECK (length(trim(broker_position_id)) > 0),
    client_request_key   TEXT NOT NULL CHECK (length(trim(client_request_key)) > 0),
    sl_order_id          TEXT NOT NULL CHECK (length(trim(sl_order_id)) > 0),
    requested_stop_loss  TEXT NOT NULL CHECK (length(trim(requested_stop_loss)) > 0),
    previous_stop_loss   TEXT NOT NULL CHECK (length(trim(previous_stop_loss)) > 0),
    state                TEXT NOT NULL CHECK (state IN ('REQUESTED', 'CONFIRMED', 'REJECTED', 'UNCERTAIN')),
    operation_id         TEXT,
    reason_code          TEXT NOT NULL CHECK (length(trim(reason_code)) > 0),
    reason_detail        TEXT NOT NULL,
    actor                TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at          TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_position_sl_changes_key
    ON position_stop_loss_changes (account_id, client_request_key, change_seq);

CREATE INDEX idx_position_sl_changes_pos
    ON position_stop_loss_changes (account_id, broker_position_id, change_seq DESC);

CREATE UNIQUE INDEX idx_position_sl_changes_one_request
    ON position_stop_loss_changes (account_id, client_request_key)
    WHERE state = 'REQUESTED';

CREATE TRIGGER trg_position_sl_changes_no_update
BEFORE UPDATE ON position_stop_loss_changes
BEGIN
    SELECT RAISE(ABORT, 'position_stop_loss_changes is append-only');
END;

CREATE TRIGGER trg_position_sl_changes_no_delete
BEFORE DELETE ON position_stop_loss_changes
BEGIN
    SELECT RAISE(ABORT, 'position_stop_loss_changes is append-only');
END;

CREATE TRIGGER trg_position_sl_changes_no_replace
BEFORE INSERT ON position_stop_loss_changes
WHEN (NEW.change_seq IS NOT NULL
      AND EXISTS (
          SELECT 1 FROM position_stop_loss_changes WHERE change_seq = NEW.change_seq
      ))
  OR EXISTS (
      SELECT 1 FROM position_stop_loss_changes WHERE rowid = NEW.rowid
  )
  OR (NEW.state = 'REQUESTED'
      AND EXISTS (
          SELECT 1 FROM position_stop_loss_changes
          WHERE account_id = NEW.account_id
            AND client_request_key = NEW.client_request_key
            AND state = 'REQUESTED'
      ))
BEGIN
    SELECT RAISE(ABORT, 'position_stop_loss_changes is append-only');
END;

CREATE TABLE order_assessment_evidence (
    order_id                         TEXT PRIMARY KEY REFERENCES order_requests(order_id),
    assessment_verdict_hash_sha256  TEXT NOT NULL CHECK (length(assessment_verdict_hash_sha256) = 64),
    assessment_warnings_hash_sha256 TEXT NOT NULL CHECK (length(assessment_warnings_hash_sha256) = 64),
    display_verdict_hash_sha256     TEXT NOT NULL CHECK (length(display_verdict_hash_sha256) = 64),
    display_warnings_hash_sha256    TEXT NOT NULL CHECK (length(display_warnings_hash_sha256) = 64),
    recorded_at                     TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE TRIGGER trg_order_assessment_evidence_no_update
BEFORE UPDATE ON order_assessment_evidence
BEGIN
    SELECT RAISE(ABORT, 'order_assessment_evidence is append-only');
END;

CREATE TRIGGER trg_order_assessment_evidence_no_delete
BEFORE DELETE ON order_assessment_evidence
BEGIN
    SELECT RAISE(ABORT, 'order_assessment_evidence is append-only');
END;

CREATE TRIGGER trg_order_assessment_evidence_no_replace
BEFORE INSERT ON order_assessment_evidence
WHEN EXISTS (
    SELECT 1 FROM order_assessment_evidence WHERE order_id = NEW.order_id
)
OR EXISTS (
    SELECT 1 FROM order_assessment_evidence WHERE rowid = NEW.rowid
)
BEGIN
    SELECT RAISE(ABORT, 'order_assessment_evidence is append-only');
END;
