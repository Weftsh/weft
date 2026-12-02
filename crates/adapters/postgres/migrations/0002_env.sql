-- A project's environment variables: one sealed value per name and environment. Values are sealed by the
-- control plane before they get here (XChaCha20-Poly1305, bound to project and name); this table never
-- sees one in the clear. Names sort in byte order, whatever the database's collation.
CREATE TABLE env_vars (
    project text NOT NULL,
    name text COLLATE "C" NOT NULL,
    target text NOT NULL CHECK (target IN ('production', 'preview')),
    sealed bytea NOT NULL,
    updated_at bigint NOT NULL,
    PRIMARY KEY (project, name, target)
);
