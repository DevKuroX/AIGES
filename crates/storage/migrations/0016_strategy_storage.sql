-- Migration 0016: general append-only strategy storage (Option B, K-56, P0B-16,
-- FR-RESEARCH-22, FR-RESEARCH-23, SP-03, ADR-031, ADR-037).
--
-- Adds 8 general, append-only tables:
--   1. strategy_trials              (one row per unique trial_hash_sha256)
--   2. strategy_runs                (one row per job attempt, committed BEFORE first decision)
--   3. strategy_run_outcomes        (one row per finished run; missing row = interrupted)
--   4. strategy_decisions           (one row per signal_id, referencing first_run_id)
--   5. strategy_account_decisions   (one row per (signal_id, account_id, trial_hash_sha256))
--   6. strategy_exit_events         (applied exit events referencing strategy_decisions)
--   7. strategy_exit_event_journal  (every exit event delivery disposition)
--   8. strategy_exit_event_failures (D-2 / K-55 exit event creation failures)
--
-- Existing tables (including evaluated_research_records, exit_events, saksi_evidence_ledger,
-- and legacy Option A job_reports) are NOT touched. Every new table enforces append-only via
-- BEFORE UPDATE, BEFORE DELETE, and BEFORE INSERT (anti-REPLACE without recursive_triggers,
-- including implicit rowid on non-INTEGER-PK tables per P0A-18-A1). No key column has a DEFAULT.

-- ---------------------------------------------------------------------------
-- 1. strategy_trials
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_trials (
    trial_hash_sha256 TEXT PRIMARY KEY CHECK (length(trial_hash_sha256) = 64),
    strategy_id       TEXT NOT NULL CHECK (length(trim(strategy_id)) > 0),
    strategy_version  TEXT NOT NULL CHECK (length(trim(strategy_version)) > 0),
    identity_json     TEXT NOT NULL CHECK (length(trim(identity_json)) > 0),
    recorded_at       TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0)
);

CREATE INDEX idx_strategy_trials_strategy
    ON strategy_trials (strategy_id, strategy_version);

CREATE TRIGGER trg_strategy_trials_no_update
BEFORE UPDATE ON strategy_trials
BEGIN
    SELECT RAISE(ABORT, 'strategy_trials is append-only');
END;

CREATE TRIGGER trg_strategy_trials_no_delete
BEFORE DELETE ON strategy_trials
BEGIN
    SELECT RAISE(ABORT, 'strategy_trials is append-only');
END;

CREATE TRIGGER trg_strategy_trials_no_replace
BEFORE INSERT ON strategy_trials
WHEN EXISTS (
         SELECT 1 FROM strategy_trials
         WHERE trial_hash_sha256 = NEW.trial_hash_sha256
     )
  OR EXISTS (SELECT 1 FROM strategy_trials WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'strategy_trials is append-only');
END;

-- ---------------------------------------------------------------------------
-- 2. strategy_runs (committed BEFORE the first decision is computed)
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_runs (
    run_id                   TEXT PRIMARY KEY CHECK (length(trim(run_id)) > 0),
    trial_hash_sha256        TEXT NOT NULL,
    job_id                   TEXT NOT NULL,
    attempt_number           INTEGER NOT NULL CHECK (attempt_number >= 1),
    strategy_id              TEXT NOT NULL CHECK (length(trim(strategy_id)) > 0),
    strategy_version         TEXT NOT NULL CHECK (length(trim(strategy_version)) > 0),
    engine_version           TEXT NOT NULL CHECK (length(trim(engine_version)) > 0),
    instrument               TEXT NOT NULL CHECK (length(trim(instrument)) > 0),
    data_origin              TEXT NOT NULL CHECK (data_origin IN (
                                 'official_schema_sample',
                                 'reconstructed_historical',
                                 'forward_recorded',
                                 'synthetic_fixture'
                             )),
    calendar_version         TEXT NOT NULL CHECK (length(trim(calendar_version)) > 0),
    calendar_sha256          TEXT NOT NULL CHECK (length(trim(calendar_sha256)) > 0),
    config_versions_json     TEXT NOT NULL CHECK (length(trim(config_versions_json)) > 0),
    range_start_utc          TEXT CHECK (
                                 range_start_utc IS NULL OR length(trim(range_start_utc)) > 0
                             ),
    range_end_utc            TEXT NOT NULL CHECK (length(trim(range_end_utc)) > 0),
    warm_up_status           TEXT NOT NULL CHECK (length(trim(warm_up_status)) > 0),
    provenance_digest_sha256 TEXT NOT NULL CHECK (length(provenance_digest_sha256) = 64),
    started_at               TEXT NOT NULL CHECK (length(trim(started_at)) > 0),
    UNIQUE (job_id, attempt_number),
    FOREIGN KEY (trial_hash_sha256) REFERENCES strategy_trials(trial_hash_sha256),
    FOREIGN KEY (job_id, attempt_number) REFERENCES job_attempts(job_id, attempt_number)
);

