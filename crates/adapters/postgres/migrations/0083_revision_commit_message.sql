-- The commit's whole message on each revision (decision 0199): a push's head_commit.message, or what git said
-- once a server fetched the commit. Empty for every revision before, and for a folder uploaded to deploy.
ALTER TABLE revisions ADD COLUMN commit_message text;
