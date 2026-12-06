-- Folders uploaded to deploy (decision 0096). One row per upload; `archive` holds the packed folder only for a team
-- with no bucket of its own, and only until its build is over. A deploy marks `deployed` by one compare-and-set.
CREATE TABLE uploads (
    id text PRIMARY KEY,
    team text NOT NULL,
    project text NOT NULL,
    bytes bigint NOT NULL,
    sha256 text NOT NULL,
    place text NOT NULL,
    arrived boolean NOT NULL DEFAULT false,
    deployed text,
    archive bytea,
    created_at bigint NOT NULL
);
CREATE INDEX uploads_by_revision ON uploads (project, deployed);
CREATE INDEX uploads_by_age ON uploads (created_at);
CREATE INDEX uploads_by_team ON uploads (team, created_at);