CREATE INDEX idx_strategy_runs_trial
    ON strategy_runs (trial_hash_sha256, started_at, run_id);
CREATE INDEX idx_strategy_runs_strategy_inst
    ON strategy_runs (strategy_id, instrument, started_at, run_id);
CREATE INDEX idx_strategy_runs_origin_trial
    ON strategy_runs (data_origin, trial_hash_sha256);

CREATE TRIGGER trg_strategy_runs_no_update
BEFORE UPDATE ON strategy_runs
BEGIN
    SELECT RAISE(ABORT, 'strategy_runs is append-only');
END;

CREATE TRIGGER trg_strategy_runs_no_delete
BEFORE DELETE ON strategy_runs
BEGIN
    SELECT RAISE(ABORT, 'strategy_runs is append-only');
END;

CREATE TRIGGER trg_strategy_runs_no_replace
BEFORE INSERT ON strategy_runs
WHEN EXISTS (SELECT 1 FROM strategy_runs WHERE run_id = NEW.run_id)
  OR EXISTS (
         SELECT 1 FROM strategy_runs
         WHERE job_id = NEW.job_id AND attempt_number = NEW.attempt_number
     )
  OR EXISTS (SELECT 1 FROM strategy_runs WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'strategy_runs is append-only');
END;

-- ---------------------------------------------------------------------------
-- 3. strategy_run_outcomes (missing row for a run_id = visibly interrupted)
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_run_outcomes (
    run_id                         TEXT PRIMARY KEY,
    status                         TEXT NOT NULL CHECK (status IN ('succeeded', 'failed')),
    reason                         TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    decisions_digest_sha256        TEXT,
    new_decisions_count            INTEGER NOT NULL CHECK (new_decisions_count >= 0),
    new_account_decisions_count    INTEGER NOT NULL CHECK (new_account_decisions_count >= 0),
    counts_json                    TEXT NOT NULL CHECK (length(trim(counts_json)) > 0),
    final_provenance_digest_sha256 TEXT,
    recorded_at                    TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    CHECK (
        (status = 'succeeded'
         AND decisions_digest_sha256 IS NOT NULL AND length(decisions_digest_sha256) = 64
         AND final_provenance_digest_sha256 IS NOT NULL AND length(final_provenance_digest_sha256) = 64)
        OR (status = 'failed'
         AND decisions_digest_sha256 IS NULL
         AND final_provenance_digest_sha256 IS NULL
         AND new_decisions_count = 0
         AND new_account_decisions_count = 0)
    ),
    FOREIGN KEY (run_id) REFERENCES strategy_runs(run_id)
);

CREATE TRIGGER trg_strategy_run_outcomes_no_update
BEFORE UPDATE ON strategy_run_outcomes
BEGIN
    SELECT RAISE(ABORT, 'strategy_run_outcomes is append-only');
END;

CREATE TRIGGER trg_strategy_run_outcomes_no_delete
BEFORE DELETE ON strategy_run_outcomes
BEGIN
    SELECT RAISE(ABORT, 'strategy_run_outcomes is append-only');
END;

CREATE TRIGGER trg_strategy_run_outcomes_no_replace
BEFORE INSERT ON strategy_run_outcomes
WHEN EXISTS (SELECT 1 FROM strategy_run_outcomes WHERE run_id = NEW.run_id)
  OR EXISTS (SELECT 1 FROM strategy_run_outcomes WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'strategy_run_outcomes is append-only');
END;

