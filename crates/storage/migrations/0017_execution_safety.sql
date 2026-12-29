-- Migration 0017: execution safety tables (P15-01, P1-E5 partial,
-- FR-RISK-10, FR-RISK-11, FR-BOT-09, FR-BOT-29, ARCHITECTURE Bab 12.4).
--
-- Purely additive migration introducing 6 append-only tables:
--   1. kill_switch_events              (global & per-account persistent state transitions)
--   2. authorization_tokens            (issued single-use MANUAL authorization tokens)
--   3. authorization_token_consumptions (at most one committed consumption per token_id)
--   4. authorization_token_events      (audit trail: ISSUED/CONSUMED/REVOKED/ISSUE_REJECTED/CONSUME_REJECTED)
--   5. order_requests                  (immutable order request records)
--   6. order_events                    (ARCHITECTURE Bab 12.4 order lifecycle events)
--
-- No existing table is modified. Every table enforces append-only via BEFORE UPDATE,
-- BEFORE DELETE, and BEFORE INSERT (anti-REPLACE without recursive_triggers, including
-- implicit rowid checks on non-INTEGER-PRIMARY-KEY tables). Current state is always derived
-- from the latest row.

-- ---------------------------------------------------------------------------
-- 1. kill_switch_events
-- ---------------------------------------------------------------------------
CREATE TABLE kill_switch_events (
    event_seq      INTEGER PRIMARY KEY AUTOINCREMENT,
    scope_type     TEXT NOT NULL CHECK (scope_type IN ('global', 'account')),
    scope_key      TEXT NOT NULL CHECK (length(trim(scope_key)) > 0),
    state          TEXT NOT NULL CHECK (state IN ('active', 'inactive')),
    trigger_source TEXT NOT NULL CHECK (trigger_source IN ('manual', 'automatic')),
    reason_code    TEXT NOT NULL CHECK (length(trim(reason_code)) > 0),
    reason_detail  TEXT NOT NULL CHECK (length(trim(reason_detail)) > 0),
    actor          TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at    TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    CHECK (
        (scope_type = 'global' AND scope_key = 'global')
        OR (scope_type = 'account' AND scope_key != 'global')
    )
);

CREATE INDEX idx_kill_switch_events_scope_seq
    ON kill_switch_events (scope_type, scope_key, event_seq DESC);

CREATE TRIGGER trg_kill_switch_events_no_update
BEFORE UPDATE ON kill_switch_events
BEGIN
    SELECT RAISE(ABORT, 'kill_switch_events is append-only');
END;

CREATE TRIGGER trg_kill_switch_events_no_delete
BEFORE DELETE ON kill_switch_events
BEGIN
    SELECT RAISE(ABORT, 'kill_switch_events is append-only');
END;

CREATE TRIGGER trg_kill_switch_events_no_replace
BEFORE INSERT ON kill_switch_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM kill_switch_events WHERE event_seq = NEW.event_seq)
BEGIN
    SELECT RAISE(ABORT, 'kill_switch_events is append-only');
END;

-- ---------------------------------------------------------------------------
-- 2. authorization_tokens
-- ---------------------------------------------------------------------------
CREATE TABLE authorization_tokens (
    token_id             TEXT PRIMARY KEY CHECK (length(trim(token_id)) > 0),
    request_hash_sha256  TEXT NOT NULL CHECK (length(request_hash_sha256) = 64),
    account_id           TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    symbol               TEXT NOT NULL CHECK (length(trim(symbol)) > 0),
    direction            TEXT NOT NULL CHECK (direction IN ('long', 'short')),
    max_volume           TEXT NOT NULL CHECK (length(trim(max_volume)) > 0),
    worst_price          TEXT NOT NULL CHECK (length(trim(worst_price)) > 0),
    stop_loss            TEXT NOT NULL CHECK (length(trim(stop_loss)) > 0),
    origin               TEXT NOT NULL CHECK (origin = 'MANUAL'),
    verdict_hash_sha256  TEXT NOT NULL CHECK (length(verdict_hash_sha256) = 64),
    warnings_hash_sha256 TEXT NOT NULL CHECK (length(warnings_hash_sha256) = 64),
    actor                     TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    issued_at                 TEXT NOT NULL CHECK (length(trim(issued_at)) > 0),
    expires_at                TEXT NOT NULL CHECK (length(trim(expires_at)) > 0),
    issued_after_ks_event_seq INTEGER NOT NULL CHECK (issued_after_ks_event_seq >= 0)
);

CREATE INDEX idx_authorization_tokens_account_issued
    ON authorization_tokens (account_id, issued_at);

CREATE TRIGGER trg_authorization_tokens_no_update
BEFORE UPDATE ON authorization_tokens
BEGIN
    SELECT RAISE(ABORT, 'authorization_tokens is append-only');
END;

