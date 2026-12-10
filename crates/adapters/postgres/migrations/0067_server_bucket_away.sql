-- When the team's bucket stopped answering each server, as its agent says on its calls, and why (decision 0169): the
-- first call that said so, by the control plane's clock, kept while the calls go on saying it. Null while it answers.
ALTER TABLE servers ADD COLUMN bucket_away_since bigint;
ALTER TABLE servers ADD COLUMN bucket_away_why text;
