-- Moves of apps between servers (decision 0071): one row a move, kept once it is over. One move of an app is in
-- flight at a time; that a server leaves or takes one app at a time is held by the pool's advisory lock. Only added
-- to: an older control plane ignores the table.
CREATE TABLE moves (
    id text PRIMARY KEY,
    team text NOT NULL,
    project text NOT NULL,
    environment text NOT NULL,
    from_server text NOT NULL,
    to_server text NOT NULL,
    memory_mb bigint NOT NULL,
    phase text NOT NULL,
    cause text NOT NULL,
    booked_at bigint NOT NULL,
    changed_at bigint NOT NULL,
    names_at bigint,
    why text
);

CREATE UNIQUE INDEX moves_one_per_app ON moves (project, environment)
    WHERE phase IN ('booked', 'staged', 'switched', 'started');
CREATE INDEX moves_in_flight ON moves (booked_at) WHERE phase IN ('booked', 'staged', 'switched', 'started');
