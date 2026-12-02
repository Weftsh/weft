-- Servers connected over SSH and not installed yet (decision 0016): where to reach each, the public half of
-- the key made for it, and the private half sealed under WEFT_SECRET_KEY.
CREATE TABLE server_connections (
    id text PRIMARY KEY,
    host text NOT NULL,
    ssh_user text NOT NULL,
    port integer NOT NULL,
    public_key text NOT NULL,
    sealed_key bytea NOT NULL,
    created_at bigint NOT NULL
);
