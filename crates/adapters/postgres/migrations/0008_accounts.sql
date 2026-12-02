-- Signing in with GitHub (decision 0013): the team's members, browser sessions and personal API tokens.
-- Sessions and tokens are kept by digest only.
CREATE TABLE members (
    team text NOT NULL,
    login text NOT NULL,
    added_at bigint NOT NULL,
    PRIMARY KEY (team, login)
);
CREATE TABLE sessions (
    digest text PRIMARY KEY,
    github_id bigint NOT NULL,
    login text NOT NULL,
    name text,
    orgs text[] NOT NULL,
    teams text[] NOT NULL,
    until bigint NOT NULL
);
CREATE TABLE api_tokens (
    id text PRIMARY KEY,
    digest text NOT NULL UNIQUE,
    login text NOT NULL,
    created_at bigint NOT NULL
);
