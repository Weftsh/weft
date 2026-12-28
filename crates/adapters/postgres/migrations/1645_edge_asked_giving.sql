-- What is kept of Weft giving back an address it asked for (specs/tla/EdgeAsked.tla), written before the provider is asked
-- to take it: `asked`, `left` once the account it was asked of is left, or `given` once the provider answered and the team
-- is still to be told. Only added to: an older control plane names it nowhere, and settles such an ask as before.
ALTER TABLE edge_asked ADD COLUMN giving text NOT NULL DEFAULT 'no';
