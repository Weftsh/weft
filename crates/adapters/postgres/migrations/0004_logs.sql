-- What a project's processes printed, already redacted by the agent: the newest lines of each project, in
-- the order they were sent. Older lines are deleted as new ones arrive (weft_ports::KEPT_LOG_LINES).
CREATE TABLE log_lines (
    seq bigserial PRIMARY KEY,
    project text NOT NULL,
    revision text NOT NULL,
    process text NOT NULL,
    at bigint NOT NULL,
    text text NOT NULL
);
CREATE INDEX log_lines_by_project ON log_lines (project, seq);
