-- How many times its project had been stopped (`projects.stops`) as the deploy was asked for, so that one from before a
-- stop can be told from one after it, also once the project runs again. No project has been stopped yet, so 0 fits every
-- deployment there is, and each that an older control plane writes beside this one.
ALTER TABLE revisions ADD COLUMN stops bigint NOT NULL DEFAULT 0;
