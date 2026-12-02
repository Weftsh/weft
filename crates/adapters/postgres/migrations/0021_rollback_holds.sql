-- A rollback holds production where a person put it until something is promoted (decision 0040): builds
-- that finish meanwhile wait. Expand only; an alias saved before this was not rolled back by this rule.
ALTER TABLE aliases ADD COLUMN rolled_back boolean NOT NULL DEFAULT false;
