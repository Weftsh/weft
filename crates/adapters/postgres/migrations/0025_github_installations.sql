-- Weft's GitHub App installations, each linked to the one team that may use it (decision 0045). The primary key
-- is GitHub's number for the installation, so a second team's link finds the first and never moves it.
CREATE TABLE github_installations (
    id bigint PRIMARY KEY,
    account text NOT NULL,
    kind text NOT NULL,
    team text NOT NULL,
    linked_at bigint NOT NULL DEFAULT (extract(epoch FROM now()) * 1000)::bigint
);
CREATE INDEX github_installations_by_team ON github_installations (team, id);
