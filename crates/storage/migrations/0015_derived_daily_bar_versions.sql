-- P0A-24 (A-06, P0A-21-A5, P0A-21-A7, P0A-21-A9, K-44, K-46, K-53):
-- Rebuild derived_daily_bars (and its child link table) to add calendar identity
-- (`calendar_version`, `calendar_sha256`, no DEFAULT on key columns per P0A-18-A3),
-- include `calendar_sha256` in the first-version unique index and BEFORE INSERT trigger,
-- allow `INVALID` in `data_quality`, and require `quality_reason` exclusively for `INVALID`.
--
-- Rows migrated from schema 14 receive explicit sentinel values (`unknown`, `unknown`)
-- so they are never returned when callers query a known calendar or `not_applicable`.
-- Migration 0014 is untouched. Runs inside migrations.rs IMMEDIATE tx with foreign_keys = ON.

DROP VIEW derived_daily_bars_current;

DROP TRIGGER trg_derived_daily_bars_no_update;
DROP TRIGGER trg_derived_daily_bars_no_delete;
DROP TRIGGER trg_derived_daily_bars_no_replace;

DROP TRIGGER trg_derived_daily_bar_inputs_no_update;
DROP TRIGGER trg_derived_daily_bar_inputs_no_delete;
DROP TRIGGER trg_derived_daily_bar_inputs_no_replace;

CREATE TABLE derived_daily_bars_new (
    derived_bar_id        INTEGER PRIMARY KEY AUTOINCREMENT,
    corrects              INTEGER UNIQUE REFERENCES derived_daily_bars_new(derived_bar_id),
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
    calendar_version      TEXT NOT NULL CHECK (length(trim(calendar_version)) > 0),
    calendar_sha256       TEXT NOT NULL CHECK (length(trim(calendar_sha256)) > 0),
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
        data_quality IN ('FRESH', 'GAP', 'INVALID')
    ),
    quality_reason        TEXT,
    input_bar_count       INTEGER NOT NULL CHECK (input_bar_count >= 1),
    expected_slot_count   INTEGER NOT NULL CHECK (expected_slot_count >= 1),
    missing_hours_json    TEXT NOT NULL,
    gap_basis             TEXT,
    input_hash_sha256     TEXT NOT NULL,
    received_at           TEXT NOT NULL,
    available_at          TEXT NOT NULL,
    recorded_at           TEXT NOT NULL,
    CHECK (
        (data_quality = 'INVALID' AND quality_reason IS NOT NULL AND length(trim(quality_reason)) > 0)
        OR (data_quality IN ('FRESH', 'GAP') AND quality_reason IS NULL)
    ),
    CHECK (
        (calendar_sha256 = 'not_applicable' AND calendar_version = 'not_applicable')
        OR (calendar_sha256 = 'unknown' AND calendar_version = 'unknown')
        OR (calendar_sha256 NOT IN ('not_applicable', 'unknown')
            AND calendar_version NOT IN ('not_applicable', 'unknown'))
    ),
    FOREIGN KEY (listing_id) REFERENCES listings(listing_id)
);

-- Copy in derived_bar_id ASC order so self-referencing `corrects` parents exist first.
INSERT INTO derived_daily_bars_new (
    derived_bar_id,
    corrects,
    listing_id,
    trade_date,
    period_start,
    period_end,
    price_basis,
    day_boundary_utc,
    weekend_rule,
    algorithm_version,
    calendar_version,
    calendar_sha256,
    open,
    high,
    low,
    close,
    volume,
    volume_kind,
    null_reasons_json,
    data_quality,
    quality_reason,
    input_bar_count,
    expected_slot_count,
    missing_hours_json,
    gap_basis,
    input_hash_sha256,
    received_at,
    available_at,
    recorded_at
)
SELECT
    derived_bar_id,
    corrects,
    listing_id,
    trade_date,
    period_start,
    period_end,
    price_basis,
    day_boundary_utc,
    weekend_rule,
    algorithm_version,
    'unknown',
    'unknown',
    open,
    high,
    low,
    close,
    volume,
    volume_kind,
    null_reasons_json,
    data_quality,
    NULL,
    input_bar_count,
    expected_slot_count,
    missing_hours_json,
    gap_basis,
    input_hash_sha256,
    received_at,
    available_at,
    recorded_at
FROM derived_daily_bars
ORDER BY derived_bar_id ASC;

CREATE TABLE derived_daily_bar_inputs_new (
    derived_bar_id       INTEGER NOT NULL,
    input_observation_id INTEGER NOT NULL,
    PRIMARY KEY (derived_bar_id, input_observation_id),
    FOREIGN KEY (derived_bar_id) REFERENCES derived_daily_bars_new(derived_bar_id),
    FOREIGN KEY (input_observation_id) REFERENCES intraday_bars(observation_id)
);

INSERT INTO derived_daily_bar_inputs_new (derived_bar_id, input_observation_id)
SELECT derived_bar_id, input_observation_id
FROM derived_daily_bar_inputs;

DROP TABLE derived_daily_bar_inputs;
DROP TABLE derived_daily_bars;

ALTER TABLE derived_daily_bars_new RENAME TO derived_daily_bars;
ALTER TABLE derived_daily_bar_inputs_new RENAME TO derived_daily_bar_inputs;

CREATE UNIQUE INDEX idx_derived_daily_bars_first
    ON derived_daily_bars (
        listing_id,
        trade_date,
        price_basis,
        day_boundary_utc,
        weekend_rule,
        algorithm_version,
        calendar_sha256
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
        calendar_sha256,
        derived_bar_id
    );

CREATE INDEX idx_derived_daily_bar_inputs_obs
    ON derived_daily_bar_inputs (input_observation_id);

CREATE VIEW derived_daily_bars_current AS
SELECT * FROM derived_daily_bars AS b
WHERE NOT EXISTS (
    SELECT 1 FROM derived_daily_bars AS c WHERE c.corrects = b.derived_bar_id
);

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
           AND calendar_sha256 = NEW.calendar_sha256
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
