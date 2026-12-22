-- A deploy's build ends in `jobs` before its deployment ends in `revisions`, and a control plane that stopped, or a
-- write that failed, between the two left the deployment building for good. `untold_since` is when a build ended
-- whose deployment is not known to have ended with it, or was last handed out to be ended; null once it is.
ALTER TABLE jobs ADD COLUMN untold_since bigint;

CREATE INDEX jobs_untold ON jobs (untold_since) WHERE untold_since IS NOT NULL;

-- The ones left behind already: a build that failed, its deployment still building.
UPDATE jobs SET untold_since = 0
WHERE state = 'failed' AND kind = 'build' AND rebuild_server IS NULL AND NOT ahead
  AND EXISTS (SELECT 1 FROM revisions WHERE revisions.id = jobs.revision AND revisions.status = 'building');
