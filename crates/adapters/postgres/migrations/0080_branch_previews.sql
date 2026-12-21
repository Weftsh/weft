-- Whether a project's non-production branches create preview deployments (default: yes).
ALTER TABLE projects
    ADD COLUMN branch_previews_enabled boolean NOT NULL DEFAULT true;
