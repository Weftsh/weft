-- When a service is next backed up by itself (milliseconds since the Unix epoch), which a look of the control plane moves on
-- in the step that begins the backup (`specs/tla/ServiceOps.tla`). Null where nothing has said yet, as for a schedule
-- the release before wrote: it is then counted from when the schedule was given.
ALTER TABLE marketplace_backup_config ADD COLUMN due_at bigint;
-- Whether the schedule began the backup, and no person: the activity log tells of one that failed.
ALTER TABLE marketplace_backups ADD COLUMN scheduled boolean NOT NULL DEFAULT false;
-- What each look reads, once a minute: what is due, and work past its end.
CREATE INDEX marketplace_backup_config_due ON marketplace_backup_config (due_at) WHERE schedule IS NOT NULL;
CREATE INDEX marketplace_services_work ON marketplace_services (work_until) WHERE work_until IS NOT NULL;
