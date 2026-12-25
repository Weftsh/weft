-- The server a pass last read each edge address at (decision 0086, specs/tla/EdgeAddress.tla): null from when a move is about
-- to be asked for, and while no pass has read it, as for an edge from before this, until the next pass that reads it at its
-- holder. A control plane of the release before writes `routes` and leaves this, so whoever reads it reads `routes` too.
ALTER TABLE edges ADD COLUMN read_at text;
