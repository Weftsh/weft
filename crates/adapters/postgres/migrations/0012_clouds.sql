-- Cloud accounts a team connected so Weft can create servers in them, one per provider, with the token
-- sealed under WEFT_SECRET_KEY; and the servers created there (decision 0021).
CREATE TABLE cloud_accounts (
    provider text PRIMARY KEY,
    region text NOT NULL,
    max_servers integer NOT NULL,
    sealed_token bytea NOT NULL,
    created_at bigint NOT NULL
);

CREATE TABLE cloud_servers (
    id text PRIMARY KEY,
    provider text NOT NULL,
    machine text NOT NULL,
    region text NOT NULL,
    created_at bigint NOT NULL
);
