-- 0005 tick recorder segments, frames, ledger retention, gap events, and watchlist rejections
-- (A-11, FR-DATA-02, FR-DATA-10, FR-DATA-11, NFR-07, TO-07 closed by PoC-10).
--
-- Tick payload lives in append-only compressed binary `.atks` segment files (68-byte header
-- with magic, seq_no, record_count, min/max UTC us, payload_len, SHA-256 + delta/varint/zlib).
-- SQLite holds the segment/frame index, ledger retention guards, gap/closed markers, and
-- watchlist capacity rejections.

CREATE TABLE tick_segments (
    segment_id    TEXT PRIMARY KEY,
    instrument    TEXT NOT NULL,
    tier          TEXT NOT NULL CHECK (tier IN ('active', 'discovery_calibration')),
    data_label    TEXT NOT NULL,
    point_digits  INTEGER NOT NULL,
    file_name     TEXT NOT NULL,
    min_ts_us     INTEGER NOT NULL,
    max_ts_us     INTEGER NOT NULL,
    record_count  INTEGER NOT NULL DEFAULT 0,
    frame_count   INTEGER NOT NULL DEFAULT 0,
    status        TEXT NOT NULL CHECK (
        status IN ('ACTIVE', 'SEALED', 'TRUNCATED_RECOVERED', 'ARCHIVED')
    ) DEFAULT 'ACTIVE',
    sha256_hex    TEXT NOT NULL DEFAULT ''
);

CREATE INDEX idx_tick_segments_inst ON tick_segments(instrument, min_ts_us);

CREATE TABLE tick_frames (
    seq_no        INTEGER PRIMARY KEY,
    segment_id    TEXT NOT NULL,
    file_offset   INTEGER NOT NULL,
    byte_len      INTEGER NOT NULL,
    min_ts_us     INTEGER NOT NULL,
    max_ts_us     INTEGER NOT NULL,
    record_count  INTEGER NOT NULL,
    sha256_hex    TEXT NOT NULL,
    FOREIGN KEY (segment_id) REFERENCES tick_segments(segment_id)
);

CREATE INDEX idx_tick_frames_seg ON tick_frames(segment_id, min_ts_us);

CREATE TABLE ledger_segment_refs (
    ledger_ref_id TEXT PRIMARY KEY,
    segment_id    TEXT NOT NULL,
    recorded_at   TEXT NOT NULL,
    FOREIGN KEY (segment_id) REFERENCES tick_segments(segment_id)
);

CREATE TRIGGER trg_block_delete_referenced_tick_segment
BEFORE DELETE ON tick_segments
WHEN EXISTS (SELECT 1 FROM ledger_segment_refs WHERE segment_id = OLD.segment_id)
BEGIN
    SELECT RAISE(ABORT, 'tick segment is referenced by evidence ledger');
END;

CREATE TABLE tick_gap_events (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    instrument    TEXT NOT NULL,
    event_kind    TEXT NOT NULL CHECK (event_kind IN ('GAP', 'PROVIDER_UNAVAILABLE', 'CLOSED')),
    start_utc     TEXT NOT NULL,
    end_utc       TEXT NOT NULL,
    reason        TEXT NOT NULL,
    recorded_at   TEXT NOT NULL
);

CREATE INDEX idx_tick_gap_events_inst ON tick_gap_events(instrument, start_utc);

CREATE TABLE tick_watchlist_rejections (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    instrument    TEXT NOT NULL,
    tier          TEXT NOT NULL,
    reason        TEXT NOT NULL,
    recorded_at   TEXT NOT NULL
);
