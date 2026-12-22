-- Since when each server has said where it is and which key its router proves itself with (decision 0167): of two of a
-- team's servers that say the same, the one that has said it longest is believed, never the one that called last. Empty
-- for a server whose agent has not called since this release: what it says then counts from its first call.
ALTER TABLE servers ADD COLUMN address_held TEXT;
ALTER TABLE servers ADD COLUMN address_since BIGINT;
ALTER TABLE servers ADD COLUMN router_key_held TEXT;
ALTER TABLE servers ADD COLUMN router_key_since BIGINT;
