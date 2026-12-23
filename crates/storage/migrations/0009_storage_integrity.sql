-- 0009 evidence and observation integrity (AUD-P0-STORAGE-01/03/04/05/06/09/16/18,
-- AUD-P0-RESEARCH-09/10/11; ARCHITECTURE Bab 7.5, 7.6, 8.1, 8.1a).
--
-- Migrations 0001-0008 are never modified (ADR-037). Every existing row is kept. Tables whose
-- key or CHECK must change are copied into the new shape and renamed inside this one
-- transaction (same method as 0006). Values that were never stored stay NULL (= unknown);
-- nothing is backfilled with a guess.

-- 1. Research/Risk/Event decisions: append-only and content-addressed (FR-SAKSI-06, NFR-05).
-- `evaluated_research_records` keeps exactly one row per signal: the first decision, which is
-- the identity other tables reference. Every distinct decision content of a signal is one row
-- of `research_decision_records`; a ledger row points to the exact record it was built from.
CREATE TABLE research_decision_records (
    record_seq          INTEGER PRIMARY KEY AUTOINCREMENT,
    record_id           TEXT NOT NULL UNIQUE,
    signal_id           TEXT NOT NULL,
    research_decision   TEXT NOT NULL,
    risk_decision       TEXT NOT NULL,
    event_decision      TEXT NOT NULL,
    payload_json        TEXT NOT NULL,
    -- NULL only for rows copied from before 0009 (SQL cannot compute the hash).
    payload_hash_sha256 TEXT,
    -- NULL only for rows copied from before 0009 (the time was not recorded).
    recorded_at         TEXT,
    FOREIGN KEY (signal_id) REFERENCES evaluated_research_records(signal_id)
);

CREATE INDEX idx_research_decision_records_signal
    ON research_decision_records(signal_id, record_seq);

INSERT INTO research_decision_records
    (record_id, signal_id, research_decision, risk_decision, event_decision, payload_json)
SELECT 'legacy:' || signal_id, signal_id, research_decision, risk_decision, event_decision,
       payload_json
FROM evaluated_research_records ORDER BY rowid;

-- NULL for ledger rows written before 0009: the decision may have been overwritten since, so
-- the exact record is unknown and is not claimed.
ALTER TABLE saksi_evidence_ledger
    ADD COLUMN decision_record_id TEXT REFERENCES research_decision_records(record_id);

CREATE TRIGGER trg_evaluated_research_no_update
BEFORE UPDATE ON evaluated_research_records
BEGIN
    SELECT RAISE(ABORT, 'evaluated_research_records is append-only');
END;

CREATE TRIGGER trg_evaluated_research_no_delete
BEFORE DELETE ON evaluated_research_records
BEGIN
    SELECT RAISE(ABORT, 'evaluated_research_records is append-only');
END;

CREATE TRIGGER trg_research_decision_records_no_update
BEFORE UPDATE ON research_decision_records
BEGIN
    SELECT RAISE(ABORT, 'research_decision_records is append-only');
END;

CREATE TRIGGER trg_research_decision_records_no_delete
BEFORE DELETE ON research_decision_records
BEGIN
    SELECT RAISE(ABORT, 'research_decision_records is append-only');
END;

-- 2. Normalized bars: a provider correction is a new row whose `corrects` points to the row it
-- replaces (ARCHITECTURE Bab 7.6). `*_current` is the latest known row of each chain.
CREATE TABLE daily_bars_v2 (
    observation_id      INTEGER PRIMARY KEY AUTOINCREMENT,
    corrects            INTEGER UNIQUE REFERENCES daily_bars_v2(observation_id),
    listing_id          TEXT NOT NULL,
    symbol              TEXT NOT NULL,
    isin                TEXT,
    venue_segment       TEXT NOT NULL,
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
    recorded_at         TEXT NOT NULL
);

