-- A project's root directory (Vercel's Root Directory), and the one each build job was started with.
-- Expand only: both columns are nullable, and null is the repository's root.
ALTER TABLE projects ADD COLUMN root_directory text;
ALTER TABLE jobs ADD COLUMN root_directory text;
