-- Whether a service is backed up to its team's own bucket, with the key the team has for it (`storage_connections`). Such a
-- row has the bucket's place, no access key, and an empty text sealed where its secret would be: every key has an access
-- key's id, so one from before reads as having its own. Computed from that, it is right whichever release wrote the row.
-- The release before opens every sealed secret when it starts, and does not start with one that does not open, so there
-- must be one here that does: it then takes the row for one with an empty key.
ALTER TABLE marketplace_backup_config
    ADD COLUMN own_bucket boolean GENERATED ALWAYS AS (access_key = '') STORED;
