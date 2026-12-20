-- 0006 tick recorder v2 format version, DEFERRED_NO_PROVIDER gap event kind, and tick_rejections
-- audit table (F-34, F-35, F-36). Migrations 0001..0005 are never modified.

ALTER TABLE tick_segments ADD COLUMN format_version INTEGER NOT NULL DEFAULT 1;

-- Non-destructively extend tick_gap_events CHECK constraint to allow DEFERRED_NO_PROVIDER (F-34).
CREATE TABLE tick_gap_events_v2 (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    instrument    TEXT NOT NULL,
    event_kind    TEXT NOT NULL CHECK (
        event_kind IN ('GAP', 'PROVIDER_UNAVAILABLE', 'CLOSED', 'DEFERRED_NO_PROVIDER')
    ),
    start_utc     TEXT NOT NULL,
    end_utc       TEXT NOT NULL,
    reason        TEXT NOT NULL,
    recorded_at   TEXT NOT NULL
);

INSERT INTO tick_gap_events_v2 (id, instrument, event_kind, start_utc, end_utc, reason, recorded_at)
SELECT id, instrument, event_kind, start_utc, end_utc, reason, recorded_at FROM tick_gap_events;

DROP TABLE tick_gap_events;
ALTER TABLE tick_gap_events_v2 RENAME TO tick_gap_events;
CREATE INDEX idx_tick_gap_events_inst ON tick_gap_events(instrument, start_utc);

-- Audit table for rejected ticks (F-36): ask < bid, bid <= 0, lossy/unparseable price, unknown instrument.
CREATE TABLE tick_rejections (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    instrument     TEXT NOT NULL,
    reason         TEXT NOT NULL,
    receive_ts_utc TEXT NOT NULL,
    raw_bid        TEXT,
    raw_ask        TEXT,
    raw_event_ts   TEXT
);

CREATE INDEX idx_tick_rejections_inst_ts ON tick_rejections(instrument, receive_ts_utc);
