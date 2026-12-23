-- The edge address each server's router passes for, as its agent last said (decision 0086, specs/tla/EdgeAddress.tla). Null
-- for a server whose table has no part in the edge, and for one whose agent does not say: it takes the address last.
ALTER TABLE servers ADD COLUMN edge_address text;
