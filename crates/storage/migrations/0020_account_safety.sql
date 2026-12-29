-- Migration 0020: account safety tables (`P15-02`, `P1-E5`, `FR-BOT-09`,
-- `FR-BOT-29`, `FR-RISK-14`, `FR-RISK-18`).
--
-- Purely additive migration introducing 6 append-only tables (`0001`–`0019` untouched):
--   1. engine_runs                    (one row per engine/worker startup)
--   2. entry_activation_events        (explicit user entry activation/deactivation bound to run_id)
--   3. reconciliation_runs            (periodic reconciliation cycle headers)
--   4. reconciliation_findings        (per-cycle findings and severities)
--   5. position_reconciliation_events (external/divergence acknowledgements & 2-snapshot closes)
--   6. equity_observations            (account equity snapshots for K-11 daily/weekly/peak drawdown)
--
-- Every table enforces append-only via BEFORE UPDATE, BEFORE DELETE, and BEFORE INSERT
-- (anti-REPLACE without recursive_triggers).

-- ---------------------------------------------------------------------------
-- 1. engine_runs
-- ---------------------------------------------------------------------------
CREATE TABLE engine_runs (
    run_seq    INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id     TEXT NOT NULL UNIQUE CHECK (length(trim(run_id)) > 0),
    pid        INTEGER NOT NULL CHECK (pid > 0),
    actor      TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    started_at TEXT NOT NULL CHECK (length(trim(started_at)) > 0)
);

CREATE TRIGGER trg_engine_runs_no_update
BEFORE UPDATE ON engine_runs
BEGIN
    SELECT RAISE(ABORT, 'engine_runs is append-only');
END;

CREATE TRIGGER trg_engine_runs_no_delete
BEFORE DELETE ON engine_runs
BEGIN
    SELECT RAISE(ABORT, 'engine_runs is append-only');
END;

CREATE TRIGGER trg_engine_runs_no_replace
BEFORE INSERT ON engine_runs
WHEN (NEW.run_seq IS NOT NULL AND EXISTS (SELECT 1 FROM engine_runs WHERE run_seq = NEW.run_seq))
  OR EXISTS (SELECT 1 FROM engine_runs WHERE run_id = NEW.run_id)
BEGIN
    SELECT RAISE(ABORT, 'engine_runs is append-only');
END;

-- ---------------------------------------------------------------------------
-- 2. entry_activation_events
-- ---------------------------------------------------------------------------
CREATE TABLE entry_activation_events (
    event_seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id    TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    engine_run_id TEXT REFERENCES engine_runs(run_id),
    action        TEXT NOT NULL CHECK (action IN (
                      'ACTIVATED',
                      'DEACTIVATED',
                      'ACTIVATE_REJECTED',
                      'DEACTIVATE_REJECTED'
                  )),
    origin        TEXT NOT NULL CHECK (length(trim(origin)) > 0),
    reason_code   TEXT NOT NULL CHECK (length(trim(reason_code)) > 0),
    reason_detail TEXT NOT NULL CHECK (length(trim(reason_detail)) > 0),
    actor         TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at   TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_entry_activation_events_account_seq
    ON entry_activation_events (account_id, event_seq DESC);

CREATE TRIGGER trg_entry_activation_events_no_update
BEFORE UPDATE ON entry_activation_events
BEGIN
    SELECT RAISE(ABORT, 'entry_activation_events is append-only');
END;

CREATE TRIGGER trg_entry_activation_events_no_delete
BEFORE DELETE ON entry_activation_events
BEGIN
    SELECT RAISE(ABORT, 'entry_activation_events is append-only');
END;

CREATE TRIGGER trg_entry_activation_events_no_replace
BEFORE INSERT ON entry_activation_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM entry_activation_events WHERE event_seq = NEW.event_seq)
BEGIN
    SELECT RAISE(ABORT, 'entry_activation_events is append-only');
END;

