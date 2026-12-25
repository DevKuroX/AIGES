-- Migration 0011: append-only raw provider payload store and per-page fetch index
-- (P0A-11, A-07, AUD-P0-DATA-12, ARCHITECTURE Bab 7.6 & 8.1, FR-DATA-01).

CREATE TABLE raw_payloads (
    provider               TEXT    NOT NULL,
    payload_sha256         TEXT    NOT NULL,
    uncompressed_bytes     INTEGER NOT NULL CHECK (uncompressed_bytes >= 0),
    compressed_bytes       INTEGER NOT NULL CHECK (compressed_bytes >= 0),
    relative_path          TEXT    NOT NULL,
    created_at             TEXT    NOT NULL,
    PRIMARY KEY (provider, payload_sha256)
);

CREATE TRIGGER trg_raw_payloads_no_update
BEFORE UPDATE ON raw_payloads
BEGIN
    SELECT RAISE(ABORT, 'raw_payloads is append-only; UPDATE is prohibited');
END;

CREATE TRIGGER trg_raw_payloads_no_delete
BEFORE DELETE ON raw_payloads
BEGIN
    SELECT RAISE(ABORT, 'raw_payloads is append-only; DELETE is prohibited');
END;

CREATE TABLE raw_payload_pages (
    page_id                INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id                 TEXT    NOT NULL,
    page_seq               INTEGER NOT NULL CHECK (page_seq >= 1),
    provider               TEXT    NOT NULL,
    source_kind            TEXT    NOT NULL,
    instrument             TEXT    NOT NULL,
    timeframe              TEXT    NOT NULL,
    origin_class           TEXT    NOT NULL,
    payload_sha256         TEXT    NOT NULL,
    locator_masked         TEXT    NOT NULL,
    received_at            TEXT    NOT NULL,
    pipeline_version       TEXT    NOT NULL,
    request_context_json   TEXT    NOT NULL,
    UNIQUE (job_id, page_seq),
    FOREIGN KEY (provider, payload_sha256)
        REFERENCES raw_payloads (provider, payload_sha256)
);

CREATE INDEX idx_raw_payload_pages_sha
    ON raw_payload_pages (provider, payload_sha256);

CREATE INDEX idx_raw_payload_pages_job_seq
    ON raw_payload_pages (job_id, page_seq);

CREATE TRIGGER trg_raw_payload_pages_no_update
BEFORE UPDATE ON raw_payload_pages
BEGIN
    SELECT RAISE(ABORT, 'raw_payload_pages is append-only; UPDATE is prohibited');
END;

CREATE TRIGGER trg_raw_payload_pages_no_delete
BEFORE DELETE ON raw_payload_pages
BEGIN
    SELECT RAISE(ABORT, 'raw_payload_pages is append-only; DELETE is prohibited');
END;
