-- What each server last measured of each revision's files on its disk (decision 0082): how many changed after its
-- build was kept, their size and where, as JSON in the domain's own shape, with when the server sent it. A measure
-- with nothing in it is not kept.
CREATE TABLE disk_writes (
    project text NOT NULL,
    revision text NOT NULL,
    server text NOT NULL,
    writes text NOT NULL,
    at bigint NOT NULL,
    PRIMARY KEY (project, revision, server)
);
