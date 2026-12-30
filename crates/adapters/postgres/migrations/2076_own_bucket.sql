-- Whether a service is backed up to its team's own bucket, with the key the team has for it (`storage_connections`). Such a
-- row has the bucket's place, and nothing where its access key and its secret would be: every key has an access key's id, so
-- one from before reads as having its own. Computed from that, it is right whichever release wrote the row. To the release
-- before, the empty secret is one that does not open: it sends nothing anywhere, and says to configure the backup again.
ALTER TABLE marketplace_backup_config
    ADD COLUMN own_bucket boolean GENERATED ALWAYS AS (access_key = '') STORED;
