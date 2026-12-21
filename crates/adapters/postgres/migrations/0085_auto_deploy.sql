-- Whether GitHub pushes create deployments for a project (default: yes). Manual deploys stay available when off.
ALTER TABLE projects
    ADD COLUMN auto_deploy boolean NOT NULL DEFAULT true;
