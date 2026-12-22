-- Confirmation mails sent (decision 0100, changed 21 December 2026): each by its team and address, kept a day, so
-- naming an address over and over, or removing it and naming it again, mails it only so often. Apart from
-- `alert_addresses`, whose row goes when the address is removed.
CREATE TABLE alert_confirmations (
    team text NOT NULL,
    address text NOT NULL,
    at bigint NOT NULL
);

CREATE INDEX alert_confirmations_team ON alert_confirmations (team, at);
CREATE INDEX alert_confirmations_address ON alert_confirmations (address, at);
CREATE INDEX alert_confirmations_at ON alert_confirmations (at);
