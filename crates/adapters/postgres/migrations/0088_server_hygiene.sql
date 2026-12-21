-- Each server's last Server Hygiene & Patch Status report (decision 0212): for which team and when, with the
-- structured posture checks as JSON in the domain's own shape. A server's word is kept whole in place of the last,
-- and only when it was said later.
CREATE TABLE server_hygiene (
    server text PRIMARY KEY,
    team text NOT NULL,
    at bigint NOT NULL,
    body text NOT NULL
);

CREATE INDEX server_hygiene_team ON server_hygiene (team, at);
