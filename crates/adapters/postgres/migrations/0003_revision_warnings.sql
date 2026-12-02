-- What a build's configuration asked for that Weft did not do, one line each. Added with a default, so
-- rows from before keep reading (expand only).
ALTER TABLE revisions ADD COLUMN warnings text[] NOT NULL DEFAULT '{}';
