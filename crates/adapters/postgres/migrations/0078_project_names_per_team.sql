-- Project names are unique in a team alone: free hosts carry a scope from the project id (decision 0194),
-- so two teams may both have shop. Dropping the platform-wide unique index widens what inserts may do.
DROP INDEX IF EXISTS projects_by_name;
