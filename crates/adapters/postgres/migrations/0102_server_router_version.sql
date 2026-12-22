-- The release each server's router runs, as its agent last said (decision 0115): a router that cannot move to its agent's
-- release serves on by the one before. Null for a server whose agent or router does not say.
ALTER TABLE servers ADD COLUMN router_version text;
