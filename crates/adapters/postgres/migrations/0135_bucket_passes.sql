-- When the first pass over the team's bucket for a deployment that is gone was, and the last, after which it is done with
-- (decision 0258). The release before makes none, and seals what a gone deployment's server sends: the last pass finds it.
ALTER TABLE revisions ADD COLUMN bucket_first_at bigint, ADD COLUMN bucket_last_at bigint;
-- What a pass reads: the removed deployments of a team's projects that are not done with.
CREATE INDEX revisions_uncleared ON revisions (project, seq) WHERE removed_at IS NOT NULL AND bucket_last_at IS NULL;
