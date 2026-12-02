-- The activity log, and how the autoscaler treats each cloud account (decision 0025). Only added to.
CREATE TABLE activity (
    seq bigserial PRIMARY KEY,
    at bigint NOT NULL,
    by_whom text NOT NULL,
    what text NOT NULL,
    why text NOT NULL,
    done boolean NOT NULL
);

ALTER TABLE cloud_accounts ADD COLUMN scaling text NOT NULL DEFAULT 'on';
