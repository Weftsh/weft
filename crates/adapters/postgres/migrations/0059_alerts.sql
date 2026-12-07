-- Alerts by email (decision 0100). The addresses each team's alerts go to: waiting for the token whose digest is kept
-- until its time, or confirmed. The outbox: an alert of an activity entry, written with it when its team has a
-- confirmed address, claimed under a lease (`due` is when it may be claimed again, `tries` the claim's token), the
-- addresses it was mailed to, and gone once it ends (`specs/tla/AlertOutbox.tla`). And each alert mail sent, by team
-- and time, a day of them, for the hourly cap.
CREATE TABLE alert_addresses (
    team text NOT NULL,
    address text NOT NULL,
    added_at bigint NOT NULL,
    confirmed_at bigint,
    token_digest text UNIQUE,
    token_until bigint,
    seq bigserial NOT NULL,
    PRIMARY KEY (team, address)
);

CREATE TABLE alerts (
    id bigserial PRIMARY KEY,
    team text NOT NULL,
    at bigint NOT NULL,
    by_whom text NOT NULL,
    what text NOT NULL,
    why text NOT NULL,
    done boolean NOT NULL,
    tries integer NOT NULL DEFAULT 0,
    due bigint NOT NULL,
    sent_to text[] NOT NULL DEFAULT '{}'
);

CREATE INDEX alerts_due ON alerts (due);

CREATE TABLE alert_mails (
    team text NOT NULL,
    at bigint NOT NULL
);

CREATE INDEX alert_mails_team ON alert_mails (team, at);