-- ---------------------------------------------------------------------------
-- 4. strategy_decisions (one row per signal_id, referencing first_run_id)
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_decisions (
    signal_id                TEXT PRIMARY KEY CHECK (length(trim(signal_id)) > 0),
    first_run_id             TEXT NOT NULL,
    decision_time            TEXT NOT NULL CHECK (length(trim(decision_time)) > 0),
    strategy_id              TEXT NOT NULL CHECK (length(trim(strategy_id)) > 0),
    strategy_version         TEXT NOT NULL CHECK (length(trim(strategy_version)) > 0),
    engine_version           TEXT NOT NULL CHECK (length(trim(engine_version)) > 0),
    instrument               TEXT NOT NULL CHECK (length(trim(instrument)) > 0),
    calendar_version         TEXT NOT NULL CHECK (length(trim(calendar_version)) > 0),
    calendar_sha256          TEXT NOT NULL CHECK (length(trim(calendar_sha256)) > 0),
    config_versions_json     TEXT NOT NULL CHECK (length(trim(config_versions_json)) > 0),
    decision                 TEXT NOT NULL CHECK (decision IN (
                                 'SIGNAL_CANDIDATE',
                                 'ABSTAIN_INSUFFICIENT_DATA',
                                 'ABSTAIN_NO_SETUP'
                             )),
    reason                   TEXT,
    eligible_bar_count       INTEGER NOT NULL CHECK (eligible_bar_count >= 0),
    forecast_value           TEXT,
    forecast_status          TEXT NOT NULL CHECK (forecast_status IN ('known', 'not_applicable', 'unknown')),
    forecast_reason          TEXT,
    volatility_value         TEXT,
    volatility_status        TEXT NOT NULL CHECK (volatility_status IN ('known', 'not_applicable', 'unknown')),
    volatility_reason        TEXT,
    atr_value                TEXT,
    atr_status               TEXT NOT NULL CHECK (atr_status IN ('known', 'not_applicable', 'unknown')),
    atr_reason               TEXT,
    take_profit_value        TEXT,
    take_profit_status       TEXT NOT NULL CHECK (take_profit_status IN ('known', 'not_applicable', 'unknown')),
    take_profit_reason       TEXT,
    direction_before         TEXT CHECK (direction_before IS NULL OR direction_before IN ('LONG', 'SHORT')),
    direction_after          TEXT CHECK (direction_after IS NULL OR direction_after IN ('LONG', 'SHORT')),
    direction                TEXT CHECK (direction IS NULL OR direction IN ('LONG', 'SHORT')),
    reversal_id              TEXT,
    exit_kind                TEXT CHECK (exit_kind IS NULL OR exit_kind IN (
                                 'tp_sl', 'signal_reversal', 'trailing_stop', 'time_stop', 'partial_scale'
                             )),
    mid_signal               TEXT,
    entry_limit_price        TEXT,
    entry_zone_low           TEXT,
    entry_zone_high          TEXT,
    stop_loss                TEXT,
    expiry_utc               TEXT,
    timeout_utc              TEXT,
    prior_signal_exit_status TEXT NOT NULL CHECK (prior_signal_exit_status IN (
                                 'not_applicable',
                                 'created',
                                 'failed_timeout_within_24h',
                                 'failed_timeout_passed'
                             )),
    data_origin              TEXT NOT NULL CHECK (data_origin IN (
                                 'official_schema_sample',
                                 'reconstructed_historical',
                                 'forward_recorded',
                                 'synthetic_fixture'
                             )),
    event_status             TEXT NOT NULL CHECK (event_status IN ('CLEAR', 'WARNING', 'LOCKOUT')),
    warm_up_status           TEXT NOT NULL CHECK (length(trim(warm_up_status)) > 0),
    signal_quote_json        TEXT,
    candidate_json           TEXT,
    payload_json             TEXT NOT NULL CHECK (length(trim(payload_json)) > 0),
    payload_hash_sha256      TEXT NOT NULL CHECK (length(payload_hash_sha256) = 64),
    recorded_at              TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    CHECK (
        (decision = 'SIGNAL_CANDIDATE'
         AND candidate_json IS NOT NULL
         AND direction IS NOT NULL
         AND exit_kind IS NOT NULL)
        OR (decision IN ('ABSTAIN_INSUFFICIENT_DATA', 'ABSTAIN_NO_SETUP')
         AND candidate_json IS NULL
         AND direction IS NULL
         AND exit_kind IS NULL
         AND reason IS NOT NULL AND length(trim(reason)) > 0)
    ),
    CHECK (
        (forecast_status = 'known' AND forecast_value IS NOT NULL AND length(forecast_value) > 0
         AND forecast_value NOT GLOB '*[^0-9.-]*' AND forecast_value NOT IN ('-', '.', '-.')
         AND forecast_reason IS NULL)
        OR (forecast_status IN ('not_applicable', 'unknown') AND forecast_value IS NULL
         AND forecast_reason IS NOT NULL AND length(trim(forecast_reason)) > 0)
    ),
    CHECK (
        (volatility_status = 'known' AND volatility_value IS NOT NULL AND length(volatility_value) > 0
         AND volatility_value NOT GLOB '*[^0-9.-]*' AND volatility_value NOT IN ('-', '.', '-.')
         AND volatility_reason IS NULL)
        OR (volatility_status IN ('not_applicable', 'unknown') AND volatility_value IS NULL
         AND volatility_reason IS NOT NULL AND length(trim(volatility_reason)) > 0)
    ),
    CHECK (
        (atr_status = 'known' AND atr_value IS NOT NULL AND length(atr_value) > 0
         AND atr_value NOT GLOB '*[^0-9.-]*' AND atr_value NOT IN ('-', '.', '-.')
         AND atr_reason IS NULL)
        OR (atr_status IN ('not_applicable', 'unknown') AND atr_value IS NULL
         AND atr_reason IS NOT NULL AND length(trim(atr_reason)) > 0)
    ),
    CHECK (
        (take_profit_status = 'known' AND take_profit_value IS NOT NULL AND length(take_profit_value) > 0
         AND take_profit_value NOT GLOB '*[^0-9.-]*' AND take_profit_value NOT IN ('-', '.', '-.')
         AND take_profit_reason IS NULL)
        OR (take_profit_status IN ('not_applicable', 'unknown') AND take_profit_value IS NULL
         AND take_profit_reason IS NOT NULL AND length(trim(take_profit_reason)) > 0)
    ),
    FOREIGN KEY (first_run_id) REFERENCES strategy_runs(run_id)
);

