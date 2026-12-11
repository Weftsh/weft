-- Call keys (decision 0181). For each server and team, the public key its agent signs its calls with (`call_key`), and
-- the install it was bound for (`call_key_for`: 0 for none, or one the server's own key bound before any install key was
-- signed). Only added to: an older control plane never reads them, and a row without a key has bound none.
ALTER TABLE install_keys ADD COLUMN call_key text, ADD COLUMN call_key_for bigint NOT NULL DEFAULT 0;
