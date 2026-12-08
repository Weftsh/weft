-- What GitHub said of each revision (decision 0142): the repository's id, the commit's author's login and the pull
-- request open from the branch, as JSON in the domain's own shape. Empty for every revision before, for a folder's,
-- and for a project GitHub never pushed.
ALTER TABLE revisions ADD COLUMN github text;
