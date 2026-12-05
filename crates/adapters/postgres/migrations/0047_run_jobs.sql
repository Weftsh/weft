-- One-off commands (decision 0083): a run is a job too, for one server, with its command. A run has no repository
-- or branch of its own, so those may be empty on its row; a build's are always set.
ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check CHECK (kind IN ('build', 'run'));
ALTER TABLE jobs ALTER COLUMN repo DROP NOT NULL;
ALTER TABLE jobs ALTER COLUMN branch DROP NOT NULL;
ALTER TABLE jobs ADD COLUMN command text;
ALTER TABLE jobs ADD COLUMN run_server text;
