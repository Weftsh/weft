-- Processor kinds (decision 0094). What each server's agent said, when it last called, its processor is: `x86_64` or
-- `aarch64`. A server known to have another kind than an app's server builds nothing for it, and the autoscaler takes
-- no app there. Only added to: an older control plane ignores the column, and a server whose agent has not said reads
-- as null, which differs from none.
ALTER TABLE servers ADD COLUMN arch text;
