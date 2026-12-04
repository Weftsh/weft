-- A deploy the project's own rules turned away (vercel.json's git.deploymentEnabled and ignoreCommand, decision 0068)
-- ends skipped: never built, never live. A control plane from before this release refuses to read such a row, so
-- one of this release is rolled out before any agent that skips.
ALTER TABLE revisions DROP CONSTRAINT revisions_status_check;
ALTER TABLE revisions ADD CONSTRAINT revisions_status_check
    CHECK (status IN ('building', 'ready', 'failed', 'skipped'));