CREATE INDEX idx_strategy_decisions_lookup
    ON strategy_decisions (strategy_id, instrument, decision_time, signal_id);
CREATE INDEX idx_strategy_decisions_run
    ON strategy_decisions (first_run_id, decision_time, signal_id);

CREATE TRIGGER trg_strategy_decisions_no_update
BEFORE UPDATE ON strategy_decisions
BEGIN
    SELECT RAISE(ABORT, 'strategy_decisions is append-only');
END;

CREATE TRIGGER trg_strategy_decisions_no_delete
BEFORE DELETE ON strategy_decisions
BEGIN
    SELECT RAISE(ABORT, 'strategy_decisions is append-only');
END;

CREATE TRIGGER trg_strategy_decisions_no_replace
BEFORE INSERT ON strategy_decisions
WHEN EXISTS (SELECT 1 FROM strategy_decisions WHERE signal_id = NEW.signal_id)
  OR EXISTS (SELECT 1 FROM strategy_decisions WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'strategy_decisions is append-only');
END;

-- ---------------------------------------------------------------------------
-- 5. strategy_account_decisions (one row per (signal_id, account_id, trial_hash_sha256))
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_account_decisions (
    signal_id                 TEXT NOT NULL,
    account_id                TEXT NOT NULL CHECK (length(trim(account_id)) > 0),
    trial_hash_sha256         TEXT NOT NULL,
    first_run_id              TEXT NOT NULL,
    reversal_id               TEXT NOT NULL CHECK (length(trim(reversal_id)) > 0),
    account_currency          TEXT NOT NULL CHECK (length(trim(account_currency)) > 0),
    account_eval_time         TEXT NOT NULL CHECK (length(trim(account_eval_time)) > 0),
    requires_closed_signal_id TEXT,
    data_origin               TEXT NOT NULL CHECK (data_origin IN (
                                  'official_schema_sample',
                                  'reconstructed_historical',
                                  'forward_recorded',
                                  'synthetic_fixture'
                              )),
    event_decision            TEXT NOT NULL CHECK (event_decision IN ('CLEAR', 'WARNING', 'LOCKOUT')),
    risk_decision             TEXT NOT NULL CHECK (risk_decision IN ('ALLOW', 'REDUCE', 'REJECT', 'HALT')),
    cost_accepted             INTEGER CHECK (cost_accepted IS NULL OR cost_accepted IN (0, 1)),
    spread_cost               TEXT,
    spread_cost_status        TEXT NOT NULL CHECK (spread_cost_status IN ('known', 'not_applicable', 'unknown')),
    spread_cost_reason        TEXT,
    slippage_cost             TEXT,
    slippage_cost_status      TEXT NOT NULL CHECK (slippage_cost_status IN ('known', 'not_applicable', 'unknown')),
    slippage_cost_reason      TEXT,
    commission_cost           TEXT,
    commission_cost_status    TEXT NOT NULL CHECK (commission_cost_status IN ('known', 'not_applicable', 'unknown')),
    commission_cost_reason    TEXT,
    swap_cost                 TEXT,
    swap_cost_status          TEXT NOT NULL CHECK (swap_cost_status IN ('known', 'not_applicable', 'unknown')),
    swap_cost_reason          TEXT,
    total_cost                TEXT,
    total_cost_status         TEXT NOT NULL CHECK (total_cost_status IN ('known', 'not_applicable', 'unknown')),
    total_cost_reason         TEXT,
    cost_atr_ratio            TEXT,
    cost_atr_ratio_status     TEXT NOT NULL CHECK (cost_atr_ratio_status IN ('known', 'not_applicable', 'unknown')),
    cost_atr_ratio_reason     TEXT,
    lot_size                  TEXT,
    lot_size_status           TEXT NOT NULL CHECK (lot_size_status IN ('known', 'not_applicable', 'unknown')),
    lot_size_reason           TEXT,
    margin_required           TEXT,
    margin_required_status    TEXT NOT NULL CHECK (margin_required_status IN ('known', 'not_applicable', 'unknown')),
    margin_required_reason    TEXT,
    planned_risk              TEXT,
    planned_risk_status       TEXT NOT NULL CHECK (planned_risk_status IN ('known', 'not_applicable', 'unknown')),
    planned_risk_reason       TEXT,
    stressed_risk             TEXT,
    stressed_risk_status      TEXT NOT NULL CHECK (stressed_risk_status IN ('known', 'not_applicable', 'unknown')),
    stressed_risk_reason      TEXT,
    portfolio_risk            TEXT,
    portfolio_risk_status     TEXT NOT NULL CHECK (portfolio_risk_status IN ('known', 'not_applicable', 'unknown')),
    portfolio_risk_reason     TEXT,
    net_tp                    TEXT,
    net_tp_status             TEXT NOT NULL CHECK (net_tp_status IN ('known', 'not_applicable', 'unknown')),
    net_tp_reason             TEXT,
    net_rr                    TEXT,
    net_rr_status             TEXT NOT NULL CHECK (net_rr_status IN ('known', 'not_applicable', 'unknown')),
    net_rr_reason             TEXT,
    reason_codes_json         TEXT NOT NULL CHECK (length(trim(reason_codes_json)) > 0),
    reasons_json              TEXT NOT NULL CHECK (length(trim(reasons_json)) > 0),
    account_quote_json        TEXT,
    fx_conversion_quote_json  TEXT,
    signal_card_json          TEXT,
    proposal_json             TEXT,
    payload_json              TEXT NOT NULL CHECK (length(trim(payload_json)) > 0),
    payload_hash_sha256       TEXT NOT NULL CHECK (length(payload_hash_sha256) = 64),
    recorded_at               TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    PRIMARY KEY (signal_id, account_id, trial_hash_sha256),
    CHECK (
        (spread_cost_status = 'known' AND spread_cost IS NOT NULL AND length(spread_cost) > 0
         AND spread_cost NOT GLOB '*[^0-9.-]*' AND spread_cost NOT IN ('-', '.', '-.')
         AND spread_cost_reason IS NULL)
        OR (spread_cost_status IN ('not_applicable', 'unknown') AND spread_cost IS NULL
         AND spread_cost_reason IS NOT NULL AND length(trim(spread_cost_reason)) > 0)
    ),
    CHECK (
        (slippage_cost_status = 'known' AND slippage_cost IS NOT NULL AND length(slippage_cost) > 0
         AND slippage_cost NOT GLOB '*[^0-9.-]*' AND slippage_cost NOT IN ('-', '.', '-.')
         AND slippage_cost_reason IS NULL)
        OR (slippage_cost_status IN ('not_applicable', 'unknown') AND slippage_cost IS NULL
         AND slippage_cost_reason IS NOT NULL AND length(trim(slippage_cost_reason)) > 0)
    ),
    CHECK (
        (commission_cost_status = 'known' AND commission_cost IS NOT NULL AND length(commission_cost) > 0
         AND commission_cost NOT GLOB '*[^0-9.-]*' AND commission_cost NOT IN ('-', '.', '-.')
         AND commission_cost_reason IS NULL)
        OR (commission_cost_status IN ('not_applicable', 'unknown') AND commission_cost IS NULL
         AND commission_cost_reason IS NOT NULL AND length(trim(commission_cost_reason)) > 0)
    ),
    CHECK (
        (swap_cost_status = 'known' AND swap_cost IS NOT NULL AND length(swap_cost) > 0
         AND swap_cost NOT GLOB '*[^0-9.-]*' AND swap_cost NOT IN ('-', '.', '-.')
         AND swap_cost_reason IS NULL)
        OR (swap_cost_status IN ('not_applicable', 'unknown') AND swap_cost IS NULL
         AND swap_cost_reason IS NOT NULL AND length(trim(swap_cost_reason)) > 0)
    ),
    CHECK (
        (total_cost_status = 'known' AND total_cost IS NOT NULL AND length(total_cost) > 0
         AND total_cost NOT GLOB '*[^0-9.-]*' AND total_cost NOT IN ('-', '.', '-.')
         AND total_cost_reason IS NULL)
        OR (total_cost_status IN ('not_applicable', 'unknown') AND total_cost IS NULL
         AND total_cost_reason IS NOT NULL AND length(trim(total_cost_reason)) > 0)
    ),
    CHECK (
        (cost_atr_ratio_status = 'known' AND cost_atr_ratio IS NOT NULL AND length(cost_atr_ratio) > 0
         AND cost_atr_ratio NOT GLOB '*[^0-9.-]*' AND cost_atr_ratio NOT IN ('-', '.', '-.')
         AND cost_atr_ratio_reason IS NULL)
        OR (cost_atr_ratio_status IN ('not_applicable', 'unknown') AND cost_atr_ratio IS NULL
         AND cost_atr_ratio_reason IS NOT NULL AND length(trim(cost_atr_ratio_reason)) > 0)
    ),
    CHECK (
        (lot_size_status = 'known' AND lot_size IS NOT NULL AND length(lot_size) > 0
         AND lot_size NOT GLOB '*[^0-9.-]*' AND lot_size NOT IN ('-', '.', '-.')
         AND lot_size_reason IS NULL)
        OR (lot_size_status IN ('not_applicable', 'unknown') AND lot_size IS NULL
         AND lot_size_reason IS NOT NULL AND length(trim(lot_size_reason)) > 0)
    ),
    CHECK (
        (margin_required_status = 'known' AND margin_required IS NOT NULL AND length(margin_required) > 0
         AND margin_required NOT GLOB '*[^0-9.-]*' AND margin_required NOT IN ('-', '.', '-.')
         AND margin_required_reason IS NULL)
        OR (margin_required_status IN ('not_applicable', 'unknown') AND margin_required IS NULL
         AND margin_required_reason IS NOT NULL AND length(trim(margin_required_reason)) > 0)
    ),
    CHECK (
        (planned_risk_status = 'known' AND planned_risk IS NOT NULL AND length(planned_risk) > 0
         AND planned_risk NOT GLOB '*[^0-9.-]*' AND planned_risk NOT IN ('-', '.', '-.')
         AND planned_risk_reason IS NULL)
        OR (planned_risk_status IN ('not_applicable', 'unknown') AND planned_risk IS NULL
         AND planned_risk_reason IS NOT NULL AND length(trim(planned_risk_reason)) > 0)
    ),
    CHECK (
        (stressed_risk_status = 'known' AND stressed_risk IS NOT NULL AND length(stressed_risk) > 0
         AND stressed_risk NOT GLOB '*[^0-9.-]*' AND stressed_risk NOT IN ('-', '.', '-.')
         AND stressed_risk_reason IS NULL)
        OR (stressed_risk_status IN ('not_applicable', 'unknown') AND stressed_risk IS NULL
         AND stressed_risk_reason IS NOT NULL AND length(trim(stressed_risk_reason)) > 0)
    ),
    CHECK (
        (portfolio_risk_status = 'known' AND portfolio_risk IS NOT NULL AND length(portfolio_risk) > 0
         AND portfolio_risk NOT GLOB '*[^0-9.-]*' AND portfolio_risk NOT IN ('-', '.', '-.')
         AND portfolio_risk_reason IS NULL)
        OR (portfolio_risk_status IN ('not_applicable', 'unknown') AND portfolio_risk IS NULL
         AND portfolio_risk_reason IS NOT NULL AND length(trim(portfolio_risk_reason)) > 0)
    ),
    CHECK (
        (net_tp_status = 'known' AND net_tp IS NOT NULL AND length(net_tp) > 0
         AND net_tp NOT GLOB '*[^0-9.-]*' AND net_tp NOT IN ('-', '.', '-.')
         AND net_tp_reason IS NULL)
        OR (net_tp_status IN ('not_applicable', 'unknown') AND net_tp IS NULL
         AND net_tp_reason IS NOT NULL AND length(trim(net_tp_reason)) > 0)
    ),
    CHECK (
        (net_rr_status = 'known' AND net_rr IS NOT NULL AND length(net_rr) > 0
         AND net_rr NOT GLOB '*[^0-9.-]*' AND net_rr NOT IN ('-', '.', '-.')
         AND net_rr_reason IS NULL)
        OR (net_rr_status IN ('not_applicable', 'unknown') AND net_rr IS NULL
         AND net_rr_reason IS NOT NULL AND length(trim(net_rr_reason)) > 0)
    ),
    FOREIGN KEY (signal_id) REFERENCES strategy_decisions(signal_id),
    FOREIGN KEY (trial_hash_sha256) REFERENCES strategy_trials(trial_hash_sha256),
    FOREIGN KEY (first_run_id) REFERENCES strategy_runs(run_id),
    FOREIGN KEY (requires_closed_signal_id) REFERENCES strategy_decisions(signal_id)
);

