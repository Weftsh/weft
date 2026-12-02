-- A rebuild that gave up is asked for again in the next round of the clock (decision 0039): the round it was
-- asked in, and the work of which one job at a time may be queued or running, held by a unique index over the
-- jobs not yet finished. A rebuild queued before this one is its own pending work. Expand only.
ALTER TABLE jobs ADD COLUMN rebuild_round bigint;
ALTER TABLE jobs ADD COLUMN pending_key text;
UPDATE jobs SET pending_key = work_key WHERE rebuild_server IS NOT NULL AND state IN ('queued', 'leased');
CREATE UNIQUE INDEX jobs_one_pending ON jobs (pending_key) WHERE state IN ('queued', 'leased');
