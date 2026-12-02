-- Custom domains: each belongs to one project at most, which the primary key makes atomic.
CREATE TABLE domains (
    domain text COLLATE "C" PRIMARY KEY,
    project text NOT NULL
);
CREATE INDEX domains_by_project ON domains (project);
