-- What each app did by the minute (decision 0054): one row per deployment, server and minute, the last its agent
-- sent; a project's rows from more than a day before its newest are deleted as new ones are written.
CREATE TABLE metric_minutes (
    project text NOT NULL,
    revision text NOT NULL,
    server text NOT NULL,
    minute bigint NOT NULL,
    requests bigint NOT NULL,
    ok bigint NOT NULL,
    redirects bigint NOT NULL,
    client_errors bigint NOT NULL,
    server_errors bigint NOT NULL,
    p50_us bigint NOT NULL,
    p95_us bigint NOT NULL,
    bytes_out bigint NOT NULL,
    cpu_ms bigint,
    memory_mb bigint,
    PRIMARY KEY (project, minute, revision, server)
);
