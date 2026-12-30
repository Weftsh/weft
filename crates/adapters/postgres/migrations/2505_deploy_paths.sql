-- The files and folders a push has to change to deploy a project, as they were written; none: every push deploys it, as a
-- control plane from before has it.
ALTER TABLE projects
    ADD COLUMN deploy_paths text[] NOT NULL DEFAULT '{}';
