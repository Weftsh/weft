-- The addresses asked of a provider for a team's edge and held by none yet (decision 0086, specs/tla/EdgeAsked.tla): kept
-- before the provider is asked, by the name it is told to give the address, with the addresses the account held before
-- where the provider names none, the provider's id and the address once it answered, and whether the team was told that
-- it is still there. A row goes once an edge holds its address or the provider no longer has it.
CREATE TABLE edge_asked (
    team text NOT NULL,
    label text NOT NULL,
    cloud text NOT NULL,
    asked_at bigint NOT NULL,
    held_before text[] NOT NULL,
    address_id text,
    address text,
    told boolean NOT NULL,
    PRIMARY KEY (team, label)
);
