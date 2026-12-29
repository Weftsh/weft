-- What a marketplace service was made with and keeps (decision 0214): its image, and the megabytes it holds on its server,
-- which a placement, a move, a spread and a failover count as taken there. Null for a service from before: it holds nothing.
ALTER TABLE marketplace_services
    ADD COLUMN image text,
    ADD COLUMN memory_mb bigint CHECK (memory_mb >= 0);
-- What a server's services hold is read wherever its room is judged.
CREATE INDEX marketplace_services_by_server ON marketplace_services (server) WHERE server IS NOT NULL;
-- Whether each server's agent said, when it last called, that it runs services. An older control plane does not name it, and
-- every server reads as running none until its agent says otherwise.
ALTER TABLE servers ADD COLUMN runs_services boolean NOT NULL DEFAULT false;
