-- Whether each server's agent said, when it last called, that it can take a release itself (decision 0069): only
-- those are moved by an agent rollout. Agents from before this say nothing, which is false.
ALTER TABLE servers ADD COLUMN updates_itself boolean NOT NULL DEFAULT false;
