-- Write-only secrets (decision 0200): sealed as usual for builds, never opened for a person via
-- reveal or env pull. Expand-only: existing rows stay readable (write_only false).
ALTER TABLE env_vars
    ADD COLUMN write_only boolean NOT NULL DEFAULT false;
