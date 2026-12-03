-- Each build's output, kept with its deployment (decision 0053): the newest lines of each of a project's builds
-- written to last, beside the project's stream, which has them too.
CREATE TABLE build_log_lines (
    seq bigserial PRIMARY KEY,
    project text NOT NULL,
    revision text NOT NULL,
    at bigint NOT NULL,
    text text NOT NULL
);
CREATE INDEX build_log_lines_by_revision ON build_log_lines (project, revision, seq);
