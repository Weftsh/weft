-- A revision built again on one server that lacks its build (a new data folder, and in time an app moved
-- there): which server, and the data folder it asked from. Both null for a deploy's build. Expand only.
ALTER TABLE jobs ADD COLUMN rebuild_server text;
ALTER TABLE jobs ADD COLUMN rebuild_folder text;
