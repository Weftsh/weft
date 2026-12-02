-- Who may open each project's previews, and its production when protected (decision 0019): the GitHub
-- organisations, teams and users it lets in, and whether its team members are in, as people name them
-- (`team-members org:acme team:acme/design user:octocat`). NULL is the default: team members only.
ALTER TABLE projects ADD COLUMN access_grantees text;
ALTER TABLE projects ADD COLUMN protect_production boolean NOT NULL DEFAULT false;
