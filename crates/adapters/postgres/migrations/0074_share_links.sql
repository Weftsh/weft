-- Share links (decision 0186): a record of each link a project's team made, never the link itself, so one can be
-- revoked alone. A new table: an older control plane never reads it, and keeps signing links without an id.
CREATE TABLE share_links (
    id text PRIMARY KEY,
    project text NOT NULL,
    branch text NOT NULL,
    made_by text NOT NULL,
    made_at bigint NOT NULL,
    expires_at bigint NOT NULL,
    revoked_by text,
    revoked_at bigint
);
CREATE INDEX share_links_by_project ON share_links (project, expires_at);
