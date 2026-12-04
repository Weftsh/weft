-- Each project names its production branch, and each deploy records whether it was production's or a preview
-- when it was made (decision 0065). A deployment or build queued by a control plane from before this migration
-- leaves `environment` null, which reads as it meant then: production's when its branch is `main`. Null stays
-- allowed so such a control plane can go on writing while it is replaced.
ALTER TABLE projects
    ADD COLUMN production_branch text NOT NULL DEFAULT 'main';

ALTER TABLE revisions
    ADD COLUMN environment text CHECK (environment IN ('production', 'preview'));
UPDATE revisions SET environment = CASE WHEN branch = 'main' THEN 'production' ELSE 'preview' END;

ALTER TABLE jobs
    ADD COLUMN environment text CHECK (environment IN ('production', 'preview'));
UPDATE jobs SET environment = CASE WHEN branch = 'main' THEN 'production' ELSE 'preview' END;
