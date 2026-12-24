-- When a deployment was removed and by whom, a login or `github` (decision 0258). None there is today was.
ALTER TABLE revisions ADD COLUMN removed_at bigint, ADD COLUMN removed_by text;
-- The newest deployment of each branch that its name may reach, which every server's routing table reads: from this
-- index alone, however many were removed. `revisions_ready_by_branch` stays for a control plane of the release before.
CREATE INDEX revisions_routed_by_branch ON revisions (project, branch, seq DESC)
    WHERE status = 'ready' AND promoted_from IS NULL AND removed_at IS NULL;
