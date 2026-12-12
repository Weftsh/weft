-- Production's own key, rotated alone (decision 0187): how many times each project's was rotated, and the generation
-- each revision was given. New tables: an older control plane never reads them, and hands out generation 0's keys,
-- which this one takes while a project's key was never rotated.
CREATE TABLE app_key_rotations (
    project text PRIMARY KEY,
    generation bigint NOT NULL,
    rotated_by text NOT NULL,
    rotated_at bigint NOT NULL
);
CREATE TABLE app_key_given (
    project text NOT NULL,
    revision text NOT NULL,
    generation bigint NOT NULL,
    PRIMARY KEY (project, revision)
);
