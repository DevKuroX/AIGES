-- 0002 venue trading calendars (T0-14, G-06, ARCHITECTURE Bab 10.4, FR-EVENT-01/07/08).
--
-- Market Clock computes Availability per listing from a venue calendar stored in the
-- database, never from dates hardcoded in code. Each calendar version carries explicit
-- provenance: source, version, validity window, and recorded_at. Calendar days store
-- availability (OPEN/CLOSED/HOLIDAY/...) and optional trading sessions.
--
-- Official calendar sources per market are OD-06 (still open). The only calendar seeded
-- here is the legacy IDX weekday/holiday rule moved verbatim out of code: the three
-- dates that used to live in `is_idx_trading_day` (2020-01-01, 2021-01-01, 2021-02-12)
-- plus the Mon-Fri open / Sat-Sun closed rule. It is explicitly labeled
-- `legacy_hardcoded_unverified` and is NOT an official exchange calendar; no new holiday
-- dates are invented. When no calendar covers a venue/date, Market Clock reports
-- `deferred_no_provider` and leaves availability None (never OPEN).

CREATE TABLE venue_calendars (
    calendar_id      TEXT PRIMARY KEY,
    venue_id         TEXT NOT NULL,
    calendar_version TEXT NOT NULL,
    source           TEXT NOT NULL,
    source_status    TEXT NOT NULL,
    valid_from       TEXT NOT NULL,
    valid_to         TEXT NOT NULL,
    recorded_at      TEXT NOT NULL,
    UNIQUE (venue_id, calendar_version)
);

CREATE INDEX idx_venue_calendars_venue_window
    ON venue_calendars(venue_id, valid_from, valid_to);

CREATE TABLE venue_calendar_days (
    calendar_id    TEXT NOT NULL,
    calendar_date  TEXT NOT NULL,
    availability   TEXT NOT NULL CHECK (availability IN (
        'OPEN', 'CLOSED', 'HOLIDAY', 'HALT_SUSPENDED', 'MAINTENANCE', 'REOPENING'
    )),
    note           TEXT,
    PRIMARY KEY (calendar_id, calendar_date),
    FOREIGN KEY (calendar_id) REFERENCES venue_calendars(calendar_id)
);

CREATE TABLE venue_calendar_sessions (
    calendar_id       TEXT NOT NULL,
    calendar_date     TEXT NOT NULL,
    session_sequence  INTEGER NOT NULL,
    open_time_local   TEXT NOT NULL,
    close_time_local  TEXT NOT NULL,
    timezone          TEXT NOT NULL,
    PRIMARY KEY (calendar_id, calendar_date, session_sequence),
    FOREIGN KEY (calendar_id, calendar_date)
        REFERENCES venue_calendar_days(calendar_id, calendar_date)
);

INSERT INTO venue_calendars
    (calendar_id, venue_id, calendar_version, source, source_status,
     valid_from, valid_to, recorded_at)
VALUES
    ('legacy-idx-calendar-v0', 'IDX', 'legacy-idx-calendar-v0',
     'legacy_hardcoded_unverified', 'legacy_hardcoded_unverified',
     '2020-01-01', '2021-12-31', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

WITH RECURSIVE dates(calendar_date) AS (
    SELECT '2020-01-01'
    UNION ALL
    SELECT date(calendar_date, '+1 day') FROM dates WHERE calendar_date < '2021-12-31'
)
INSERT INTO venue_calendar_days (calendar_id, calendar_date, availability, note)
SELECT
    'legacy-idx-calendar-v0',
    calendar_date,
    CASE
        WHEN strftime('%w', calendar_date) IN ('0', '6') THEN 'CLOSED'
        WHEN calendar_date IN ('2020-01-01', '2021-01-01', '2021-02-12') THEN 'HOLIDAY'
        ELSE 'OPEN'
    END,
    CASE
        WHEN calendar_date IN ('2020-01-01', '2021-01-01', '2021-02-12')
            THEN 'legacy_hardcoded_unverified'
        WHEN strftime('%w', calendar_date) IN ('0', '6')
            THEN 'weekend'
        ELSE 'legacy_weekday_rule_unverified'
    END
FROM dates;
