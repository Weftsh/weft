-- What the latest reports counted on an open one say (decision 0089), as JSON: their addresses, words and where to answer
-- each. An app's owner could otherwise report it first, in bland words, and every victim's would be thrown away. The
-- release before writes none, and leaves what is here as it is.
ALTER TABLE abuse_reports ADD COLUMN latest text NOT NULL DEFAULT '[]';

-- Each project deleted (decision 0193), kept for good: whose it was and by what name, so a report of it still says; when,
-- so rows a request wrote for it as it went are found and deleted too; and the first generation a production key of a new
-- project of its name may have, past every one it had (decision 0187). Its id is not in a column called `project`: a row
-- here is not one the project keeps. The release before writes none, so a project it deletes leaves what it left before.
CREATE TABLE deleted_projects (
    id text PRIMARY KEY,
    team text NOT NULL,
    name text NOT NULL,
    deleted_at bigint NOT NULL,
    key_floor bigint NOT NULL
);
CREATE INDEX deleted_projects_by_name ON deleted_projects (team, name);
CREATE INDEX deleted_projects_by_time ON deleted_projects (deleted_at);
