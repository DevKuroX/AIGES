-- Migration 0019: API device tokens and append-only command audit (P14-10,
-- FR-PLAT-02, FR-RISK-11, FR-BOT-09, NFR-08).
--
-- Purely additive migration introducing 2 append-only tables:
--   1. api_device_events   (ADDED / REVOKED events; token hash only, never the token)
--   2. api_command_events  (accepted/rejected command audit without secrets)
--
-- No existing table is modified. Both tables enforce append-only via BEFORE UPDATE,
-- BEFORE DELETE, and BEFORE INSERT (anti-REPLACE including explicit rowid checks).

-- ---------------------------------------------------------------------------
-- 1. api_device_events
-- ---------------------------------------------------------------------------
CREATE TABLE api_device_events (
    event_seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id         TEXT NOT NULL CHECK (length(trim(device_id)) > 0),
    event_kind        TEXT NOT NULL CHECK (event_kind IN ('ADDED', 'REVOKED')),
    label             TEXT,
    token_hash_sha256 TEXT,
    actor             TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at       TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    CHECK (
        (
            event_kind = 'ADDED'
            AND label IS NOT NULL
            AND length(trim(label)) > 0
            AND token_hash_sha256 IS NOT NULL
            AND length(token_hash_sha256) = 64
        )
        OR (
            event_kind = 'REVOKED'
            AND label IS NULL
            AND token_hash_sha256 IS NULL
        )
    )
);

CREATE INDEX idx_api_device_events_device_seq
    ON api_device_events (device_id, event_seq);

CREATE INDEX idx_api_device_events_token_hash
    ON api_device_events (token_hash_sha256);

CREATE TRIGGER trg_api_device_events_no_update
BEFORE UPDATE ON api_device_events
BEGIN
    SELECT RAISE(ABORT, 'api_device_events is append-only');
END;

CREATE TRIGGER trg_api_device_events_no_delete
BEFORE DELETE ON api_device_events
BEGIN
    SELECT RAISE(ABORT, 'api_device_events is append-only');
END;

CREATE TRIGGER trg_api_device_events_no_replace
BEFORE INSERT ON api_device_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM api_device_events WHERE event_seq = NEW.event_seq)
BEGIN
    SELECT RAISE(ABORT, 'api_device_events is append-only');
END;

-- ---------------------------------------------------------------------------
-- 2. api_command_events
-- ---------------------------------------------------------------------------
CREATE TABLE api_command_events (
    event_seq   INTEGER PRIMARY KEY AUTOINCREMENT,
    recorded_at TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    device_id   TEXT NOT NULL CHECK (length(trim(device_id)) > 0),
    command     TEXT NOT NULL CHECK (length(trim(command)) > 0),
    result      TEXT NOT NULL CHECK (result IN ('accepted', 'rejected')),
    reason      TEXT NOT NULL CHECK (length(trim(reason)) > 0)
);

CREATE INDEX idx_api_command_events_recorded_seq
    ON api_command_events (recorded_at, event_seq);

CREATE TRIGGER trg_api_command_events_no_update
BEFORE UPDATE ON api_command_events
BEGIN
    SELECT RAISE(ABORT, 'api_command_events is append-only');
END;

CREATE TRIGGER trg_api_command_events_no_delete
BEFORE DELETE ON api_command_events
BEGIN
    SELECT RAISE(ABORT, 'api_command_events is append-only');
END;

CREATE TRIGGER trg_api_command_events_no_replace
BEFORE INSERT ON api_command_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM api_command_events WHERE event_seq = NEW.event_seq)
BEGIN
    SELECT RAISE(ABORT, 'api_command_events is append-only');
END;
