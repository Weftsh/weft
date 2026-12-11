-- Install keys (decision 0180). For each server and team, the stamp of the newest install key accepted (`used`) and
-- the newest the server's own key has been used since (`sealed`): an install key is accepted while it is newer than
-- `sealed`. Only added to: an older control plane never reads it, and a server with no row has accepted none.
CREATE TABLE install_keys (
    server text NOT NULL,
    team text NOT NULL,
    used bigint NOT NULL,
    sealed bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (server, team)
);
