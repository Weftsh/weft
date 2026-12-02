-- Idempotency keys on writes (decision 0031): one row per key and scope (whose the key is), taken by one
-- insert-if-absent so two requests with one key never both run (specs/tla/Idempotency.tla). The answer is
-- kept sealed: some answers carry a token shown once.
CREATE TABLE idempotency_keys (
    scope text NOT NULL,
    key text NOT NULL,
    fingerprint text NOT NULL,
    taken_at bigint NOT NULL,
    status integer,
    body bytea,
    PRIMARY KEY (scope, key)
);
CREATE INDEX idempotency_keys_by_age ON idempotency_keys (scope, taken_at);
