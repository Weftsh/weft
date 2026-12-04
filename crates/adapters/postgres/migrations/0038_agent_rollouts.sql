-- The agent rollout (decision 0069): one row, saved whole by compare-and-set on its revision, and a row for each
-- server that took its release, rewritten with it.
CREATE TABLE agent_rollouts (
    id smallint PRIMARY KEY CHECK (id = 1),
    revision bigint NOT NULL,
    version text NOT NULL,
    stage text NOT NULL,
    halted boolean NOT NULL,
    halted_because text,
    started_at bigint NOT NULL
);

CREATE TABLE agent_rollout_servers (
    server text PRIMARY KEY,
    previous text NOT NULL,
    taken_at bigint NOT NULL,
    health text,
    detail text
);
