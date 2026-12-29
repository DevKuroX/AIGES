-- Migration 0018: order execution persistence (`P21-02`, `P2-E1`, `FR-BOT-13`,
-- `FR-BOT-22`, `FR-BOT-29`, `FR-RISK-14`, `FR-RISK-21`).
--
-- Purely additive migration introducing 4 append-only tables (`0001`–`0017` untouched):
--   1. order_submissions       (one durable pre-send record + idempotency key per order/token)
--   2. order_broker_updates    (accepted operation_id, poll statuses, snapshot & SL alarms)
--   3. position_close_requests (immutable close requests; allowed while kill switch is active)
--   4. position_close_events   (lifecycle events for close requests)
--
-- Every table enforces append-only via BEFORE UPDATE, BEFORE DELETE, and BEFORE INSERT
-- (anti-REPLACE without recursive_triggers, including implicit rowid checks on non-INTEGER-PK tables).

-- ---------------------------------------------------------------------------
-- 1. order_submissions (committed BEFORE any broker mutation request)
-- ---------------------------------------------------------------------------
CREATE TABLE order_submissions (
    order_id                   TEXT PRIMARY KEY CHECK (length(trim(order_id)) > 0),
    account_id                 TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    token_id                   TEXT NOT NULL UNIQUE CHECK (length(trim(token_id)) > 0),
    idempotency_key            TEXT NOT NULL UNIQUE CHECK (length(idempotency_key) BETWEEN 5 AND 128),
    baseline_position_ids_json TEXT NOT NULL DEFAULT '[]' CHECK (length(trim(baseline_position_ids_json)) >= 2),
    submitted_at               TEXT NOT NULL CHECK (length(trim(submitted_at)) > 0),
    FOREIGN KEY (order_id) REFERENCES order_requests(order_id),
    FOREIGN KEY (token_id) REFERENCES authorization_tokens(token_id)
);

CREATE INDEX idx_order_submissions_account_time
    ON order_submissions (account_id, submitted_at DESC);

CREATE TRIGGER trg_order_submissions_no_update
BEFORE UPDATE ON order_submissions
BEGIN
    SELECT RAISE(ABORT, 'order_submissions is append-only');
END;

CREATE TRIGGER trg_order_submissions_no_delete
BEFORE DELETE ON order_submissions
BEGIN
    SELECT RAISE(ABORT, 'order_submissions is append-only');
END;

CREATE TRIGGER trg_order_submissions_no_replace
BEFORE INSERT ON order_submissions
WHEN EXISTS (SELECT 1 FROM order_submissions WHERE order_id = NEW.order_id)
  OR EXISTS (SELECT 1 FROM order_submissions WHERE token_id = NEW.token_id)
  OR EXISTS (SELECT 1 FROM order_submissions WHERE idempotency_key = NEW.idempotency_key)
  OR EXISTS (SELECT 1 FROM order_submissions WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'order_submissions is append-only');
END;

-- ---------------------------------------------------------------------------
-- 2. order_broker_updates (operation_id, poll status, snapshot, SL alarms)
-- ---------------------------------------------------------------------------
CREATE TABLE order_broker_updates (
    update_seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id           TEXT NOT NULL REFERENCES order_requests(order_id),
    update_kind        TEXT NOT NULL CHECK (update_kind IN (
                           'OPERATION_ACCEPTED',
                           'OPERATION_STATUS',
                           'SNAPSHOT_VERIFIED',
                           'PROTECTION_ALARM',
                           'RECONCILE_NOTE'
                       )),
    operation_id       TEXT,
    client_request_id  TEXT,
    broker_position_id TEXT,
    broker_order_id    TEXT,
    protection_status  TEXT NOT NULL CHECK (protection_status IN (
                           'PROTECTED',
                           'UNPROTECTED',
                           'UNKNOWN',
                           'NOT_APPLICABLE'
                       )),
    alarm_code            TEXT,
    kill_switch_event_seq INTEGER REFERENCES kill_switch_events(event_seq),
    detail                TEXT NOT NULL,
    recorded_at           TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_order_broker_updates_order_seq
    ON order_broker_updates (order_id, update_seq DESC);

CREATE INDEX idx_order_broker_updates_position_id
    ON order_broker_updates (broker_position_id)
    WHERE broker_position_id IS NOT NULL;

CREATE TRIGGER trg_order_broker_updates_no_update
BEFORE UPDATE ON order_broker_updates
BEGIN
    SELECT RAISE(ABORT, 'order_broker_updates is append-only');
END;

CREATE TRIGGER trg_order_broker_updates_no_delete
BEFORE DELETE ON order_broker_updates
BEGIN
    SELECT RAISE(ABORT, 'order_broker_updates is append-only');
END;

CREATE TRIGGER trg_order_broker_updates_no_replace
BEFORE INSERT ON order_broker_updates
WHEN NEW.update_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM order_broker_updates WHERE update_seq = NEW.update_seq)
BEGIN
    SELECT RAISE(ABORT, 'order_broker_updates is append-only');
