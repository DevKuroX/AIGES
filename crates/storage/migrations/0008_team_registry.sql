-- 0008 research team/role registry, admission audit, and shared team reports (FR-BOT-01/02/04/05, ROADMAP B-07)
-- Migrations 0001-0007 are never modified (ADR-037).
-- `team_lifecycle_events`, `job_admission_audit`, and `shared_team_reports` are strictly append-only.

CREATE TABLE research_teams (
    team_id                  TEXT PRIMARY KEY,
    role                     TEXT NOT NULL CHECK (role IN ('research_team','discovery_worker','saksi_evaluator','data_collector')),
    market_class             TEXT NOT NULL,
    allowed_venues_json      TEXT NOT NULL,
    allowed_instruments_json TEXT NOT NULL,
    permissions_json         TEXT NOT NULL,
    lifecycle                TEXT NOT NULL CHECK (lifecycle IN ('registered','active','paused','retired')),
    rules_version            TEXT NOT NULL,
    max_concurrent_jobs      INTEGER NOT NULL CHECK (max_concurrent_jobs >= 1),
    last_heartbeat_at        TEXT,
    registered_at            TEXT NOT NULL,
    updated_at               TEXT NOT NULL
);

CREATE TABLE team_lifecycle_events (
    event_seq       INTEGER PRIMARY KEY AUTOINCREMENT,
    team_id         TEXT NOT NULL,
    from_lifecycle  TEXT,
    to_lifecycle    TEXT NOT NULL CHECK (to_lifecycle IN ('registered','active','paused','retired')),
    reason          TEXT NOT NULL,
    actor           TEXT NOT NULL,
    changed_at      TEXT NOT NULL,
    FOREIGN KEY (team_id) REFERENCES research_teams(team_id)
);

CREATE INDEX idx_team_lifecycle_team ON team_lifecycle_events(team_id, event_seq);

CREATE TRIGGER trg_team_lifecycle_no_update
BEFORE UPDATE ON team_lifecycle_events
BEGIN
    SELECT RAISE(ABORT, 'team_lifecycle_events is append-only');
END;

CREATE TRIGGER trg_team_lifecycle_no_delete
BEFORE DELETE ON team_lifecycle_events
BEGIN
    SELECT RAISE(ABORT, 'team_lifecycle_events is append-only');
END;

CREATE TABLE job_admission_audit (
    audit_seq           INTEGER PRIMARY KEY AUTOINCREMENT,
    team_id             TEXT NOT NULL,
    market_class        TEXT NOT NULL,
    venue_id            TEXT NOT NULL,
    instruments_json    TEXT NOT NULL,
    required_permission TEXT NOT NULL,
    invocation_mode     TEXT NOT NULL CHECK (invocation_mode IN ('controller','direct_user')),
    requester           TEXT NOT NULL,
    decision            TEXT NOT NULL CHECK (decision IN ('admitted','rejected')),
    reason_code         TEXT,
    detail              TEXT NOT NULL,
    evaluated_at        TEXT NOT NULL
);

CREATE INDEX idx_job_admission_team ON job_admission_audit(team_id, audit_seq);

CREATE TRIGGER trg_job_admission_no_update
BEFORE UPDATE ON job_admission_audit
BEGIN
    SELECT RAISE(ABORT, 'job_admission_audit is append-only');
END;

CREATE TRIGGER trg_job_admission_no_delete
BEFORE DELETE ON job_admission_audit
BEGIN
    SELECT RAISE(ABORT, 'job_admission_audit is append-only');
END;

CREATE TABLE shared_team_reports (
    report_id           TEXT PRIMARY KEY,
    contract_version    TEXT NOT NULL,
    team_id             TEXT NOT NULL,
    market_class        TEXT NOT NULL,
    invocation_mode     TEXT NOT NULL CHECK (invocation_mode IN ('controller','direct_user')),
    created_at          TEXT NOT NULL,
    expires_at          TEXT NOT NULL,
    payload_hash_sha256 TEXT NOT NULL,
    report_json         TEXT NOT NULL
);

CREATE INDEX idx_shared_team_reports_team ON shared_team_reports(team_id, created_at);

CREATE TRIGGER trg_shared_team_reports_no_update
BEFORE UPDATE ON shared_team_reports
BEGIN
    SELECT RAISE(ABORT, 'shared_team_reports is append-only');
END;

CREATE TRIGGER trg_shared_team_reports_no_delete
BEFORE DELETE ON shared_team_reports
BEGIN
    SELECT RAISE(ABORT, 'shared_team_reports is append-only');
END;
