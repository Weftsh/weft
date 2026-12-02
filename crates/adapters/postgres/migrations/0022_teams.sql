-- Many teams on one control plane (decision 0041). Each API token acts for the team it was made in, and a
-- member's teams are found by login; every token made before this was the first team's. A project's name is
-- its address on the platform, so it is unique across teams, and a repository's projects are found from a push.
ALTER TABLE api_tokens ADD COLUMN team text NOT NULL DEFAULT 'team_default';
CREATE INDEX api_tokens_by_team ON api_tokens (team, id);
CREATE INDEX members_by_login ON members (login);
CREATE UNIQUE INDEX projects_by_name ON projects (name);
CREATE INDEX projects_by_repo ON projects (repo);