INSERT INTO daily_bars_v2
    (listing_id, symbol, isin, venue_segment, trade_date, prev_close, open, high, low, close,
     change, volume, value, frequency, offer, offer_volume, bid, bid_volume, remarks,
     adjustment_basis, availability, availability_note, data_quality, source_product,
     source_file, event_time, source_published_at, received_at, available_at, valid_from,
     valid_to, source_time_raw, recorded_at)
SELECT listing_id, symbol, isin, venue_segment, trade_date, prev_close, open, high, low, close,
     change, volume, value, frequency, offer, offer_volume, bid, bid_volume, remarks,
     adjustment_basis, availability, availability_note, data_quality, source_product,
     source_file, event_time, source_published_at, received_at, available_at, valid_from,
     valid_to, source_time_raw, recorded_at
FROM daily_bars ORDER BY rowid;

DROP TABLE daily_bars;
ALTER TABLE daily_bars_v2 RENAME TO daily_bars;

-- One first observation per listing and day; `listing_id` is part of the identity, so equal
-- symbols of two listings never collapse (FR-DATA-04).
CREATE UNIQUE INDEX idx_daily_bars_first
    ON daily_bars(source_product, trade_date, venue_segment, symbol, listing_id)
    WHERE corrects IS NULL;
CREATE INDEX idx_daily_bars_key
    ON daily_bars(source_product, trade_date, venue_segment, symbol, listing_id, observation_id);
CREATE INDEX idx_daily_bars_symbol_date ON daily_bars(symbol, trade_date);
CREATE INDEX idx_daily_bars_listing_date ON daily_bars(listing_id, trade_date);
CREATE INDEX idx_daily_bars_isin ON daily_bars(isin);

CREATE VIEW daily_bars_current AS
SELECT * FROM daily_bars AS b
WHERE NOT EXISTS (SELECT 1 FROM daily_bars AS c WHERE c.corrects = b.observation_id);

CREATE TRIGGER trg_daily_bars_no_update
BEFORE UPDATE ON daily_bars
BEGIN
    SELECT RAISE(ABORT, 'daily_bars is append-only');
END;

CREATE TRIGGER trg_daily_bars_no_delete
BEFORE DELETE ON daily_bars
BEGIN
    SELECT RAISE(ABORT, 'daily_bars is append-only');
END;

CREATE TABLE index_bars_v2 (
    observation_id      INTEGER PRIMARY KEY AUTOINCREMENT,
    corrects            INTEGER UNIQUE REFERENCES index_bars_v2(observation_id),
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
    recorded_at         TEXT NOT NULL
);

INSERT INTO index_bars_v2
    (listing_id, index_name, trade_date, prev_close, open, high, low, close, change,
     constituent_count, volume, value, frequency, market_cap, source_product, source_file,
     event_time, source_published_at, received_at, available_at, valid_from, valid_to,
     source_time_raw, recorded_at)
SELECT listing_id, index_name, trade_date, prev_close, open, high, low, close, change,
     constituent_count, volume, value, frequency, market_cap, source_product, source_file,
     event_time, source_published_at, received_at, available_at, valid_from, valid_to,
     source_time_raw, recorded_at
FROM index_bars ORDER BY rowid;

DROP TABLE index_bars;
ALTER TABLE index_bars_v2 RENAME TO index_bars;

CREATE UNIQUE INDEX idx_index_bars_first
    ON index_bars(source_product, trade_date, index_name, listing_id)
    WHERE corrects IS NULL;
CREATE INDEX idx_index_bars_key
    ON index_bars(source_product, trade_date, index_name, listing_id, observation_id);

CREATE VIEW index_bars_current AS
SELECT * FROM index_bars AS b
WHERE NOT EXISTS (SELECT 1 FROM index_bars AS c WHERE c.corrects = b.observation_id);

CREATE TRIGGER trg_index_bars_no_update
BEFORE UPDATE ON index_bars
BEGIN
    SELECT RAISE(ABORT, 'index_bars is append-only');
END;

