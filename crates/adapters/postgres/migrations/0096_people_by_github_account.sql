-- A person is their GitHub account's id, and a login only a name GitHub may give to somebody else (decision
-- 0219). `github_id` is whose place on the team it is, once they have signed in; the release
-- before leaves it empty, and it is filled at their next sign-in. `named_accounts` is who a project's policy means by
-- each `user:<login>` it lets in, from the first time they open the project.
ALTER TABLE members ADD COLUMN github_id bigint;
CREATE INDEX members_by_github_id ON members (github_id);
CREATE TABLE named_accounts (
    project text NOT NULL,
    login text NOT NULL,
    github_id bigint NOT NULL,
    PRIMARY KEY (project, login)
);
-- Whoever a session is still kept of is known already; anyone else is at their next sign-in. A member is the account
-- that had the login as they were added: the last whose session (12 hours of it) had begun by then, or else the first
-- to come since. Who a policy meant is the first account of all, as nothing says when it named them.
UPDATE members SET github_id = (
    SELECT sessions.github_id FROM sessions
    CROSS JOIN LATERAL (SELECT until - 43200000 <= members.added_at AS before) AS begun
    WHERE sessions.login = members.login
    ORDER BY before DESC, CASE WHEN before THEN -until ELSE until END, digest LIMIT 1
);
INSERT INTO named_accounts (project, login, github_id)
SELECT DISTINCT ON (projects.id, sessions.login) projects.id, sessions.login, sessions.github_id
FROM projects JOIN sessions ON 'user:' || sessions.login = ANY (string_to_array(projects.access_grantees, ' '))
ORDER BY projects.id, sessions.login, sessions.until, sessions.digest;
