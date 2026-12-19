-- 0003 engine host: job and report state (T0-16, ARCHITECTURE Bab 5.2, ADR-024, FR-BOT-05).
--
-- Types live in `domain`, state lives here, execution lives in `apps/worker`.
-- `jobs` holds the mutable job contract/state machine; `job_attempts` records every
-- attempt on the same `job_id`; `job_reports` is append-only (UPDATE/DELETE refused
-- by triggers, like the Evidence Ledger).

CREATE TABLE jobs (
    job_id             TEXT PRIMARY KEY,
    job_type           TEXT NOT NULL,
    contract_version   TEXT NOT NULL,
    scope_json         TEXT NOT NULL,
    priority           INTEGER NOT NULL,
    input_refs_json    TEXT NOT NULL,
    idempotency_key    TEXT NOT NULL UNIQUE,
    payload_hash_sha256 TEXT NOT NULL,
    payload_json       TEXT NOT NULL,
    created_at         TEXT NOT NULL,
    scheduled_at       TEXT,
    started_at         TEXT,
    finished_at        TEXT,
    deadline           TEXT,
    timeout_seconds    INTEGER NOT NULL,
    max_attempts       INTEGER NOT NULL,
    attempt_count      INTEGER NOT NULL DEFAULT 0,
    last_heartbeat_at  TEXT,
    cancel_requested   INTEGER NOT NULL DEFAULT 0,
    status             TEXT NOT NULL CHECK (
        status IN ('QUEUED', 'RUNNING', 'SUCCEEDED', 'FAILED', 'CANCELLED', 'TIMED_OUT')
    ),
    result_ref         TEXT,
    error_class        TEXT,
    error_message      TEXT
);

CREATE INDEX idx_jobs_queue ON jobs(status, priority DESC, created_at ASC, job_id ASC);
CREATE INDEX idx_jobs_idempotency_key ON jobs(idempotency_key);

CREATE TABLE job_attempts (
    job_id          TEXT NOT NULL,
    attempt_number  INTEGER NOT NULL,
    started_at      TEXT NOT NULL,
    finished_at     TEXT,
    outcome         TEXT CHECK (
        outcome IS NULL OR outcome IN (
            'SUCCEEDED', 'FAILED_TRANSIENT', 'FAILED_PERMANENT', 'CANCELLED', 'TIMED_OUT'
        )
    ),
    error_class     TEXT,
    error_message   TEXT,
    result_ref      TEXT,
    PRIMARY KEY (job_id, attempt_number),
    FOREIGN KEY (job_id) REFERENCES jobs(job_id)
);

-- Reports are recorded unmodified and append-only: the engine host never edits content
-- after recording, and the database refuses UPDATE/DELETE.
CREATE TABLE job_reports (
    report_id                TEXT PRIMARY KEY,
    job_id                   TEXT NOT NULL,
    producer                 TEXT NOT NULL,
    schema_version           TEXT NOT NULL,
    scope_json               TEXT NOT NULL,
    generated_at             TEXT NOT NULL,
    decision_time            TEXT NOT NULL,
    findings_json            TEXT NOT NULL,
    supporting_evidence_json TEXT NOT NULL,
    opposing_evidence_json   TEXT NOT NULL,
    limitations_json         TEXT NOT NULL,
    source_refs_json         TEXT NOT NULL,
    reason                   TEXT NOT NULL,
    payload_hash_sha256      TEXT NOT NULL,
    supersedes               TEXT,
    report_json              TEXT NOT NULL,
    FOREIGN KEY (job_id) REFERENCES jobs(job_id)
);

CREATE INDEX idx_job_reports_job ON job_reports(job_id, generated_at, report_id);

CREATE TRIGGER trg_job_reports_no_update
BEFORE UPDATE ON job_reports
BEGIN
    SELECT RAISE(ABORT, 'job_reports is append-only');
END;

CREATE TRIGGER trg_job_reports_no_delete
BEFORE DELETE ON job_reports
BEGIN
    SELECT RAISE(ABORT, 'job_reports is append-only');
END;
