-- Since when each server has said where it is and which key its router proves itself with (decision 0167): of two of a
-- team's servers that say the same, the one that has said it longest is believed, never the one that called last. What a
-- server says already counts from its first call. Empty from here on is a server that has said none, or one that said it to
-- a control plane of the release before, still running beside this one: that counts from its last call.
ALTER TABLE servers ADD COLUMN address_held TEXT;
ALTER TABLE servers ADD COLUMN address_since BIGINT;
ALTER TABLE servers ADD COLUMN router_key_held TEXT;
ALTER TABLE servers ADD COLUMN router_key_since BIGINT;
UPDATE servers SET address_held = address, address_since = first_seen WHERE address IS NOT NULL;
UPDATE servers SET router_key_held = router_key, router_key_since = first_seen WHERE router_key IS NOT NULL;
