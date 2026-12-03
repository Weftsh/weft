-- Uptime checks of each project's production (decision 0055, specs/tla/Uptime.tla). A row in uptime_checks is a
-- minute claimed (at is null) or checked; a project's rows from more than a day before its newest check are
-- deleted as new ones are written, and its outages thirty days after they end.
CREATE TABLE uptime_checks (
    project text NOT NULL,
    minute bigint NOT NULL,
    at bigint,
    -- The answer's status, or null for no answer, with why.
    status integer,
    why text,
    took_ms bigint,
    PRIMARY KEY (project, minute)
);

-- Where each project's production stands: moved by one check at a time, under an advisory lock on the project.
CREATE TABLE uptime_standing (
    project text PRIMARY KEY,
    down boolean NOT NULL,
    since bigint NOT NULL,
    fails integer NOT NULL,
    failing_since bigint,
    last_minute bigint NOT NULL
);

CREATE TABLE uptime_outages (
    project text NOT NULL,
    started bigint NOT NULL,
    ended bigint,
    reason text NOT NULL,
    PRIMARY KEY (project, started)
);