CREATE TRIGGER trg_index_bars_no_delete
BEFORE DELETE ON index_bars
BEGIN
    SELECT RAISE(ABORT, 'index_bars is append-only');
END;

-- Intraday bars additionally gain the timestamps and fields that 0004 had no column for, and
-- a data_quality CHECK equal to the domain contract. 'SUSPECT' is not a domain value; it stays
-- accepted only so that no existing row can be lost by this migration.
CREATE TABLE intraday_bars_v2 (
    observation_id          INTEGER PRIMARY KEY AUTOINCREMENT,
    corrects                INTEGER UNIQUE REFERENCES intraday_bars_v2(observation_id),
    listing_id              TEXT NOT NULL,
    canonical_instrument_id TEXT NOT NULL,
    provider_id             TEXT NOT NULL,
    venue_id                TEXT NOT NULL,
    symbol                  TEXT NOT NULL,
    timeframe               TEXT NOT NULL,
    period_start            TEXT NOT NULL,
    period_end              TEXT NOT NULL,
    price_basis             TEXT NOT NULL CHECK (
        price_basis IN ('bid', 'ask', 'mid', 'last', 'trade')
    ),
    open                    TEXT,
    high                    TEXT,
    low                     TEXT,
    close                   TEXT NOT NULL,
    volume                  TEXT,
    volume_kind             TEXT CHECK (
        volume_kind IS NULL OR volume_kind IN ('exchange', 'tick', 'turnover')
    ),
    turnover                TEXT,
    trade_count             INTEGER,
    availability            TEXT,
    availability_note       TEXT,
    data_quality            TEXT NOT NULL CHECK (
        data_quality IN ('FRESH', 'DELAYED', 'STALE', 'GAP', 'INVALID', 'QUARANTINED',
                         'PROVIDER_UNAVAILABLE', 'SUSPECT')
    ),
    raw_run_id              TEXT NOT NULL,
    raw_artifact_id         TEXT NOT NULL,
    event_time              TEXT,
    source_published_at     TEXT,
    received_at             TEXT NOT NULL,
    available_at            TEXT,
    source_time_raw         TEXT,
    -- NULL only for rows copied from before 0009 (their new columns were never recorded).
    recorded_at             TEXT,
    source_product          TEXT NOT NULL,
    FOREIGN KEY (listing_id) REFERENCES listings(listing_id),
    FOREIGN KEY (raw_run_id, raw_artifact_id) REFERENCES raw_artifacts(run_id, artifact_id)
);

INSERT INTO intraday_bars_v2
    (listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe,
     period_start, period_end, price_basis, open, high, low, close, volume, volume_kind,
     availability, availability_note, data_quality, raw_run_id, raw_artifact_id, received_at,
     source_product)
SELECT listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe,
     period_start, period_end, price_basis, open, high, low, close, volume, volume_kind,
     availability, availability_note, data_quality, raw_run_id, raw_artifact_id, received_at,
     source_product
FROM intraday_bars ORDER BY rowid;

DROP TABLE intraday_bars;
ALTER TABLE intraday_bars_v2 RENAME TO intraday_bars;

CREATE UNIQUE INDEX idx_intraday_bars_first
    ON intraday_bars(listing_id, timeframe, period_start, price_basis)
    WHERE corrects IS NULL;
CREATE INDEX idx_intraday_bars_lookup
    ON intraday_bars(listing_id, timeframe, period_start, price_basis, observation_id);
CREATE INDEX idx_intraday_bars_symbol_tf
    ON intraday_bars(symbol, timeframe, period_start);

CREATE VIEW intraday_bars_current AS
SELECT * FROM intraday_bars AS b
WHERE NOT EXISTS (SELECT 1 FROM intraday_bars AS c WHERE c.corrects = b.observation_id);

CREATE TRIGGER trg_intraday_bars_no_update
BEFORE UPDATE ON intraday_bars
BEGIN
    SELECT RAISE(ABORT, 'intraday_bars is append-only');
END;

