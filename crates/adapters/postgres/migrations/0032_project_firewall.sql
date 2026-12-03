-- Each project's firewall (decision 0056): its IP rules in the order they were added, each `block=<range>` or
-- `allow=<range>`, separated by spaces; and its rate limit per address, none when both columns are null.
ALTER TABLE projects
    ADD COLUMN firewall_rules text NOT NULL DEFAULT '',
    ADD COLUMN rate_limit_requests integer CHECK (rate_limit_requests BETWEEN 1 AND 1000000),
    ADD COLUMN rate_limit_seconds integer CHECK (rate_limit_seconds BETWEEN 1 AND 86400),
    ADD CONSTRAINT rate_limit_whole CHECK ((rate_limit_requests IS NULL) = (rate_limit_seconds IS NULL));
