CREATE TABLE listing (
    listing_id    TEXT PRIMARY KEY,
    instrument_id TEXT NOT NULL REFERENCES instrument(instrument_id),
    venue_id      TEXT NOT NULL
);
