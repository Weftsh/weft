-- Whose each server that took a release is, so what one team's servers say of it holds for that team alone (decision
-- 0069), and when the rollout had finished, after which no server's word halts it. Rows the release before this one
-- wrote have no team: it is read from `servers`.
ALTER TABLE agent_rollout_servers ADD COLUMN team text;
ALTER TABLE agent_rollouts ADD COLUMN finished_at bigint;
