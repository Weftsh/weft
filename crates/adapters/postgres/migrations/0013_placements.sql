-- Placement (decision 0024): the memory each server's agent reports, and the server each app (a project's
-- production, or its previews) is built and served on. Only added to: an older control plane ignores both.
ALTER TABLE servers ADD COLUMN memory_mb bigint;

CREATE TABLE placements (
    project text NOT NULL,
    environment text NOT NULL,
    server text NOT NULL,
    memory_mb bigint NOT NULL,
    placed_at bigint NOT NULL,
    PRIMARY KEY (project, environment)
);