CREATE TRIGGER trg_authorization_tokens_no_delete
BEFORE DELETE ON authorization_tokens
BEGIN
    SELECT RAISE(ABORT, 'authorization_tokens is append-only');
END;

CREATE TRIGGER trg_authorization_tokens_no_replace
BEFORE INSERT ON authorization_tokens
WHEN EXISTS (SELECT 1 FROM authorization_tokens WHERE token_id = NEW.token_id)
  OR EXISTS (SELECT 1 FROM authorization_tokens WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'authorization_tokens is append-only');
END;

-- ---------------------------------------------------------------------------
-- 3. authorization_token_consumptions (single-use enforced by PRIMARY KEY)
-- ---------------------------------------------------------------------------
CREATE TABLE authorization_token_consumptions (
    token_id            TEXT PRIMARY KEY CHECK (length(trim(token_id)) > 0),
    consumption_id      TEXT NOT NULL UNIQUE CHECK (length(trim(consumption_id)) > 0),
    request_hash_sha256 TEXT NOT NULL CHECK (length(request_hash_sha256) = 64),
    account_id          TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    symbol              TEXT NOT NULL CHECK (length(trim(symbol)) > 0),
    direction           TEXT NOT NULL CHECK (direction IN ('long', 'short')),
    requested_volume    TEXT NOT NULL CHECK (length(trim(requested_volume)) > 0),
    requested_price     TEXT NOT NULL CHECK (length(trim(requested_price)) > 0),
    requested_stop_loss  TEXT NOT NULL CHECK (length(trim(requested_stop_loss)) > 0),
    verdict_hash_sha256  TEXT NOT NULL CHECK (length(verdict_hash_sha256) = 64),
    warnings_hash_sha256 TEXT NOT NULL CHECK (length(warnings_hash_sha256) = 64),
    actor                TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    consumed_at          TEXT NOT NULL CHECK (length(trim(consumed_at)) > 0),
    FOREIGN KEY (token_id) REFERENCES authorization_tokens(token_id)
);

CREATE TRIGGER trg_authorization_token_consumptions_no_update
BEFORE UPDATE ON authorization_token_consumptions
BEGIN
    SELECT RAISE(ABORT, 'authorization_token_consumptions is append-only');
END;

CREATE TRIGGER trg_authorization_token_consumptions_no_delete
BEFORE DELETE ON authorization_token_consumptions
BEGIN
    SELECT RAISE(ABORT, 'authorization_token_consumptions is append-only');
END;

CREATE TRIGGER trg_authorization_token_consumptions_no_replace
BEFORE INSERT ON authorization_token_consumptions
WHEN EXISTS (SELECT 1 FROM authorization_token_consumptions WHERE token_id = NEW.token_id)
  OR EXISTS (SELECT 1 FROM authorization_token_consumptions WHERE consumption_id = NEW.consumption_id)
  OR EXISTS (SELECT 1 FROM authorization_token_consumptions WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'authorization_token_consumptions is append-only');
END;

-- ---------------------------------------------------------------------------
-- 4. authorization_token_events (every issue/consume/revoke/rejection)
-- ---------------------------------------------------------------------------
CREATE TABLE authorization_token_events (
    event_seq             INTEGER PRIMARY KEY AUTOINCREMENT,
    token_id              TEXT,
    account_id            TEXT,
    event_kind            TEXT NOT NULL CHECK (event_kind IN (
                              'ISSUED',
                              'CONSUMED',
                              'REVOKED',
                              'ISSUE_REJECTED',
                              'CONSUME_REJECTED'
                          )),
    origin_attempted      TEXT NOT NULL CHECK (length(trim(origin_attempted)) > 0),
    reason_code           TEXT NOT NULL CHECK (length(trim(reason_code)) > 0),
    reason_detail         TEXT NOT NULL,
    kill_switch_event_seq INTEGER REFERENCES kill_switch_events(event_seq),
    actor                 TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at           TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_authorization_token_events_token_kind_seq
    ON authorization_token_events (token_id, event_kind, event_seq DESC);

CREATE TRIGGER trg_authorization_token_events_no_update
BEFORE UPDATE ON authorization_token_events
BEGIN
    SELECT RAISE(ABORT, 'authorization_token_events is append-only');
END;

CREATE TRIGGER trg_authorization_token_events_no_delete
BEFORE DELETE ON authorization_token_events
BEGIN
    SELECT RAISE(ABORT, 'authorization_token_events is append-only');
END;

CREATE TRIGGER trg_authorization_token_events_no_replace
BEFORE INSERT ON authorization_token_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM authorization_token_events WHERE event_seq = NEW.event_seq)
BEGIN
    SELECT RAISE(ABORT, 'authorization_token_events is append-only');
END;