CREATE INDEX idx_strategy_account_decisions_trial
    ON strategy_account_decisions (trial_hash_sha256, signal_id, account_id);
CREATE INDEX idx_strategy_account_decisions_run
    ON strategy_account_decisions (first_run_id, signal_id, account_id);

CREATE TRIGGER trg_strategy_account_decisions_no_update
BEFORE UPDATE ON strategy_account_decisions
BEGIN
    SELECT RAISE(ABORT, 'strategy_account_decisions is append-only');
END;

CREATE TRIGGER trg_strategy_account_decisions_no_delete
BEFORE DELETE ON strategy_account_decisions
BEGIN
    SELECT RAISE(ABORT, 'strategy_account_decisions is append-only');
END;

CREATE TRIGGER trg_strategy_account_decisions_no_replace
BEFORE INSERT ON strategy_account_decisions
WHEN EXISTS (
         SELECT 1 FROM strategy_account_decisions
         WHERE signal_id = NEW.signal_id
           AND account_id = NEW.account_id
           AND trial_hash_sha256 = NEW.trial_hash_sha256
     )
  OR EXISTS (SELECT 1 FROM strategy_account_decisions WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'strategy_account_decisions is append-only');
END;

-- ---------------------------------------------------------------------------
-- 6. strategy_exit_events (references strategy_decisions; same domain validator as exit_events)
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_exit_events (
    signal_id           TEXT NOT NULL,
    event_seq           INTEGER NOT NULL CHECK (event_seq >= 1),
    event_id            TEXT NOT NULL UNIQUE CHECK (length(trim(event_id)) > 0),
    first_run_id        TEXT,
    contract_version    TEXT NOT NULL CHECK (length(trim(contract_version)) > 0),
    issued_at           TEXT NOT NULL CHECK (length(trim(issued_at)) > 0),
    valid_until         TEXT NOT NULL CHECK (length(trim(valid_until)) > 0),
    reason              TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    event_json          TEXT NOT NULL CHECK (length(trim(event_json)) > 0),
    payload_hash_sha256 TEXT NOT NULL CHECK (length(payload_hash_sha256) = 64),
    received_at         TEXT NOT NULL CHECK (length(trim(received_at)) > 0),
    PRIMARY KEY (signal_id, event_seq),
    FOREIGN KEY (signal_id) REFERENCES strategy_decisions(signal_id),
    FOREIGN KEY (first_run_id) REFERENCES strategy_runs(run_id)
);

