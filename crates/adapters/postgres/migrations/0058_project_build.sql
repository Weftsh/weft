-- Each project's own build settings (decision 0098): its install command, build command, output directory and
-- development command, as JSON with a key for each one set. Null for a project that sets none, whose builds take the
-- repository's configuration and its framework's preset as before.
ALTER TABLE projects ADD COLUMN build_settings text;
