-- 0010 job team admission: associate admitted research jobs with their registered team
-- (FR-BOT-04, ROADMAP B-07, batch P0B-11).
-- Migrations 0001-0009 are never modified (ADR-037). Existing rows keep team_id NULL.

ALTER TABLE jobs
    ADD COLUMN team_id TEXT REFERENCES research_teams(team_id);

CREATE INDEX idx_jobs_team_status ON jobs(team_id, status);
