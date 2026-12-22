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
-- Someone who changed their login, and was given or added to a team under the new one since, goes on acting for that
-- one, the first they joined: they come back onto the older teams now, in the order they were on them.
UPDATE members SET added_at = back.at
FROM (
    SELECT members.team, members.login, (extract(epoch FROM now()) * 1000)::bigint
        + row_number() OVER (PARTITION BY members.github_id ORDER BY members.added_at, members.team) AS at
    FROM members
    JOIN (
        SELECT DISTINCT ON (github_id) github_id, login FROM sessions ORDER BY github_id, until DESC, digest
    ) AS goes_by ON goes_by.github_id = members.github_id AND goes_by.login <> members.login
    WHERE EXISTS (
        SELECT FROM members AS newer WHERE newer.github_id = goes_by.github_id AND newer.login = goes_by.login
    )
) AS back
WHERE members.team = back.team AND members.login = back.login;
INSERT INTO named_accounts (project, login, github_id)
SELECT DISTINCT ON (projects.id, sessions.login) projects.id, sessions.login, sessions.github_id
FROM projects JOIN sessions ON 'user:' || sessions.login = ANY (string_to_array(projects.access_grantees, ' '))
ORDER BY projects.id, sessions.login, sessions.until, sessions.digest;
