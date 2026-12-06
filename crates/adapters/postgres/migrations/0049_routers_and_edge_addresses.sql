-- What each server's agent said, when it last called, of what edge mode needs (decision 0086): whether its router has
-- stopped answering, and whether the server can add an edge address to itself. Agents from before this say neither,
-- which is a router that answers and a server that cannot.
ALTER TABLE servers ADD COLUMN router_down boolean NOT NULL DEFAULT false;
ALTER TABLE servers ADD COLUMN edge_ready boolean NOT NULL DEFAULT false;
