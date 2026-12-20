-- 0004 intraday bars and backfill checkpoints (A-06, ARCHITECTURE Bab 7.2, 8.1, ADR-031, ADR-037).
--
-- Stores normalized intraday OHLCV bar observations (e.g. Exness H1 bid/ask bars)
-- with canonical decimal TEXT prices/volumes, UTC ISO-8601 TEXT timestamps, separate
-- `availability` and `data_quality` columns, strict uniqueness per
-- (listing_id, timeframe, period_start, price_basis), and raw_artifacts provenance.
-- Also stores per-page backfill checkpoints for crash-resumable `backfill_provider_bars` jobs.

CREATE TABLE intraday_bars (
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
    availability            TEXT,
    availability_note       TEXT,
    data_quality            TEXT NOT NULL CHECK (
        data_quality IN ('FRESH', 'STALE', 'GAP', 'SUSPECT', 'QUARANTINED')
    ),
    raw_run_id              TEXT NOT NULL,
    raw_artifact_id         TEXT NOT NULL,
    received_at             TEXT NOT NULL,
    source_product          TEXT NOT NULL,
    UNIQUE (listing_id, timeframe, period_start, price_basis),
    FOREIGN KEY (listing_id) REFERENCES listings(listing_id),
    FOREIGN KEY (raw_run_id, raw_artifact_id) REFERENCES raw_artifacts(run_id, artifact_id)
);

CREATE INDEX idx_intraday_bars_lookup
    ON intraday_bars(listing_id, timeframe, period_start, price_basis);

CREATE INDEX idx_intraday_bars_symbol_tf
    ON intraday_bars(symbol, timeframe, period_start);

CREATE TABLE backfill_checkpoints (
    job_id               TEXT PRIMARY KEY,
    provider             TEXT NOT NULL,
    instrument           TEXT NOT NULL,
    timeframe            TEXT NOT NULL,
    next_cursor_utc      TEXT NOT NULL,
    last_bar_utc         TEXT,
    pages_fetched        INTEGER NOT NULL DEFAULT 0,
    requests_made        INTEGER NOT NULL DEFAULT 0,
    rate_limit_429_count INTEGER NOT NULL DEFAULT 0,
    bars_inserted        INTEGER NOT NULL DEFAULT 0,
    quarantine_count     INTEGER NOT NULL DEFAULT 0,
    weekday_gap_count    INTEGER NOT NULL DEFAULT 0,
    weekend_gap_count    INTEGER NOT NULL DEFAULT 0,
    updated_at           TEXT NOT NULL,
    FOREIGN KEY (job_id) REFERENCES jobs(job_id)
);
