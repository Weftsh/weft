-- The services that were deleted and that their server still has to remove (decision 2051; `specs/tla/ServiceRuns.tla`): each
-- goes at that server's word that nothing of it is left there, or as the server is retired. The rest of a service goes at its
-- delete, so its name is free again. A control plane from before writes none here.
CREATE TABLE marketplace_gone (
    service text PRIMARY KEY,
    team text NOT NULL,
    server text NOT NULL
);

CREATE INDEX marketplace_gone_by_server ON marketplace_gone (server);
