-- The last backup of a service that waits to be deleted (`specs/tla/ServiceOps.tla`): the work it is, and whether the projects
-- are deployed again once it is complete. It counts only while that is the service's `work`: a control plane from before ends
-- work and leaves these as they were. A service from before waits for none.
ALTER TABLE marketplace_services
    ADD COLUMN last_work text,
    ADD COLUMN last_redeploy boolean;
