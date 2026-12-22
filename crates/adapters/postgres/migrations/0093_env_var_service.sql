-- Which marketplace service wrote a variable's value when it was linked to the project (decision 0214), so an unlink, or
-- the service's delete, takes away what that service wrote and nothing a person set. None for every value people set,
-- and for those written before: what nothing says a service wrote is the team's own.
ALTER TABLE env_vars ADD COLUMN service text;

CREATE INDEX env_vars_by_service ON env_vars (service) WHERE service IS NOT NULL;
