CREATE TABLE raw_observation (
    id      INTEGER PRIMARY KEY,
    payload BLOB NOT NULL
);
CREATE TRIGGER raw_observation_no_update BEFORE UPDATE ON raw_observation
BEGIN SELECT RAISE(ABORT, 'raw_observation is append-only'); END;
CREATE TRIGGER raw_observation_no_delete BEFORE DELETE ON raw_observation
BEGIN SELECT RAISE(ABORT, 'raw_observation is append-only'); END;
