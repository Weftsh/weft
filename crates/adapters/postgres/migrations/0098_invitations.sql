-- Someone asked onto a team where anyone may sign up is on it once they say yes (decision
-- 0219). They are kept apart from `members`, so nothing that reads who is on a team, this
-- release or the one before, takes them for a member meanwhile. Everyone on a team already stays on it.
CREATE TABLE invitations (
    team text NOT NULL,
    login text NOT NULL,
    github_id bigint,
    invited_by text NOT NULL,
    at bigint NOT NULL,
    PRIMARY KEY (team, login)
);
CREATE INDEX invitations_by_login ON invitations (login);
CREATE INDEX invitations_by_github_id ON invitations (github_id);
