-- The newest ready revision of each of a project's branches, which every server's routing table reads (decision
-- 0162): found from this index alone, however many revisions a project has made.
CREATE INDEX revisions_ready_by_branch ON revisions (project, branch, seq DESC) WHERE status = 'ready';
