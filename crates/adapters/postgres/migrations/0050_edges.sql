-- Each team's edge (decision 0086): the address its provider moves between two of its servers, the server it is
-- routed to and the one that takes it next, a revision every change moves on (what a compare-and-set compares), and
-- when it was turned on and, once it is, off.
CREATE TABLE edges (
    team text PRIMARY KEY,
    cloud text NOT NULL,
    address_id text NOT NULL,
    address text NOT NULL,
    holder text,
    standby text,
    revision bigint NOT NULL,
    since bigint NOT NULL,
    ending bigint
);
