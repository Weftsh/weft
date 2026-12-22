-- When a pass over a team's names first finished after its edge mode was turned off (decision 0086): the address is given
-- back two TTLs after that. Null until then, as for an edge turned off before this, whose names the next pass finds.
ALTER TABLE edges ADD COLUMN names_left bigint;
