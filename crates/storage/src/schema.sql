PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS ingestion_runs (
    run_id                  TEXT PRIMARY KEY,
    pipeline_version        TEXT NOT NULL,
    origin_class            TEXT NOT NULL,
    started_at              TEXT NOT NULL,
    artifact_count          INTEGER NOT NULL,
    canonical_digest_sha256 TEXT NOT NULL,
    limitations_json        TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS raw_artifacts (
    artifact_id     TEXT NOT NULL,
    run_id          TEXT NOT NULL,
    provider        TEXT NOT NULL,
    source_product  TEXT NOT NULL,
    file_name       TEXT NOT NULL,
    file_size_bytes INTEGER NOT NULL,
    sha256_hex      TEXT NOT NULL,
    origin_class    TEXT NOT NULL,
    schema_version  TEXT NOT NULL,
    received_at     TEXT NOT NULL,
    limitations_json TEXT NOT NULL,
    PRIMARY KEY (run_id, artifact_id),
    FOREIGN KEY (run_id) REFERENCES ingestion_runs(run_id)
);

-- Legacy IDX-shaped columns kept until T0-15. `exchange` holds the venue id,
-- `asset_class` the market class, `ticker` the provider symbol, `board` the venue segment.
-- Identity is `listing_id` (ARCHITECTURE Bab 7.1).
CREATE TABLE IF NOT EXISTS instruments (
    listing_id                  TEXT NOT NULL,
    canonical_instrument_id     TEXT NOT NULL,
    exchange                    TEXT NOT NULL,
    asset_class                 TEXT NOT NULL,
    ticker                      TEXT NOT NULL,
    board                       TEXT NOT NULL,
    isin                        TEXT,
    issuer_id                   INTEGER,
    name                        TEXT,
    currency                    TEXT NOT NULL,
    ipo_price                   INTEGER,
    listed_shares               INTEGER,
    tradeable_shares            INTEGER,
    delisting_or_maturity_date  TEXT,
    source_product              TEXT NOT NULL,
    PRIMARY KEY (listing_id)
);

CREATE INDEX IF NOT EXISTS idx_instruments_isin ON instruments(isin);

CREATE TABLE IF NOT EXISTS daily_bars (
    listing_id          TEXT NOT NULL,
    ticker              TEXT NOT NULL,
    isin                TEXT,
    board               TEXT NOT NULL,
    trade_date          TEXT NOT NULL,
    prev_close          TEXT,
    open                TEXT,
    high                TEXT,
    low                 TEXT,
    close               TEXT NOT NULL,
    change              TEXT,
    volume              INTEGER,
    value               TEXT,
    frequency           INTEGER,
    offer               TEXT,
    offer_volume        INTEGER,
    bid                 TEXT,
    bid_volume          INTEGER,
    remarks             TEXT,
    adjustment_basis    TEXT NOT NULL,
    availability        TEXT,
    availability_note   TEXT,
    data_quality        TEXT NOT NULL,
    source_product      TEXT NOT NULL,
    source_file         TEXT NOT NULL,
    event_time          TEXT,
    source_published_at TEXT,
    received_at         TEXT NOT NULL,
    available_at        TEXT,
    valid_from          TEXT,
    valid_to            TEXT,
    source_time_raw     TEXT,
    recorded_at         TEXT NOT NULL,
    PRIMARY KEY (source_product, trade_date, board, ticker)
);

CREATE INDEX IF NOT EXISTS idx_daily_bars_ticker_date ON daily_bars(ticker, trade_date);
CREATE INDEX IF NOT EXISTS idx_daily_bars_isin ON daily_bars(isin);

CREATE TABLE IF NOT EXISTS index_bars (
    listing_id          TEXT NOT NULL,
    index_name          TEXT NOT NULL,
    trade_date          TEXT NOT NULL,
    prev_close          TEXT,
    open                TEXT,
    high                TEXT,
    low                 TEXT,
    close               TEXT NOT NULL,
    change              TEXT,
    constituent_count   INTEGER,
    volume              INTEGER,
    value               TEXT,
    frequency           INTEGER,
    market_cap          TEXT,
    source_product      TEXT NOT NULL,
    source_file         TEXT NOT NULL,
    event_time          TEXT,
    source_published_at TEXT,
    received_at         TEXT NOT NULL,
    available_at        TEXT,
    valid_from          TEXT,
    valid_to            TEXT,
    source_time_raw     TEXT,
    recorded_at         TEXT NOT NULL,
    PRIMARY KEY (source_product, trade_date, index_name)
);

CREATE TABLE IF NOT EXISTS corporate_action_events (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    form_code           TEXT NOT NULL,
    form_name           TEXT NOT NULL,
    data_id             TEXT,
    data_version        INTEGER NOT NULL,
    correction_from     TEXT,
    canonical_instrument_id TEXT NOT NULL,
    ticker              TEXT NOT NULL,
    isin                TEXT,
    issuer_name         TEXT,
    issuer_status       TEXT,
    action_type         TEXT NOT NULL,
    raw_jenis_form      TEXT NOT NULL,
    letter_number       TEXT,
    subject             TEXT,
    submit_datetime     TEXT,
    effective_date      TEXT,
    cum_date            TEXT,
    ex_date             TEXT,
    dps_datetime        TEXT,
    payment_date        TEXT,
    ratio_numerator     TEXT,
    ratio_denominator   TEXT,
    is_post_ex_revision INTEGER NOT NULL,
    source_product      TEXT NOT NULL,
    source_file         TEXT NOT NULL,
    event_time          TEXT,
    source_published_at TEXT,
    received_at         TEXT NOT NULL,
    available_at        TEXT,
    valid_from          TEXT,
    valid_to            TEXT,
    source_time_raw     TEXT,
    recorded_at         TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ca_ticker ON corporate_action_events(ticker);

CREATE TABLE IF NOT EXISTS trading_state_events (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    exchange        TEXT NOT NULL,
    session_date    TEXT NOT NULL,
    orderbook_id    INTEGER NOT NULL,
    ticker          TEXT,
    isin            TEXT,
    board           TEXT,
    timestamp_ns    INTEGER NOT NULL,
    trading_state   TEXT NOT NULL,
    reason          TEXT NOT NULL,
    source_product  TEXT NOT NULL,
    source_file     TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_trading_states_ticker ON trading_state_events(ticker, session_date);

CREATE TABLE IF NOT EXISTS quarantine_records (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id          TEXT NOT NULL,
    source_product  TEXT NOT NULL,
    source_file     TEXT NOT NULL,
    record_locator  TEXT NOT NULL,
    ticker          TEXT,
    severity        TEXT NOT NULL,
    reason          TEXT NOT NULL,
    detail          TEXT NOT NULL,
    raw_excerpt     TEXT NOT NULL,
    FOREIGN KEY (run_id) REFERENCES ingestion_runs(run_id)
);

CREATE INDEX IF NOT EXISTS idx_quarantine_reason ON quarantine_records(reason);

-- Shared versioned effective-dated Market Profile consumed by Research, Risk, and SAKSI.
CREATE TABLE IF NOT EXISTS market_profiles (
    profile_version                 TEXT NOT NULL,
    ticker                          TEXT NOT NULL,
    isin                            TEXT,
    effective_from                  TEXT NOT NULL,
    effective_to                    TEXT,
    lot_size                        TEXT NOT NULL,
    session_timezone                TEXT NOT NULL,
    avg_daily_value_idr             TEXT,
    atr_pct                         TEXT,
    estimated_spread_bps            TEXT NOT NULL,
    has_unverified_corporate_action INTEGER NOT NULL,
    payload_json                    TEXT NOT NULL,
    PRIMARY KEY (profile_version, ticker, effective_from)
);

-- Derived/observed market metrics (liquidity, volatility, spread) computed from bars.
-- Observed values are derived series with data window, UTC recorded_at, and formula
-- version; they are NOT Market Profile specification fields (ARCHITECTURE Bab 7.4, G-15).
CREATE TABLE IF NOT EXISTS derived_market_metrics (
    profile_version      TEXT NOT NULL,
    ticker               TEXT NOT NULL,
    effective_from       TEXT NOT NULL,
    metric               TEXT NOT NULL,
    value                TEXT,
    window_start         TEXT NOT NULL,
    window_end           TEXT NOT NULL,
    bars_considered      INTEGER NOT NULL,
    recorded_at          TEXT NOT NULL,
    formula_version      TEXT NOT NULL,
    payload_json         TEXT NOT NULL,
    PRIMARY KEY (profile_version, ticker, effective_from, metric)
);

-- Separated Research, Risk, and Event decisions persisted for SAKSI primary & counterfactual evaluation.
CREATE TABLE IF NOT EXISTS evaluated_research_records (
    signal_id                   TEXT PRIMARY KEY,
    decision_date               TEXT NOT NULL,
    ticker                      TEXT NOT NULL,
    isin                        TEXT,
    board                       TEXT NOT NULL,
    engine_version              TEXT NOT NULL,
    pattern_id                  TEXT NOT NULL,
    pattern_version             TEXT NOT NULL,
    profile_version             TEXT NOT NULL,
    research_decision           TEXT NOT NULL,
    risk_decision               TEXT NOT NULL,
    event_decision              TEXT NOT NULL,
    eligible_for_saksi_primary  INTEGER NOT NULL,
    counterfactual_eligible     INTEGER NOT NULL,
    planned_risk_idr            TEXT NOT NULL,
    stressed_risk_idr           TEXT NOT NULL,
    allocated_capital_idr       TEXT NOT NULL,
    net_tp_idr                  TEXT NOT NULL,
    net_rr                      TEXT NOT NULL,
    payload_json                TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_eval_research_date ON evaluated_research_records(decision_date);
CREATE INDEX IF NOT EXISTS idx_eval_research_decisions ON evaluated_research_records(research_decision, risk_decision, event_decision);

-- SAKSI simulation manifests and golden replay digests (P0-C).
CREATE TABLE IF NOT EXISTS saksi_runs (
    run_id                      TEXT PRIMARY KEY,
    simulator_version           TEXT NOT NULL,
    engine_version              TEXT NOT NULL,
    rules_version               TEXT NOT NULL,
    cost_model_version          TEXT NOT NULL,
    data_origin_class           TEXT NOT NULL,
    golden_replay_digest_sha256 TEXT NOT NULL,
    manifest_json               TEXT NOT NULL,
    report_json                 TEXT NOT NULL,
    payload_hash_sha256         TEXT
);

-- Append-only SAKSI Evidence Ledger: every outcome is strictly linked by `signal_id`
-- to `evaluated_research_records` (zero orphan records enforced via FOREIGN KEY).
CREATE TABLE IF NOT EXISTS saksi_evidence_ledger (
    run_id                            TEXT NOT NULL,
    signal_id                         TEXT NOT NULL,
    cohort                            TEXT NOT NULL,
    lifecycle_final                   TEXT NOT NULL,
    ticker                            TEXT NOT NULL,
    isin                              TEXT,
    board                             TEXT NOT NULL,
    decision_date                     TEXT NOT NULL,
    fill_date                         TEXT,
    fill_price                        TEXT,
    exit_date                         TEXT,
    exit_price                        TEXT,
    outcome                           TEXT NOT NULL,
    is_ambiguous                      INTEGER NOT NULL,
    stale_mark_price                  TEXT,
    exposure_retained_while_suspended INTEGER NOT NULL,
    lots                              TEXT NOT NULL,
    shares                            TEXT NOT NULL,
    gross_pnl_idr                     TEXT NOT NULL,
    total_cost_idr                    TEXT NOT NULL,
    net_pnl_idr                       TEXT NOT NULL,
    planned_risk_idr                  TEXT NOT NULL,
    actual_simulated_risk_idr         TEXT NOT NULL,
    r_multiple_net                    REAL,
    mfe_r                             REAL,
    mae_r                             REAL,
    bars_held                         INTEGER NOT NULL,
    tier2_skip_reason                 TEXT,
    tier2_snapshot_json               TEXT,
    pre_signal_json                   TEXT NOT NULL,
    payload_json                      TEXT NOT NULL,
    payload_hash_sha256               TEXT,
    PRIMARY KEY (run_id, signal_id, cohort),
    FOREIGN KEY (run_id) REFERENCES saksi_runs(run_id),
    FOREIGN KEY (signal_id) REFERENCES evaluated_research_records(signal_id)
);

CREATE INDEX IF NOT EXISTS idx_saksi_ledger_cohort ON saksi_evidence_ledger(cohort, outcome);


-- Evidence is insert-only at the database layer as well as in application code.
CREATE TRIGGER IF NOT EXISTS trg_saksi_runs_no_update
BEFORE UPDATE ON saksi_runs
BEGIN
    SELECT RAISE(ABORT, 'saksi_runs is append-only');
END;

CREATE TRIGGER IF NOT EXISTS trg_saksi_runs_no_delete
BEFORE DELETE ON saksi_runs
BEGIN
    SELECT RAISE(ABORT, 'saksi_runs is append-only');
END;

CREATE TRIGGER IF NOT EXISTS trg_saksi_evidence_no_update
BEFORE UPDATE ON saksi_evidence_ledger
BEGIN
    SELECT RAISE(ABORT, 'saksi_evidence_ledger is append-only');
END;

CREATE TRIGGER IF NOT EXISTS trg_saksi_evidence_no_delete
BEFORE DELETE ON saksi_evidence_ledger
BEGIN
    SELECT RAISE(ABORT, 'saksi_evidence_ledger is append-only');
END;
