-- Marketplace services (decision 0214): curated templates a team provisions on its servers, links into
-- projects (env vars wired automatically), and — for stateful templates — backs up to / restores from BYO-S3.
CREATE TABLE marketplace_services (
    id text PRIMARY KEY,
    team text NOT NULL,
    name text NOT NULL,
    template text NOT NULL,
    status text NOT NULL,
    server text,
    port integer,
    sealed_password bytea NOT NULL,
    detail text,
    created_at bigint NOT NULL,
    UNIQUE (team, name)
);

CREATE INDEX marketplace_services_by_team ON marketplace_services (team);

CREATE TABLE marketplace_links (
    service text NOT NULL REFERENCES marketplace_services (id) ON DELETE CASCADE,
    project text NOT NULL,
    target text NOT NULL,
    PRIMARY KEY (service, project, target)
);

CREATE INDEX marketplace_links_by_project ON marketplace_links (project);

CREATE TABLE marketplace_backup_config (
    service text PRIMARY KEY REFERENCES marketplace_services (id) ON DELETE CASCADE,
    team text NOT NULL,
    endpoint text NOT NULL,
    region text NOT NULL,
    bucket text NOT NULL,
    prefix text NOT NULL DEFAULT '',
    access_key text NOT NULL,
    sealed_secret bytea NOT NULL,
    schedule text,
    connected_at bigint NOT NULL
);

CREATE TABLE marketplace_backups (
    id text PRIMARY KEY,
    service text NOT NULL REFERENCES marketplace_services (id) ON DELETE CASCADE,
    team text NOT NULL,
    object_key text NOT NULL,
    status text NOT NULL,
    bytes bigint,
    created_at bigint NOT NULL,
    finished_at bigint,
    detail text
);

CREATE INDEX marketplace_backups_by_service ON marketplace_backups (service, created_at DESC);
