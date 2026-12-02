-- Preview bypass tokens: only their digests, never the tokens.
CREATE TABLE bypass_tokens (
    id text PRIMARY KEY,
    project text NOT NULL,
    digest text NOT NULL,
    scope text NOT NULL CHECK (scope IN ('previews', 'previews-and-production')),
    created_at bigint NOT NULL
);
CREATE INDEX bypass_tokens_by_project ON bypass_tokens (project);
