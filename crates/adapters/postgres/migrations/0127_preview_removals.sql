-- The removals that wait for branches deleted on GitHub (decision 0258): the newest deployment each takes, and when it is
-- due. Empty until the first deletion after this migration: older previews stay until someone removes them.
CREATE TABLE preview_removals (
    project text NOT NULL,
    branch text NOT NULL,
    newest text NOT NULL,
    due_at bigint NOT NULL,
    PRIMARY KEY (project, branch)
);
CREATE INDEX preview_removals_due ON preview_removals (due_at);
