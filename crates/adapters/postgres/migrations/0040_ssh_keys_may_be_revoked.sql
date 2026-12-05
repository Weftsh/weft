-- A server's SSH key may be revoked (decision 0070): its connection then holds no key, and both halves are null.
-- Expand only: rows written before hold both, as they did.
ALTER TABLE server_connections ALTER COLUMN public_key DROP NOT NULL;
ALTER TABLE server_connections ALTER COLUMN sealed_key DROP NOT NULL;
