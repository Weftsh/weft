-- What the fullest instance of an app held in the minute, and what it was held to, in megabytes (decision 0054). Empty
-- where the server's runtime cannot tell, and in a minute from an agent of the release before.
ALTER TABLE metric_minutes ADD COLUMN fullest_used_mb bigint, ADD COLUMN fullest_limit_mb bigint;
