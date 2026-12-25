-- Migration 0012: append-only SAKSI price-version metadata and per-decision price snapshots
-- (P0C-09, C-01, K-27, AUD-P0-STORAGE-24, FR-SAKSI-06, FR-SAKSI-07, NFR-05).
--
-- Stored in dedicated tables outside `SimulationManifest`, `SaksiReport`, and per-signal
-- ledger payloads so legacy golden replay digests and run_ids remain unchanged.

CREATE TABLE saksi_run_price_versions (
    run_id                 TEXT PRIMARY KEY,
    price_version_rule     TEXT NOT NULL,
    decision_bars_sha256   TEXT NOT NULL,
    simulation_bars_sha256 TEXT NOT NULL,
    recorded_at            TEXT NOT NULL,
    FOREIGN KEY (run_id) REFERENCES saksi_runs (run_id)
);

CREATE TRIGGER trg_saksi_run_price_versions_no_update
BEFORE UPDATE ON saksi_run_price_versions
BEGIN
    SELECT RAISE(ABORT, 'saksi_run_price_versions is append-only; UPDATE is prohibited');
END;

CREATE TRIGGER trg_saksi_run_price_versions_no_delete
BEFORE DELETE ON saksi_run_price_versions
BEGIN
    SELECT RAISE(ABORT, 'saksi_run_price_versions is append-only; DELETE is prohibited');
END;

CREATE TABLE saksi_decision_price_snapshots (
    run_id         TEXT    NOT NULL,
    signal_id      TEXT    NOT NULL,
    listing_id     TEXT    NOT NULL,
    symbol         TEXT    NOT NULL,
    trade_date     TEXT    NOT NULL,
    open           TEXT,
    high           TEXT,
    low            TEXT,
    close          TEXT    NOT NULL,
    bid            TEXT,
    offer          TEXT,
    available_at   TEXT,
    received_at    TEXT    NOT NULL,
    source_product TEXT    NOT NULL,
    source_file    TEXT    NOT NULL,
    observation_id INTEGER NOT NULL,
    PRIMARY KEY (run_id, signal_id),
    FOREIGN KEY (run_id) REFERENCES saksi_runs (run_id),
    FOREIGN KEY (observation_id) REFERENCES daily_bars (observation_id)
);

CREATE INDEX idx_saksi_decision_price_snapshots_run
    ON saksi_decision_price_snapshots (run_id);

CREATE TRIGGER trg_saksi_decision_price_snapshots_no_update
BEFORE UPDATE ON saksi_decision_price_snapshots
BEGIN
    SELECT RAISE(ABORT, 'saksi_decision_price_snapshots is append-only; UPDATE is prohibited');
END;

CREATE TRIGGER trg_saksi_decision_price_snapshots_no_delete
BEFORE DELETE ON saksi_decision_price_snapshots
BEGIN
    SELECT RAISE(ABORT, 'saksi_decision_price_snapshots is append-only; DELETE is prohibited');
END;
