-- Each team's own bucket (decision 0046): where it is, the access key's id, and its secret sealed to the team.
-- One row per team, so connecting again replaces it.
CREATE TABLE storage_connections (
    team text PRIMARY KEY,
    endpoint text NOT NULL,
    region text NOT NULL,
    bucket text NOT NULL,
    prefix text NOT NULL,
    access_key text NOT NULL,
    sealed_secret bytea NOT NULL,
    connected_at bigint NOT NULL
);
