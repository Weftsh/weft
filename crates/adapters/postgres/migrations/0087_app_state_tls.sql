-- Per-host TLS/ACME standing on each server's last word (decision 0210).
ALTER TABLE app_state_words
    ADD COLUMN tls text NOT NULL DEFAULT '[]';
