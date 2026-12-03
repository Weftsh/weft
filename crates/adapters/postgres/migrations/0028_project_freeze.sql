-- When each project's previews and production freeze once idle (decision 0051): nothing for the platform's
-- default, 0 for never, else the idle minutes.
ALTER TABLE projects
    ADD COLUMN freeze_previews_minutes integer CHECK (freeze_previews_minutes >= 0),
    ADD COLUMN freeze_production_minutes integer CHECK (freeze_production_minutes >= 0);
