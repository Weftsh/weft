-- That a team stopped a project, on the project's own row: it is stopped while `stopped_at` is set. `stops` counts the
-- stops there were, and is the number of the one that stands; a start leaves it, so that a server's word about an earlier
-- stop never counts for a later one. `stop_starts_with` is the deployment that is to start it, `stop_waits` the servers
-- that have not yet said that nothing of it runs. Only added to: no project that exists is stopped, and an older control
-- plane names these nowhere.
ALTER TABLE projects
    ADD COLUMN stops bigint NOT NULL DEFAULT 0,
    ADD COLUMN stopped_at bigint,
    ADD COLUMN stopped_by text,
    ADD COLUMN stop_starts_with text,
    ADD COLUMN stop_waits text[] NOT NULL DEFAULT '{}';