-- ---------------------------------------------------------------------------
-- 3. reconciliation_runs
-- ---------------------------------------------------------------------------
CREATE TABLE reconciliation_runs (
    reconcile_seq              INTEGER PRIMARY KEY AUTOINCREMENT,
    reconcile_id               TEXT NOT NULL UNIQUE CHECK (length(trim(reconcile_id)) > 0),
    account_id                 TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    engine_run_id              TEXT NOT NULL REFERENCES engine_runs(run_id),
    status                     TEXT NOT NULL CHECK (status IN ('CLEAN', 'MISMATCH', 'FAILED')),
    drawdown_limits_configured INTEGER NOT NULL CHECK (drawdown_limits_configured IN (0, 1)),
    findings_count             INTEGER NOT NULL CHECK (findings_count >= 0),
    broker_positions_count     INTEGER NOT NULL CHECK (broker_positions_count >= 0),
    summary                    TEXT NOT NULL CHECK (length(trim(summary)) > 0),
    observed_at                TEXT NOT NULL CHECK (length(trim(observed_at)) > 0),
    recorded_at                TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_reconciliation_runs_account_seq
    ON reconciliation_runs (account_id, reconcile_seq DESC);

CREATE TRIGGER trg_reconciliation_runs_no_update
BEFORE UPDATE ON reconciliation_runs
BEGIN
    SELECT RAISE(ABORT, 'reconciliation_runs is append-only');
END;

CREATE TRIGGER trg_reconciliation_runs_no_delete
BEFORE DELETE ON reconciliation_runs
BEGIN
    SELECT RAISE(ABORT, 'reconciliation_runs is append-only');
END;

CREATE TRIGGER trg_reconciliation_runs_no_replace
BEFORE INSERT ON reconciliation_runs
WHEN (NEW.reconcile_seq IS NOT NULL AND EXISTS (SELECT 1 FROM reconciliation_runs WHERE reconcile_seq = NEW.reconcile_seq))
  OR EXISTS (SELECT 1 FROM reconciliation_runs WHERE reconcile_id = NEW.reconcile_id)
BEGIN
    SELECT RAISE(ABORT, 'reconciliation_runs is append-only');
END;

-- ---------------------------------------------------------------------------
-- 4. reconciliation_findings
-- ---------------------------------------------------------------------------
CREATE TABLE reconciliation_findings (
    finding_seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    reconcile_id       TEXT NOT NULL REFERENCES reconciliation_runs(reconcile_id),
    account_id         TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    finding_kind       TEXT NOT NULL CHECK (finding_kind IN (
                           'UNKNOWN_BROKER_POSITION',
                           'LOCAL_POSITION_MISSING_ONCE',
                           'LOCAL_POSITION_CLOSED_AT_BROKER',
                           'VOLUME_OR_SL_MISMATCH',
                           'UNPROTECTED_AIGES_POSITION',
                           'UNKNOWN_ORDER_UNRESOLVED',
                           'BROKER_READ_FAILED',
                           'DRAWDOWN_LIMITS_NOT_CONFIGURED'
                       )),
    broker_position_id TEXT,
    order_id           TEXT,
    severity           TEXT NOT NULL CHECK (severity IN ('INFO', 'MISMATCH', 'CRITICAL')),
    detail             TEXT NOT NULL CHECK (length(trim(detail)) > 0),
    recorded_at        TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_reconciliation_findings_reconcile_seq
    ON reconciliation_findings (reconcile_id, finding_seq ASC);

CREATE TRIGGER trg_reconciliation_findings_no_update
BEFORE UPDATE ON reconciliation_findings
BEGIN
    SELECT RAISE(ABORT, 'reconciliation_findings is append-only');
END;

CREATE TRIGGER trg_reconciliation_findings_no_delete
BEFORE DELETE ON reconciliation_findings
BEGIN
    SELECT RAISE(ABORT, 'reconciliation_findings is append-only');
END;

CREATE TRIGGER trg_reconciliation_findings_no_replace
BEFORE INSERT ON reconciliation_findings
WHEN NEW.finding_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM reconciliation_findings WHERE finding_seq = NEW.finding_seq)
BEGIN
    SELECT RAISE(ABORT, 'reconciliation_findings is append-only');
END;

-- ---------------------------------------------------------------------------
-- 5. position_reconciliation_events
-- ---------------------------------------------------------------------------
CREATE TABLE position_reconciliation_events (
    event_seq          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id         TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    broker_position_id TEXT NOT NULL CHECK (length(trim(broker_position_id)) > 0),
    event_kind         TEXT NOT NULL CHECK (event_kind IN (
                           'ACK_EXTERNAL',
                           'ACK_DIVERGENCE',
                           'ACK_REJECTED',
                           'CLOSED_AT_BROKER'
                       )),
    direction          TEXT CHECK (direction IS NULL OR direction IN ('long', 'short')),
    volume             TEXT,
    stop_loss          TEXT,
    reconcile_id       TEXT REFERENCES reconciliation_runs(reconcile_id),
    origin             TEXT NOT NULL CHECK (length(trim(origin)) > 0),
    reason_code        TEXT NOT NULL CHECK (length(trim(reason_code)) > 0),
    reason_detail      TEXT NOT NULL CHECK (length(trim(reason_detail)) > 0),
    actor              TEXT NOT NULL CHECK (length(trim(actor)) > 0),
    recorded_at        TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_position_reconciliation_events_pos_seq
    ON position_reconciliation_events (account_id, broker_position_id, event_seq DESC);

CREATE TRIGGER trg_position_reconciliation_events_no_update
BEFORE UPDATE ON position_reconciliation_events
BEGIN
    SELECT RAISE(ABORT, 'position_reconciliation_events is append-only');
END;

CREATE TRIGGER trg_position_reconciliation_events_no_delete
BEFORE DELETE ON position_reconciliation_events
BEGIN
    SELECT RAISE(ABORT, 'position_reconciliation_events is append-only');
END;

CREATE TRIGGER trg_position_reconciliation_events_no_replace
BEFORE INSERT ON position_reconciliation_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM position_reconciliation_events WHERE event_seq = NEW.event_seq)
BEGIN
    SELECT RAISE(ABORT, 'position_reconciliation_events is append-only');
END;

-- ---------------------------------------------------------------------------
-- 6. equity_observations
-- ---------------------------------------------------------------------------
CREATE TABLE equity_observations (
    obs_seq      INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id   TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    reconcile_id TEXT REFERENCES reconciliation_runs(reconcile_id),
    equity       TEXT NOT NULL CHECK (length(trim(equity)) > 0),
    balance      TEXT NOT NULL CHECK (length(trim(balance)) > 0),
    used_margin  TEXT NOT NULL CHECK (length(trim(used_margin)) > 0),
    observed_at  TEXT NOT NULL CHECK (length(trim(observed_at)) > 0),
    trading_day  TEXT NOT NULL CHECK (length(trim(trading_day)) = 10),
    trading_week TEXT NOT NULL CHECK (length(trim(trading_week)) = 10),
    recorded_at  TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_equity_observations_account_day
    ON equity_observations (account_id, trading_day, obs_seq ASC);

CREATE INDEX idx_equity_observations_account_week
    ON equity_observations (account_id, trading_week, obs_seq ASC);

CREATE INDEX idx_equity_observations_account_seq
    ON equity_observations (account_id, obs_seq ASC);

CREATE TRIGGER trg_equity_observations_no_update
BEFORE UPDATE ON equity_observations
BEGIN
    SELECT RAISE(ABORT, 'equity_observations is append-only');
END;

CREATE TRIGGER trg_equity_observations_no_delete
BEFORE DELETE ON equity_observations
BEGIN
    SELECT RAISE(ABORT, 'equity_observations is append-only');
END;

CREATE TRIGGER trg_equity_observations_no_replace
BEFORE INSERT ON equity_observations
WHEN NEW.obs_seq IS NOT NULL
 AND EXISTS (SELECT 1 FROM equity_observations WHERE obs_seq = NEW.obs_seq)
BEGIN
    SELECT RAISE(ABORT, 'equity_observations is append-only');
END;
