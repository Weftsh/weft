-- How each preview deployment answered its smoke test (decision 0084), as JSON in the domain's own shape. Empty for
-- every revision before, for production's, and for a preview no server has smoke-tested yet.
ALTER TABLE revisions ADD COLUMN smoke text;
