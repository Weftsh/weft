-- What each revision's build found it runs (decision 0080), as JSON in the domain's own shape. Empty for every revision
-- built before, and for one no server has built yet.
ALTER TABLE revisions ADD COLUMN running text;
