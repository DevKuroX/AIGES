-- P0A-21 (A-06, FR-DATA-03, FR-DATA-06, OD-01, K-11, K-25, K-26, K-27):
-- Append-only tables for derived daily bars aggregated from H1 observations and their
-- links back to every contributing H1 `observation_id`.
--
-- Append-only trigger invariants (per P0A-18-audit.md Bab 5):
-- - No key column declares a DEFAULT value (defaults apply after BEFORE INSERT triggers).
-- - `derived_daily_bars` has `INTEGER PRIMARY KEY` (`derived_bar_id`), UNIQUE `corrects`,
--   and partial UNIQUE index `idx_derived_daily_bars_first`; its BEFORE INSERT trigger checks
--   all three.
-- - `derived_daily_bar_inputs` has composite PK `(derived_bar_id, input_observation_id)`
--   without `INTEGER PRIMARY KEY`; its BEFORE INSERT trigger checks both the composite PK
--   AND hidden `rowid` (`P0A-18-A1`).

CREATE TABLE derived_daily_bars (
    derived_bar_id        INTEGER PRIMARY KEY AUTOINCREMENT,
    corrects              INTEGER UNIQUE REFERENCES derived_daily_bars(derived_bar_id),
    listing_id            TEXT NOT NULL,
    trade_date            TEXT NOT NULL,
    period_start          TEXT NOT NULL,
    period_end            TEXT NOT NULL,
    price_basis           TEXT NOT NULL CHECK (
        price_basis IN ('bid', 'ask', 'mid', 'last', 'trade')
    ),
    day_boundary_utc      TEXT NOT NULL,
    weekend_rule          TEXT NOT NULL CHECK (
        weekend_rule IN ('merge_sunday_into_monday', 'calendar_day')
    ),
    algorithm_version     TEXT NOT NULL,
    open                  TEXT,
    high                  TEXT,
    low                   TEXT,
    close                 TEXT,
    volume                TEXT,
    volume_kind           TEXT CHECK (
        volume_kind IS NULL OR volume_kind IN ('exchange', 'tick', 'turnover')
    ),
    null_reasons_json     TEXT NOT NULL,
    data_quality          TEXT NOT NULL CHECK (
        data_quality IN ('FRESH', 'GAP')
    ),
    input_bar_count       INTEGER NOT NULL CHECK (input_bar_count >= 1),
    expected_slot_count   INTEGER NOT NULL CHECK (expected_slot_count >= 1),
    missing_hours_json    TEXT NOT NULL,
    gap_basis             TEXT,
    input_hash_sha256     TEXT NOT NULL,
    received_at           TEXT NOT NULL,
    available_at          TEXT NOT NULL,
    recorded_at           TEXT NOT NULL,
    FOREIGN KEY (listing_id) REFERENCES listings(listing_id)
);

CREATE UNIQUE INDEX idx_derived_daily_bars_first
    ON derived_daily_bars (
        listing_id,
        trade_date,
        price_basis,
        day_boundary_utc,
        weekend_rule,
        algorithm_version
    )
    WHERE corrects IS NULL;

CREATE INDEX idx_derived_daily_bars_lookup
    ON derived_daily_bars (
        listing_id,
        trade_date,
        price_basis,
        day_boundary_utc,
        weekend_rule,
        algorithm_version,
        derived_bar_id
    );

CREATE VIEW derived_daily_bars_current AS
SELECT * FROM derived_daily_bars AS b
WHERE NOT EXISTS (
    SELECT 1 FROM derived_daily_bars AS c WHERE c.corrects = b.derived_bar_id
);

CREATE TABLE derived_daily_bar_inputs (
    derived_bar_id       INTEGER NOT NULL,
    input_observation_id INTEGER NOT NULL,
    PRIMARY KEY (derived_bar_id, input_observation_id),
    FOREIGN KEY (derived_bar_id) REFERENCES derived_daily_bars(derived_bar_id),
    FOREIGN KEY (input_observation_id) REFERENCES intraday_bars(observation_id)
);

CREATE INDEX idx_derived_daily_bar_inputs_obs
    ON derived_daily_bar_inputs (input_observation_id);

-- Append-only triggers: derived_daily_bars
CREATE TRIGGER trg_derived_daily_bars_no_update
BEFORE UPDATE ON derived_daily_bars
BEGIN
    SELECT RAISE(ABORT, 'derived_daily_bars is append-only');
END;

CREATE TRIGGER trg_derived_daily_bars_no_delete
BEFORE DELETE ON derived_daily_bars
BEGIN
    SELECT RAISE(ABORT, 'derived_daily_bars is append-only');
END;

CREATE TRIGGER trg_derived_daily_bars_no_replace
BEFORE INSERT ON derived_daily_bars
WHEN (NEW.derived_bar_id IS NOT NULL AND EXISTS (
         SELECT 1 FROM derived_daily_bars WHERE derived_bar_id = NEW.derived_bar_id
     ))
  OR (NEW.corrects IS NOT NULL AND EXISTS (
         SELECT 1 FROM derived_daily_bars WHERE corrects = NEW.corrects
     ))
  OR (NEW.corrects IS NULL AND EXISTS (
         SELECT 1 FROM derived_daily_bars
         WHERE corrects IS NULL
           AND listing_id = NEW.listing_id
           AND trade_date = NEW.trade_date
           AND price_basis = NEW.price_basis
           AND day_boundary_utc = NEW.day_boundary_utc
           AND weekend_rule = NEW.weekend_rule
           AND algorithm_version = NEW.algorithm_version
     ))
BEGIN
    SELECT RAISE(ABORT, 'derived_daily_bars is append-only');
END;

-- Append-only triggers: derived_daily_bar_inputs
CREATE TRIGGER trg_derived_daily_bar_inputs_no_update
BEFORE UPDATE ON derived_daily_bar_inputs
BEGIN
    SELECT RAISE(ABORT, 'derived_daily_bar_inputs is append-only');
END;

CREATE TRIGGER trg_derived_daily_bar_inputs_no_delete
BEFORE DELETE ON derived_daily_bar_inputs
BEGIN
    SELECT RAISE(ABORT, 'derived_daily_bar_inputs is append-only');
END;

CREATE TRIGGER trg_derived_daily_bar_inputs_no_replace
BEFORE INSERT ON derived_daily_bar_inputs
WHEN EXISTS (
         SELECT 1 FROM derived_daily_bar_inputs
         WHERE derived_bar_id = NEW.derived_bar_id
           AND input_observation_id = NEW.input_observation_id
     )
  OR EXISTS (
         SELECT 1 FROM derived_daily_bar_inputs WHERE rowid = NEW.rowid
     )
BEGIN
    SELECT RAISE(ABORT, 'derived_daily_bar_inputs is append-only');
END;
