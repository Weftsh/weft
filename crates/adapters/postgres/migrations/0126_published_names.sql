-- At which addresses the control plane has published each of Weft's own names (decision 0210): what the last names pass
-- to finish found or wrote at the DNS provider. Empty until the first pass after this migration.
CREATE TABLE published_names (
    team text NOT NULL,
    name text NOT NULL,
    addresses text[] NOT NULL,
    PRIMARY KEY (team, name)
);
