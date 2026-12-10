-- Private networks between a team's apps (decision 0167): each network is a team's, by name, and holds projects;
-- two projects reach each other at `http://<project>.internal` only when one network holds both. A private project
-- has no public address: only its networks reach it.
CREATE TABLE networks (
    team text NOT NULL,
    name text NOT NULL,
    previews_reach_production boolean NOT NULL DEFAULT false,
    PRIMARY KEY (team, name)
);

CREATE TABLE network_projects (
    team text NOT NULL,
    network text NOT NULL,
    project text NOT NULL,
    PRIMARY KEY (team, network, project),
    FOREIGN KEY (team, network) REFERENCES networks (team, name) ON DELETE CASCADE
);

CREATE INDEX network_projects_by_project ON network_projects (project);

ALTER TABLE projects ADD COLUMN private boolean NOT NULL DEFAULT false;
