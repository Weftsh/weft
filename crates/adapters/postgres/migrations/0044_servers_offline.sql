-- What a server's team was last told of it (decision 0074): the last call of its agent when the team was told it went
-- offline, empty while the team was last told it is online. Empty for every server before, so a server already offline
-- is told once on the first look.
ALTER TABLE servers ADD COLUMN offline_since bigint;
