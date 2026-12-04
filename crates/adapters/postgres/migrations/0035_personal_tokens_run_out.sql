-- Personal tokens run out (decision 0066). A personal token's last moment goes in a column of its own: a control
-- plane one release behind reads `expires_at` as part of an agent's grant, and refuses a row that has it without
-- the rest, so it must still read every personal token while it is replaced. A token `weft login` made before this
-- works for 90 days from when it was made, and for at least 30 days from now, so nobody is signed out unwarned.
ALTER TABLE api_tokens ADD COLUMN personal_expires_at bigint;
UPDATE api_tokens
SET personal_expires_at = GREATEST(created_at + 7776000000, (EXTRACT(EPOCH FROM now()) * 1000)::bigint + 2592000000)
WHERE agent_name IS NULL;
