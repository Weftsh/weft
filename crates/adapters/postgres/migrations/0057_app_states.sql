-- What each server last said of the apps it serves (decision 0097): for which team and when, and each app's state
-- (running, frozen or waking), its last visit and how long it may go unvisited before it freezes, both absent when
-- not known or never. A server's word is kept whole in place of the last, and only when it was said later.
CREATE TABLE app_state_words (
    server text PRIMARY KEY,
    team text NOT NULL,
    at bigint NOT NULL
);

CREATE INDEX app_state_words_team ON app_state_words (team, at);

CREATE TABLE app_states (
    server text NOT NULL REFERENCES app_state_words (server) ON DELETE CASCADE,
    project text NOT NULL,
    revision text NOT NULL,
    awake text NOT NULL,
    last_visit bigint,
    freeze_after_seconds bigint,
    PRIMARY KEY (server, project, revision)
);
