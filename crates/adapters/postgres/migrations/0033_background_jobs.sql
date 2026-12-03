-- Background jobs (decision 0057, specs/tla/BackgroundJobs.tla): queued by apps and people, delivered to each
-- project's production by its server's agent. Deliveries are claimed with FOR UPDATE SKIP LOCKED; a project is
-- held to the most jobs it may have waiting under an advisory lock on the project. Done and dead jobs are deleted
-- once kept long enough.
CREATE TABLE background_jobs (
    seq bigserial UNIQUE,
    id text PRIMARY KEY,
    team text NOT NULL,
    project text NOT NULL,
    path text NOT NULL,
    payload text NOT NULL,
    created_at bigint NOT NULL,
    -- waiting (due), delivering (holder, lease_until), done or dead (settled_at).
    state text NOT NULL,
    due bigint,
    holder text,
    lease_until bigint,
    settled_at bigint,
    attempts integer NOT NULL,
    max_attempts integer NOT NULL,
    -- The last delivery: when, which attempt, and the app's status, or why there was none.
    last_at bigint,
    last_attempt integer,
    last_status integer,
    last_why text
);

CREATE INDEX background_jobs_open ON background_jobs (project, due) WHERE state IN ('waiting', 'delivering');
CREATE INDEX background_jobs_listed ON background_jobs (project, seq DESC);
CREATE INDEX background_jobs_settled ON background_jobs (settled_at) WHERE state IN ('done', 'dead');
