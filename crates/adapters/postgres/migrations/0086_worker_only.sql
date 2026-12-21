-- Whether a Dockerfile project's one process is a worker (no HTTP PORT), default: web as before (decision 0206).
ALTER TABLE projects
    ADD COLUMN worker_only boolean NOT NULL DEFAULT false;