CREATE TRIGGER trg_intraday_bars_no_delete
BEFORE DELETE ON intraday_bars
BEGIN
    SELECT RAISE(ABORT, 'intraday_bars is append-only');
END;

-- 3. Ledger references to tick segments (FR-DATA-11): one ledger entry may span several
-- segments, and neither the reference nor the frame index of a referenced segment can go.
DROP TRIGGER trg_block_delete_referenced_tick_segment;

CREATE TABLE ledger_segment_refs_v2 (
    ledger_ref_id TEXT NOT NULL,
    segment_id    TEXT NOT NULL,
    recorded_at   TEXT NOT NULL,
    PRIMARY KEY (ledger_ref_id, segment_id),
    FOREIGN KEY (segment_id) REFERENCES tick_segments(segment_id)
);

INSERT INTO ledger_segment_refs_v2 (ledger_ref_id, segment_id, recorded_at)
SELECT ledger_ref_id, segment_id, recorded_at FROM ledger_segment_refs;

DROP TABLE ledger_segment_refs;
ALTER TABLE ledger_segment_refs_v2 RENAME TO ledger_segment_refs;
CREATE INDEX idx_ledger_segment_refs_segment ON ledger_segment_refs(segment_id);

CREATE TRIGGER trg_ledger_segment_refs_no_update
BEFORE UPDATE ON ledger_segment_refs
BEGIN
    SELECT RAISE(ABORT, 'ledger_segment_refs is append-only');
END;

CREATE TRIGGER trg_ledger_segment_refs_no_delete
BEFORE DELETE ON ledger_segment_refs
BEGIN
    SELECT RAISE(ABORT, 'ledger_segment_refs is append-only');
END;

CREATE TRIGGER trg_block_delete_referenced_tick_segment
BEFORE DELETE ON tick_segments
WHEN EXISTS (SELECT 1 FROM ledger_segment_refs WHERE segment_id = OLD.segment_id)
BEGIN
    SELECT RAISE(ABORT, 'tick segment is referenced by evidence ledger');
END;

CREATE TRIGGER trg_tick_frames_no_update
BEFORE UPDATE ON tick_frames
BEGIN
    SELECT RAISE(ABORT, 'tick_frames is append-only');
END;

CREATE TRIGGER trg_block_delete_referenced_tick_frames
BEFORE DELETE ON tick_frames
WHEN EXISTS (SELECT 1 FROM ledger_segment_refs WHERE segment_id = OLD.segment_id)
BEGIN
    SELECT RAISE(ABORT, 'tick segment is referenced by evidence ledger');
END;

-- 4. Exit event journal: three more recorded rejection reasons.
CREATE TABLE exit_event_journal_v2 (
    journal_seq         INTEGER PRIMARY KEY AUTOINCREMENT,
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

INSERT INTO exit_event_journal_v2
    (journal_seq, signal_id, event_id, event_seq, contract_version, event_json,
     payload_hash_sha256, disposition, rejection_reason, rejection_expected, rejection_actual,
     detail, received_at)
SELECT journal_seq, signal_id, event_id, event_seq, contract_version, event_json,
     payload_hash_sha256, disposition, rejection_reason, rejection_expected, rejection_actual,
     detail, received_at
FROM exit_event_journal ORDER BY journal_seq;

DROP TABLE exit_event_journal;
ALTER TABLE exit_event_journal_v2 RENAME TO exit_event_journal;
CREATE INDEX idx_exit_event_journal_signal
    ON exit_event_journal(signal_id, journal_seq);

CREATE TRIGGER trg_exit_event_journal_no_update
BEFORE UPDATE ON exit_event_journal
BEGIN
    SELECT RAISE(ABORT, 'exit_event_journal is append-only');
END;

CREATE TRIGGER trg_exit_event_journal_no_delete
BEFORE DELETE ON exit_event_journal
BEGIN
    SELECT RAISE(ABORT, 'exit_event_journal is append-only');
END;
