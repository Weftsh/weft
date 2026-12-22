-- Every team open sign-up has made (decision 0219): a team is founded once. Someone removed
-- from the team named for their login, or who takes a login that had one, never gets it by asking for a team of their own.
CREATE TABLE teams_founded (
    team text PRIMARY KEY,
    founded_at bigint NOT NULL
);
-- Those made before are known by who is on them and by what is theirs.
INSERT INTO teams_founded (team, founded_at)
SELECT team, min(at) FROM (
    SELECT team, added_at AS at FROM members
    UNION ALL SELECT team, created_at FROM projects
    UNION ALL SELECT team, created_at FROM api_tokens
    UNION ALL SELECT team, 0 FROM servers
) AS known
WHERE team LIKE 'team\_gh\_%' GROUP BY team;
