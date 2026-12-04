-- Whether a push started a build (decision 0068): the project's own rules (vercel.json's git.deploymentEnabled and
-- ignoreCommand) may skip only those. A row a control plane from before this release adds is false: it builds, as
-- every deploy did.
ALTER TABLE jobs ADD COLUMN pushed boolean NOT NULL DEFAULT false;
