-- A free host names its project by the project's scope (decision 0195), which is worked out from the project's id, so it
-- was looked for by reading every team's projects: on pages anyone can open. The index holds what a scope starts with,
-- worked out by Postgres from the id, so it covers the projects already here and those the release before still writes,
-- with no column to fill. The expression is the one `project_scopes.rs` asks by.
CREATE INDEX projects_by_scope ON projects
    ((left(lower(regexp_replace(regexp_replace(id, '^prj_', ''), '[^a-zA-Z0-9]', '', 'g') COLLATE "C"), 8)));
