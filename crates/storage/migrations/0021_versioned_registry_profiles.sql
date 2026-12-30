-- P0A-07 (A-09, FR-RESEARCH-01, FR-EVIDENCE-02, D1-D5 Opsi A):
-- Append-only versioned registry and market profile storage.
--
-- Append-only trigger invariants (per P0A-18-audit.md Bab 5):
-- - No key column declares a DEFAULT value.
-- - Both tables have INTEGER PRIMARY KEY plus a UNIQUE key and hidden `rowid`;
--   the BEFORE INSERT `no_replace` trigger checks the primary key, the UNIQUE key,
--   and `rowid`, so `INSERT OR REPLACE` is rejected even without `recursive_triggers`.
-- - BEFORE UPDATE and BEFORE DELETE reject mutation and deletion.
-- - A BEFORE INSERT overlap trigger rejects overlapping `[valid_from, valid_to)`
--   intervals for the same `listing_id`.

CREATE TABLE listing_registry_versions (
    registry_version_id       INTEGER PRIMARY KEY AUTOINCREMENT,
    listing_id                TEXT NOT NULL,
    canonical_instrument_id   TEXT NOT NULL,
    market_class              TEXT NOT NULL,
    venue_id                  TEXT NOT NULL,
    provider_id               TEXT NOT NULL,
    symbol                    TEXT NOT NULL,
    contract_type             TEXT NOT NULL,
    base_currency             TEXT NOT NULL,
    quote_currency            TEXT NOT NULL,
    price_currency            TEXT NOT NULL,
    settlement_currency       TEXT NOT NULL,
    profile_version           TEXT NOT NULL,
    spec_sha256               TEXT NOT NULL,
    source                    TEXT NOT NULL,
    origin_mode               TEXT NOT NULL CHECK (
        origin_mode IN ('observed_point_in_time', 'retrospective_static_assumption')
    ),
    observed_at               TEXT NOT NULL,
    recorded_at               TEXT NOT NULL,
    valid_from                TEXT NOT NULL,
    valid_to                  TEXT,
    payload_json              TEXT NOT NULL,
    UNIQUE (listing_id, profile_version, valid_from),
    FOREIGN KEY (listing_id) REFERENCES listings(listing_id)
);

CREATE INDEX idx_listing_registry_versions_lookup
    ON listing_registry_versions (listing_id, valid_from);

CREATE TABLE market_profile_versions (
    market_profile_version_id INTEGER PRIMARY KEY AUTOINCREMENT,
    listing_id                TEXT NOT NULL,
    profile_version           TEXT NOT NULL,
    contract_size             TEXT NOT NULL,
    lot_min                   TEXT NOT NULL,
    lot_step                  TEXT NOT NULL,
    lot_max                   TEXT,
    min_notional              TEXT,
    point_digits              INTEGER,
    tick_tiers_json           TEXT NOT NULL,
    session_timezone          TEXT NOT NULL,
    calendar_venue_id         TEXT NOT NULL,
    daily_price_limit_pct     TEXT,
    origin_mode               TEXT NOT NULL CHECK (
        origin_mode IN ('observed_point_in_time', 'retrospective_static_assumption')
    ),
    observed_at               TEXT NOT NULL,
    recorded_at               TEXT NOT NULL,
    valid_from                TEXT NOT NULL,
    valid_to                  TEXT,
    spec_sha256               TEXT NOT NULL,
    payload_json              TEXT NOT NULL,
    UNIQUE (listing_id, profile_version, valid_from),
    FOREIGN KEY (listing_id) REFERENCES listings(listing_id)
);

CREATE INDEX idx_market_profile_versions_lookup
    ON market_profile_versions (listing_id, valid_from);

-- Append-only triggers: listing_registry_versions
CREATE TRIGGER trg_listing_registry_versions_no_update
BEFORE UPDATE ON listing_registry_versions
BEGIN
    SELECT RAISE(ABORT, 'listing_registry_versions is append-only');
END;

CREATE TRIGGER trg_listing_registry_versions_no_delete
BEFORE DELETE ON listing_registry_versions
BEGIN
    SELECT RAISE(ABORT, 'listing_registry_versions is append-only');
END;

CREATE TRIGGER trg_listing_registry_versions_no_replace
BEFORE INSERT ON listing_registry_versions
WHEN (NEW.registry_version_id IS NOT NULL AND EXISTS (
         SELECT 1 FROM listing_registry_versions
         WHERE registry_version_id = NEW.registry_version_id
     ))
  OR EXISTS (
         SELECT 1 FROM listing_registry_versions
         WHERE listing_id = NEW.listing_id
           AND profile_version = NEW.profile_version
           AND valid_from = NEW.valid_from
     )
  OR EXISTS (
         SELECT 1 FROM listing_registry_versions WHERE rowid = NEW.rowid
     )
BEGIN
    SELECT RAISE(ABORT, 'listing_registry_versions is append-only');
END;

CREATE TRIGGER trg_listing_registry_versions_no_overlap
BEFORE INSERT ON listing_registry_versions
WHEN EXISTS (
    SELECT 1 FROM listing_registry_versions AS p
    WHERE p.listing_id = NEW.listing_id
      AND NOT (
          p.listing_id = NEW.listing_id
          AND p.profile_version = NEW.profile_version
          AND p.valid_from = NEW.valid_from
      )
      AND p.valid_from < COALESCE(NEW.valid_to, '9999-12-31T23:59:59.999999999Z')
      AND NEW.valid_from < COALESCE(p.valid_to, '9999-12-31T23:59:59.999999999Z')
)
BEGIN
    SELECT RAISE(ABORT, 'listing_registry_versions intervals must not overlap for one listing');
END;

-- Append-only triggers: market_profile_versions
CREATE TRIGGER trg_market_profile_versions_no_update
BEFORE UPDATE ON market_profile_versions
BEGIN
    SELECT RAISE(ABORT, 'market_profile_versions is append-only');
END;

CREATE TRIGGER trg_market_profile_versions_no_delete
BEFORE DELETE ON market_profile_versions
BEGIN
    SELECT RAISE(ABORT, 'market_profile_versions is append-only');
END;

CREATE TRIGGER trg_market_profile_versions_no_replace
BEFORE INSERT ON market_profile_versions
WHEN (NEW.market_profile_version_id IS NOT NULL AND EXISTS (
         SELECT 1 FROM market_profile_versions
         WHERE market_profile_version_id = NEW.market_profile_version_id
     ))
  OR EXISTS (
         SELECT 1 FROM market_profile_versions
         WHERE listing_id = NEW.listing_id
           AND profile_version = NEW.profile_version
           AND valid_from = NEW.valid_from
     )
  OR EXISTS (
         SELECT 1 FROM market_profile_versions WHERE rowid = NEW.rowid
     )
BEGIN
    SELECT RAISE(ABORT, 'market_profile_versions is append-only');
END;

CREATE TRIGGER trg_market_profile_versions_no_overlap
BEFORE INSERT ON market_profile_versions
WHEN EXISTS (
    SELECT 1 FROM market_profile_versions AS p
    WHERE p.listing_id = NEW.listing_id
      AND NOT (
          p.listing_id = NEW.listing_id
          AND p.profile_version = NEW.profile_version
          AND p.valid_from = NEW.valid_from
      )
      AND p.valid_from < COALESCE(NEW.valid_to, '9999-12-31T23:59:59.999999999Z')
      AND NEW.valid_from < COALESCE(p.valid_to, '9999-12-31T23:59:59.999999999Z')
)
BEGIN
    SELECT RAISE(ABORT, 'market_profile_versions intervals must not overlap for one listing');
END;