END;

-- ---------------------------------------------------------------------------
-- 3. position_close_requests (FR-BOT-29 c: allowed while kill switch active)
-- ---------------------------------------------------------------------------
CREATE TABLE position_close_requests (
    close_id                 TEXT PRIMARY KEY CHECK (length(trim(close_id)) > 0),
    account_id               TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    broker_position_id       TEXT NOT NULL CHECK (length(trim(broker_position_id)) > 0),
    requested_volume         TEXT,
    baseline_position_volume TEXT NOT NULL CHECK (length(trim(baseline_position_volume)) > 0),
    idempotency_key          TEXT NOT NULL UNIQUE CHECK (length(idempotency_key) BETWEEN 5 AND 128),
    actor                    TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    created_at               TEXT NOT NULL CHECK (length(trim(created_at)) > 0)
);

CREATE INDEX idx_position_close_requests_account_time
    ON position_close_requests (account_id, created_at DESC);

CREATE TRIGGER trg_position_close_requests_no_update
BEFORE UPDATE ON position_close_requests
BEGIN
    SELECT RAISE(ABORT, 'position_close_requests is append-only');
END;

CREATE TRIGGER trg_position_close_requests_no_delete
BEFORE DELETE ON position_close_requests
BEGIN
    SELECT RAISE(ABORT, 'position_close_requests is append-only');
END;

CREATE TRIGGER trg_position_close_requests_no_replace
BEFORE INSERT ON position_close_requests
WHEN EXISTS (SELECT 1 FROM position_close_requests WHERE close_id = NEW.close_id)
  OR EXISTS (SELECT 1 FROM position_close_requests WHERE idempotency_key = NEW.idempotency_key)
  OR EXISTS (SELECT 1 FROM position_close_requests WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'position_close_requests is append-only');
END;

-- ---------------------------------------------------------------------------
-- 4. position_close_events (lifecycle events for close requests)
-- ---------------------------------------------------------------------------
CREATE TABLE position_close_events (
    event_seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    close_id      TEXT NOT NULL REFERENCES position_close_requests(close_id),
    from_state    TEXT CHECK (from_state IS NULL OR from_state IN ('SUBMITTED', 'ACKNOWLEDGED', 'CLOSED', 'REJECTED', 'UNKNOWN')),
    to_state      TEXT NOT NULL CHECK (to_state IN ('SUBMITTED', 'ACKNOWLEDGED', 'CLOSED', 'REJECTED', 'UNKNOWN')),
    event_kind    TEXT NOT NULL CHECK (event_kind IN ('CREATED', 'TRANSITION', 'RECONCILIATION')),
    operation_id  TEXT,
    reason_code   TEXT NOT NULL CHECK (length(trim(reason_code)) > 0),
    reason_detail TEXT NOT NULL,
    actor         TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at   TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_position_close_events_close_seq
    ON position_close_events (close_id, event_seq DESC);

CREATE TRIGGER trg_position_close_events_no_update
BEFORE UPDATE ON position_close_events
BEGIN
    SELECT RAISE(ABORT, 'position_close_events is append-only');
END;

CREATE TRIGGER trg_position_close_events_no_delete
BEFORE DELETE ON position_close_events
BEGIN
    SELECT RAISE(ABORT, 'position_close_events is append-only');
END;

CREATE TRIGGER trg_position_close_events_no_replace
BEFORE INSERT ON position_close_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM position_close_events WHERE event_seq = NEW.event_seq)
BEGIN
    SELECT RAISE(ABORT, 'position_close_events is append-only');
END;
