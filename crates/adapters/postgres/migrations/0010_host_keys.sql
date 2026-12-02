-- The key each server presented on Weft's first SSH connection to it (decision 0016): every later connection
-- is held to it. Empty until the first connection.
ALTER TABLE server_connections ADD COLUMN host_key text;
