-- Each team's daily allowance on a hosted control plane (decision 0088): one row for each project or server a team
-- took a slot for, kept for the day it counts. A request whose add was refused gives its row back.
CREATE TABLE allowance_taken (
    id text PRIMARY KEY,
    team text NOT NULL,
    kind text NOT NULL,
    taken_at bigint NOT NULL
);
CREATE INDEX allowance_taken_by_team ON allowance_taken (team, kind, taken_at);

-- When the GitHub account behind a session was made, as GitHub said when they signed in: the age a team of one's own
-- needs (decision 0088). Sessions from before this have none, and sign in again for a team of their own.
ALTER TABLE sessions ADD COLUMN github_created_at bigint;