CREATE TRIGGER trg_strategy_exit_events_no_update
BEFORE UPDATE ON strategy_exit_events
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_events is append-only');
END;

CREATE TRIGGER trg_strategy_exit_events_no_delete
BEFORE DELETE ON strategy_exit_events
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_events is append-only');
END;

CREATE TRIGGER trg_strategy_exit_events_no_replace
BEFORE INSERT ON strategy_exit_events
WHEN EXISTS (
         SELECT 1 FROM strategy_exit_events
         WHERE signal_id = NEW.signal_id AND event_seq = NEW.event_seq
     )
  OR EXISTS (
         SELECT 1 FROM strategy_exit_events WHERE event_id = NEW.event_id
     )
  OR EXISTS (SELECT 1 FROM strategy_exit_events WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_events is append-only');
END;

-- ---------------------------------------------------------------------------
-- 7. strategy_exit_event_journal (all received deliveries, including rejected/duplicate)
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_exit_event_journal (
    journal_seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id              TEXT REFERENCES strategy_runs(run_id),
    signal_id           TEXT NOT NULL,
    event_id            TEXT NOT NULL,
    event_seq           INTEGER NOT NULL,
    contract_version    TEXT NOT NULL,
    event_json          TEXT NOT NULL,
    payload_hash_sha256 TEXT NOT NULL,
    disposition         TEXT NOT NULL CHECK (disposition IN (
                            'applied',
                            'ignored_duplicate',
                            'not_applicable_position_closed',
                            'rejected')),
    rejection_reason    TEXT CHECK (rejection_reason IS NULL OR rejection_reason IN (
                            'expired',
                            'out_of_sequence',
                            'sequence_conflict',
                            'unknown_signal',
                            'not_yet_valid',
                            'no_position',
                            'event_id_conflict')),
    rejection_expected  INTEGER,
    rejection_actual    INTEGER,
    detail              TEXT NOT NULL,
    received_at         TEXT NOT NULL,
    CHECK ((disposition = 'rejected') = (rejection_reason IS NOT NULL)),
    CHECK (rejection_reason <> 'out_of_sequence'
           OR (rejection_expected IS NOT NULL AND rejection_actual IS NOT NULL))
);

CREATE INDEX idx_strategy_exit_event_journal_signal
    ON strategy_exit_event_journal (signal_id, journal_seq);

CREATE TRIGGER trg_strategy_exit_event_journal_no_update
BEFORE UPDATE ON strategy_exit_event_journal
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_event_journal is append-only');
END;

CREATE TRIGGER trg_strategy_exit_event_journal_no_delete
BEFORE DELETE ON strategy_exit_event_journal
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_event_journal is append-only');
END;

CREATE TRIGGER trg_strategy_exit_event_journal_no_replace
BEFORE INSERT ON strategy_exit_event_journal
WHEN NEW.journal_seq IS NOT NULL
 AND EXISTS (
     SELECT 1 FROM strategy_exit_event_journal
     WHERE journal_seq = NEW.journal_seq
 )
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_event_journal is append-only');
END;

-- ---------------------------------------------------------------------------
-- 8. strategy_exit_event_failures (D-2 / K-55 failure records)
-- ---------------------------------------------------------------------------
CREATE TABLE strategy_exit_event_failures (
    prior_signal_id            TEXT NOT NULL,
    new_signal_id              TEXT NOT NULL,
    first_run_id               TEXT NOT NULL,
    reason                     TEXT NOT NULL CHECK (reason IN (
                                   'failed_timeout_within_24h',
                                   'failed_timeout_passed'
                               )),
    prior_timeout_utc          TEXT NOT NULL CHECK (length(trim(prior_timeout_utc)) > 0),
    remaining_seconds_at_issue INTEGER NOT NULL,
    issued_at                  TEXT NOT NULL CHECK (length(trim(issued_at)) > 0),
    payload_json               TEXT NOT NULL CHECK (length(trim(payload_json)) > 0),
    payload_hash_sha256        TEXT NOT NULL CHECK (length(payload_hash_sha256) = 64),
    recorded_at                TEXT NOT NULL CHECK (length(trim(recorded_at)) > 0),
    PRIMARY KEY (prior_signal_id, new_signal_id),
    FOREIGN KEY (prior_signal_id) REFERENCES strategy_decisions(signal_id),
    FOREIGN KEY (new_signal_id) REFERENCES strategy_decisions(signal_id),
    FOREIGN KEY (first_run_id) REFERENCES strategy_runs(run_id)
);

CREATE INDEX idx_strategy_exit_event_failures_new
    ON strategy_exit_event_failures (new_signal_id);

CREATE TRIGGER trg_strategy_exit_event_failures_no_update
BEFORE UPDATE ON strategy_exit_event_failures
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_event_failures is append-only');
END;

CREATE TRIGGER trg_strategy_exit_event_failures_no_delete
BEFORE DELETE ON strategy_exit_event_failures
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_event_failures is append-only');
END;

CREATE TRIGGER trg_strategy_exit_event_failures_no_replace
BEFORE INSERT ON strategy_exit_event_failures
WHEN EXISTS (
         SELECT 1 FROM strategy_exit_event_failures
         WHERE prior_signal_id = NEW.prior_signal_id
           AND new_signal_id = NEW.new_signal_id
     )
  OR EXISTS (SELECT 1 FROM strategy_exit_event_failures WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'strategy_exit_event_failures is append-only');
END;
