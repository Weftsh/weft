-- The deployment an app is served in place of while its server has no build of it (decision 0036), and why that
-- deployment's last build there failed. None for every other app, and for one an agent from before this said.
ALTER TABLE app_states ADD COLUMN stands_in_for text;
ALTER TABLE app_states ADD COLUMN stands_in_failed text;
