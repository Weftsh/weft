-- What a team's id in product analytics is made with (decision 0028), so that nobody outside can work a team out from it:
-- made once, here, and the same for every control plane on this database. One row, and never a second.
CREATE TABLE analytics_key (
    one boolean PRIMARY KEY DEFAULT true CHECK (one),
    key text NOT NULL
);
INSERT INTO analytics_key (key) VALUES (gen_random_uuid()::text);
