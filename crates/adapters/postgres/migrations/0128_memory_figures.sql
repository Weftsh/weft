-- The memory each project's production and previews get, in megabytes (decision 0257): nothing for the platform's
-- default. And whether each server's agent said, when it last called, that it holds each app to the figure it is told.
-- Only added to: an older control plane names none of the three, every project has the default, and every server reads
-- as taking no figures until its agent says otherwise.
ALTER TABLE projects
    ADD COLUMN memory_production_mb integer CHECK (memory_production_mb BETWEEN 128 AND 65536),
    ADD COLUMN memory_previews_mb integer CHECK (memory_previews_mb BETWEEN 128 AND 65536);
ALTER TABLE servers ADD COLUMN takes_memory boolean NOT NULL DEFAULT false;
