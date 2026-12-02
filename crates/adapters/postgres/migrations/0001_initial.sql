-- The control plane's first schema. Times are milliseconds since the Unix epoch, as the domain counts them.
-- Migrations only ever add (expand); removing what code no longer reads (contract) is a later migration.

CREATE TABLE projects (
    id          text PRIMARY KEY,
    team        text   NOT NULL,
    name        text   NOT NULL,
    repo        text   NOT NULL,
    created_at  bigint NOT NULL,
    UNIQUE (team, name)
);

CREATE TABLE revisions (
    seq         bigserial UNIQUE,
    id          text PRIMARY KEY,
    project     text   NOT NULL,
    branch      text   NOT NULL,
    commit_sha  text,
    status      text   NOT NULL CHECK (status IN ('building', 'ready', 'failed')),
    failure     text,
    created_at  bigint NOT NULL
);
CREATE INDEX revisions_newest_first ON revisions (project, seq DESC);

CREATE TABLE aliases (
    project     text PRIMARY KEY,
    current     text,
    previous    text[]  NOT NULL,
    keep        integer NOT NULL,
    version     bigint  NOT NULL
);

CREATE TABLE jobs (
    seq           bigserial UNIQUE,
    id            text PRIMARY KEY,
    work_key      text   NOT NULL UNIQUE,
    kind          text   NOT NULL CHECK (kind IN ('build')),
    project       text   NOT NULL,
    revision      text   NOT NULL,
    repo          text   NOT NULL,
    branch        text   NOT NULL,
    commit_sha    text,
    state         text   NOT NULL CHECK (state IN ('queued', 'leased', 'succeeded', 'failed')),
    holder        text,
    lease_until   bigint,
    reason        text,
    attempts      integer NOT NULL,
    max_attempts  integer NOT NULL,
    renewals      integer NOT NULL,
    max_renewals  integer NOT NULL,
    created_at    bigint NOT NULL
);
CREATE INDEX jobs_open_oldest_first ON jobs (seq) WHERE state IN ('queued', 'leased');

CREATE TABLE servers (
    id             text PRIMARY KEY,
    agent_version  text   NOT NULL,
    first_seen     bigint NOT NULL,
    last_seen      bigint NOT NULL
);
