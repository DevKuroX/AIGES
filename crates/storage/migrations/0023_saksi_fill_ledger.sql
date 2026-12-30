-- P0C-03 (C-03, FR-SAKSI-06, FR-SAKSI-07, SAKSI-C13, TP-07):
-- append-only ledger of SAKSI fill results in each account's own currency.
-- The old rupiah ledger `saksi_evidence_ledger` stays as it is (K-57).
--
-- Every money, price and lot value is text (decimal) or integer points, never REAL.
-- Business rules that need the other tables (a result needs an expected TRADE signal,
-- signals are written before the first result) are enforced by the writer under
-- BEGIN IMMEDIATE and listed by the integrity check; the triggers below keep every
-- table append-only and refuse a result for a run that already has a closure.

CREATE TABLE saksi_fill_runs (
    run_id             TEXT PRIMARY KEY CHECK (length(trim(run_id)) > 0),
    simulator_version  TEXT NOT NULL CHECK (length(trim(simulator_version)) > 0),
    ledger_format      TEXT NOT NULL CHECK (length(trim(ledger_format)) > 0),
    params_json        TEXT NOT NULL CHECK (json_valid(params_json)),
    manifest_json      TEXT NOT NULL CHECK (json_valid(manifest_json)),
    manifest_sha256    TEXT NOT NULL CHECK (length(manifest_sha256) = 64),
    dataset_sha256     TEXT NOT NULL CHECK (length(dataset_sha256) = 64),
    data_origin        TEXT NOT NULL CHECK (data_origin IN ('synthetic', 'recorded')),
    recorded_at        TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE TABLE saksi_fill_run_signals (
    run_id       TEXT NOT NULL REFERENCES saksi_fill_runs(run_id),
    signal_id    TEXT NOT NULL CHECK (length(trim(signal_id)) > 0),
    cohort       TEXT NOT NULL CHECK (cohort IN ('primary_signal_quality',
                                                 'primary_portfolio_constrained',
                                                 'counterfactual_rejected')),
    account_id   TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    decision     TEXT NOT NULL CHECK (decision IN ('TRADE', 'ABSTAIN')),
    recorded_at  TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    PRIMARY KEY (run_id, signal_id, cohort, account_id)
);

CREATE TABLE saksi_fill_results (
    result_seq           INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id               TEXT NOT NULL REFERENCES saksi_fill_runs(run_id),
    signal_id            TEXT NOT NULL CHECK (length(trim(signal_id)) > 0),
    cohort               TEXT NOT NULL CHECK (cohort IN ('primary_signal_quality',
                                                         'primary_portfolio_constrained',
                                                         'counterfactual_rejected')),
    account_id           TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    input_json           TEXT NOT NULL CHECK (json_valid(input_json)),
    input_sha256         TEXT NOT NULL CHECK (length(input_sha256) = 64),
    price_record_sha256  TEXT NOT NULL CHECK (length(price_record_sha256) = 64),
    output_json          TEXT NOT NULL CHECK (json_valid(output_json)),
    output_sha256        TEXT NOT NULL CHECK (length(output_sha256) = 64),
    status               TEXT NOT NULL CHECK (length(trim(status)) > 0),
    account_ccy          TEXT NOT NULL CHECK (length(trim(account_ccy)) > 0),
    total_pnl            TEXT,
    r_multiple           TEXT,
    recorded_at          TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    UNIQUE (run_id, signal_id, cohort, account_id)
);

CREATE TABLE saksi_fill_run_closures (
    run_id                 TEXT PRIMARY KEY REFERENCES saksi_fill_runs(run_id),
    outcome                TEXT NOT NULL CHECK (outcome IN ('CLOSED', 'ABANDONED')),
    expected_count         INTEGER NOT NULL CHECK (expected_count >= 0),
    result_count           INTEGER NOT NULL CHECK (result_count >= 0),
    abstain_count          INTEGER NOT NULL CHECK (abstain_count >= 0),
    missing_count          INTEGER NOT NULL CHECK (missing_count >= 0),
    last_result_seq        INTEGER,
    counts_json            TEXT NOT NULL CHECK (json_valid(counts_json)),
    results_digest_sha256  TEXT NOT NULL CHECK (length(results_digest_sha256) = 64),
    reason                 TEXT NOT NULL,
    closed_at              TEXT NOT NULL CHECK (length(trim(closed_at)) > 0)
);

-- Append-only: no UPDATE, no DELETE, no INSERT OR REPLACE (also through the rowid).

CREATE TRIGGER trg_saksi_fill_runs_no_update
BEFORE UPDATE ON saksi_fill_runs
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_runs is append-only');
END;

CREATE TRIGGER trg_saksi_fill_runs_no_delete
BEFORE DELETE ON saksi_fill_runs
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_runs is append-only');
END;

CREATE TRIGGER trg_saksi_fill_runs_no_replace
BEFORE INSERT ON saksi_fill_runs
WHEN EXISTS (SELECT 1 FROM saksi_fill_runs WHERE run_id = NEW.run_id)
  OR EXISTS (SELECT 1 FROM saksi_fill_runs WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_runs is append-only');
END;

CREATE TRIGGER trg_saksi_fill_run_signals_no_update
BEFORE UPDATE ON saksi_fill_run_signals
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_run_signals is append-only');
END;

CREATE TRIGGER trg_saksi_fill_run_signals_no_delete
BEFORE DELETE ON saksi_fill_run_signals
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_run_signals is append-only');
END;

CREATE TRIGGER trg_saksi_fill_run_signals_no_replace
BEFORE INSERT ON saksi_fill_run_signals
WHEN EXISTS (
    SELECT 1 FROM saksi_fill_run_signals
    WHERE run_id = NEW.run_id AND signal_id = NEW.signal_id
      AND cohort = NEW.cohort AND account_id = NEW.account_id
)
  OR EXISTS (SELECT 1 FROM saksi_fill_run_signals WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_run_signals is append-only');
END;

CREATE TRIGGER trg_saksi_fill_results_no_update
BEFORE UPDATE ON saksi_fill_results
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_results is append-only');
END;

CREATE TRIGGER trg_saksi_fill_results_no_delete
BEFORE DELETE ON saksi_fill_results
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_results is append-only');
END;

CREATE TRIGGER trg_saksi_fill_results_no_replace
BEFORE INSERT ON saksi_fill_results
WHEN (NEW.result_seq IS NOT NULL
      AND EXISTS (SELECT 1 FROM saksi_fill_results WHERE result_seq = NEW.result_seq))
  OR EXISTS (SELECT 1 FROM saksi_fill_results WHERE rowid = NEW.rowid)
  OR EXISTS (
      SELECT 1 FROM saksi_fill_results
      WHERE run_id = NEW.run_id AND signal_id = NEW.signal_id
        AND cohort = NEW.cohort AND account_id = NEW.account_id
  )
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_results is append-only');
END;

CREATE TRIGGER trg_saksi_fill_results_run_closed
BEFORE INSERT ON saksi_fill_results
WHEN EXISTS (SELECT 1 FROM saksi_fill_run_closures WHERE run_id = NEW.run_id)
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_results is append-only: run is closed');
END;

CREATE TRIGGER trg_saksi_fill_run_closures_no_update
BEFORE UPDATE ON saksi_fill_run_closures
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_run_closures is append-only');
END;

CREATE TRIGGER trg_saksi_fill_run_closures_no_delete
BEFORE DELETE ON saksi_fill_run_closures
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_run_closures is append-only');
END;

CREATE TRIGGER trg_saksi_fill_run_closures_no_replace
BEFORE INSERT ON saksi_fill_run_closures
WHEN EXISTS (SELECT 1 FROM saksi_fill_run_closures WHERE run_id = NEW.run_id)
  OR EXISTS (SELECT 1 FROM saksi_fill_run_closures WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'saksi_fill_run_closures is append-only');
END;
