-- A server's claim reads what waits of its own team's projects, oldest first, and never the whole queue; what ran out
-- of its lease is found without reading what still waits.
CREATE INDEX jobs_open_by_project ON jobs (project, seq) WHERE state IN ('queued', 'leased');
CREATE INDEX jobs_leased_until ON jobs (lease_until) WHERE state = 'leased';
