-- Where each server stands in the pool (decision 0025): active, draining or retired. Only added to: every
-- server known so far is active, and an older control plane ignores the column.
ALTER TABLE servers ADD COLUMN standing text NOT NULL DEFAULT 'active';
