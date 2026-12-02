-- Servers and the connections made to them are a team's (decision 0041): placement weighs only the team's
-- servers, and only its members see, label or install on them. Every server so far is the first team's.
ALTER TABLE servers ADD COLUMN team text NOT NULL DEFAULT 'team_default';
ALTER TABLE server_connections ADD COLUMN team text NOT NULL DEFAULT 'team_default';
CREATE INDEX servers_by_team ON servers (team, id);
CREATE INDEX server_connections_by_team ON server_connections (team, id);
