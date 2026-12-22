-- The region each edge address was made in (decision 0086): a provider routes one only to servers there, or, at Hetzner,
-- in the same network zone, and the account's region may change later. Null for an address made before this.
ALTER TABLE edges ADD COLUMN region text;
