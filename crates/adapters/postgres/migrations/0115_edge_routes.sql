-- The servers a provider may route each edge address to (decision 0086, specs/tla/EdgeAddress.tla), in order: where a pass
-- last read it, and each server it was asked to move it to since. Null while that is not known, as for an edge from before
-- this, until the next pass has asked the provider.
ALTER TABLE edges ADD COLUMN routes text[];
