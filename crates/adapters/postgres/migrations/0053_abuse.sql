-- Reports of abuse and takedowns (decision 0089). A report made again about the same project for the same reason,
-- while one is open, is counted on that one.
CREATE TABLE abuse_reports (
    id text PRIMARY KEY,
    url text NOT NULL,
    host text NOT NULL,
    project text NOT NULL,
    team text NOT NULL,
    reason text NOT NULL,
    details text NOT NULL,
    contact text,
    reporter text NOT NULL,
    times integer NOT NULL,
    first_at bigint NOT NULL,
    last_at bigint NOT NULL,
    state text NOT NULL
);
CREATE UNIQUE INDEX abuse_reports_open ON abuse_reports (project, reason) WHERE state = 'open';
CREATE INDEX abuse_reports_by_state ON abuse_reports (state, last_at);

-- Each project ever taken down: whether it is down now, and whether the operator restored it, after which the
-- reputation check leaves it alone (specs/tla/Takedown.tla).
CREATE TABLE takedowns (
    project text PRIMARY KEY,
    down boolean NOT NULL,
    cleared boolean NOT NULL,
    taken_by text NOT NULL,
    reason text NOT NULL,
    taken_at bigint NOT NULL
);
CREATE INDEX takedowns_down ON takedowns (taken_at) WHERE down;
