-- Productions' spreads across a team's servers (decision 0178): a production's web processes on a server besides its
-- home, one row a spread while it starts, serves or leaves, removed once it is gone. Every change runs under the
-- pool's advisory lock, beside the placements and moves it is judged against. Only added to: an older control plane
-- ignores the table, and its drains, moves and failovers then do not see spreads, which none can have made.
CREATE TABLE spreads (
    team text NOT NULL,
    project text NOT NULL,
    server text NOT NULL,
    memory_mb bigint NOT NULL,
    phase text NOT NULL,
    made_at bigint NOT NULL,
    left_at bigint,
    PRIMARY KEY (project, server)
);

CREATE INDEX spreads_by_server ON spreads (server);
