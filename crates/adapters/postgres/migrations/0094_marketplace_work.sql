-- One backup or restore at a time on a marketplace service (decision 0214), as `specs/tla/ServiceOps.tla` models it: the
-- service holds the work its server has in hand, which backup it makes or restores, and when it is over whatever the
-- server says. All three are there, or none.
ALTER TABLE marketplace_services
    ADD COLUMN work text,
    ADD COLUMN work_backup text,
    ADD COLUMN work_until bigint;

-- A backup's record outlives the service, whose dump it is when the service was deleted by mistake: it says what it is a
-- backup of and which bucket it is in, itself, and what a restore checks the dump against. No service could be provisioned
-- before this, so there is no record for the defaults to stand in.
ALTER TABLE marketplace_backups DROP CONSTRAINT marketplace_backups_service_fkey;
ALTER TABLE marketplace_backups
    ADD COLUMN service_name text NOT NULL DEFAULT '',
    ADD COLUMN template text NOT NULL DEFAULT '',
    ADD COLUMN endpoint text NOT NULL DEFAULT '',
    ADD COLUMN region text NOT NULL DEFAULT '',
    ADD COLUMN bucket text NOT NULL DEFAULT '',
    ADD COLUMN prefix text NOT NULL DEFAULT '',
    ADD COLUMN sha256 text;

CREATE INDEX marketplace_backups_by_team ON marketplace_backups (team, created_at DESC);
