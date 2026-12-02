-- Cloud accounts, the servers Weft made in them and the activity log, each a team's (decision 0041). A team
-- connects one account per provider, so accounts move to a table keyed by team and provider, with every
-- account so far the first team's; the old table, keyed by provider alone, is no longer read and goes in a
-- later release (expand, then contract).
CREATE TABLE team_cloud_accounts (
    team text NOT NULL,
    provider text NOT NULL,
    region text NOT NULL,
    max_servers integer NOT NULL,
    sealed_token bytea NOT NULL,
    created_at bigint NOT NULL,
    scaling text NOT NULL DEFAULT 'on',
    PRIMARY KEY (team, provider)
);
INSERT INTO team_cloud_accounts (team, provider, region, max_servers, sealed_token, created_at, scaling)
    SELECT 'team_default', provider, region, max_servers, sealed_token, created_at, scaling FROM cloud_accounts;

ALTER TABLE cloud_servers ADD COLUMN team text NOT NULL DEFAULT 'team_default';
CREATE INDEX cloud_servers_by_team ON cloud_servers (team, provider);

ALTER TABLE activity ADD COLUMN team text NOT NULL DEFAULT 'team_default';
CREATE INDEX activity_by_team ON activity (team, seq);
