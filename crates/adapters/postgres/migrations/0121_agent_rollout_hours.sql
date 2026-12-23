-- When each server that took a release first called in on it, from which the hour before the next stage counts (decision
-- 0069), and when the rollout's stage began, before which it has not finished. Both are empty in what the release before
-- this one wrote: that server's hour counts from when it took the release, and that stage from the rollout's start.
ALTER TABLE agent_rollout_servers ADD COLUMN healthy_at bigint;
ALTER TABLE agent_rollouts ADD COLUMN stage_at bigint;
