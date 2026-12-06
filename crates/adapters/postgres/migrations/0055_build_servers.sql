-- Build servers (decision 0094). Whether each server's agent said, when it last called, that it builds for other
-- servers: only such a server counts as a build server, or is handed a prebuild.
ALTER TABLE servers ADD COLUMN builds_ahead boolean NOT NULL DEFAULT false;
-- Whether a build job is a prebuild: the deploy's revision built ahead on a build server and kept in the team's
-- bucket, run nowhere.
ALTER TABLE jobs ADD COLUMN ahead boolean NOT NULL DEFAULT false;