-- ---------------------------------------------------------------------------
-- 5. order_requests (immutable intent records)
-- ---------------------------------------------------------------------------
CREATE TABLE order_requests (
    order_id             TEXT PRIMARY KEY CHECK (length(trim(order_id)) > 0),
    request_hash_sha256  TEXT NOT NULL CHECK (length(request_hash_sha256) = 64),
    account_id           TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    symbol               TEXT NOT NULL CHECK (length(trim(symbol)) > 0),
    direction            TEXT NOT NULL CHECK (direction IN ('long', 'short')),
    requested_volume     TEXT NOT NULL CHECK (length(trim(requested_volume)) > 0),
    worst_price          TEXT NOT NULL CHECK (length(trim(worst_price)) > 0),
    stop_loss            TEXT NOT NULL CHECK (length(trim(stop_loss)) > 0),
    origin               TEXT NOT NULL CHECK (origin = 'MANUAL'),
    verdict_hash_sha256  TEXT NOT NULL CHECK (length(verdict_hash_sha256) = 64),
    warnings_hash_sha256 TEXT NOT NULL CHECK (length(warnings_hash_sha256) = 64),
    actor                TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    created_at           TEXT NOT NULL CHECK (length(trim(created_at)) > 0)
);

CREATE INDEX idx_order_requests_account_created
    ON order_requests (account_id, created_at);

CREATE TRIGGER trg_order_requests_no_update
BEFORE UPDATE ON order_requests
BEGIN
    SELECT RAISE(ABORT, 'order_requests is append-only');
END;

CREATE TRIGGER trg_order_requests_no_delete
BEFORE DELETE ON order_requests
BEGIN
    SELECT RAISE(ABORT, 'order_requests is append-only');
END;

CREATE TRIGGER trg_order_requests_no_replace
BEFORE INSERT ON order_requests
WHEN EXISTS (SELECT 1 FROM order_requests WHERE order_id = NEW.order_id)
  OR EXISTS (SELECT 1 FROM order_requests WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'order_requests is append-only');
END;

-- ---------------------------------------------------------------------------
-- 6. order_events (ARCHITECTURE Bab 12.4 append-only lifecycle log)
-- ---------------------------------------------------------------------------
CREATE TABLE order_events (
    event_seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id      TEXT NOT NULL REFERENCES order_requests(order_id),
    from_state    TEXT CHECK (from_state IS NULL OR from_state IN (
                      'PROPOSED',
                      'AUTHORIZED',
                      'SUBMITTED',
                      'ACKNOWLEDGED',
                      'PARTIALLY_FILLED',
                      'FILLED',
                      'REJECTED',
                      'UNKNOWN',
                      'CANCEL_REQUESTED',
                      'CANCELLED'
                  )),
    to_state      TEXT NOT NULL CHECK (to_state IN (
                      'PROPOSED',
                      'AUTHORIZED',
                      'SUBMITTED',
                      'ACKNOWLEDGED',
                      'PARTIALLY_FILLED',
                      'FILLED',
                      'REJECTED',
                      'UNKNOWN',
                      'CANCEL_REQUESTED',
                      'CANCELLED'
                  )),
    event_kind    TEXT NOT NULL CHECK (event_kind IN ('CREATED', 'TRANSITION', 'RECONCILIATION')),
    token_id      TEXT REFERENCES authorization_tokens(token_id),
    reason_code   TEXT NOT NULL CHECK (length(trim(reason_code)) > 0),
    reason_detail TEXT NOT NULL,
    actor         TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at   TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    CHECK (to_state != 'AUTHORIZED' OR token_id IS NOT NULL)
);

CREATE INDEX idx_order_events_order_seq
    ON order_events (order_id, event_seq DESC);

CREATE UNIQUE INDEX idx_order_events_unique_authorized_token
    ON order_events (token_id)
    WHERE to_state = 'AUTHORIZED' AND token_id IS NOT NULL;

CREATE TRIGGER trg_order_events_no_update
BEFORE UPDATE ON order_events
BEGIN
    SELECT RAISE(ABORT, 'order_events is append-only');
END;

CREATE TRIGGER trg_order_events_no_delete
BEFORE DELETE ON order_events
BEGIN
    SELECT RAISE(ABORT, 'order_events is append-only');
END;

CREATE TRIGGER trg_order_events_no_replace
BEFORE INSERT ON order_events
WHEN (
    NEW.event_seq IS NOT NULL
    AND EXISTS (SELECT 1 FROM order_events WHERE event_seq = NEW.event_seq)
)
OR (
    NEW.to_state = 'AUTHORIZED'
    AND NEW.token_id IS NOT NULL
    AND EXISTS (
        SELECT 1 FROM order_events
        WHERE to_state = 'AUTHORIZED' AND token_id = NEW.token_id
    )
)
BEGIN
    SELECT RAISE(ABORT, 'order_events is append-only');
END;
