-- The values of DNS-01 challenges servers asked the control plane to publish (decision 0101), each kept by
-- (server, name, value) until its lease runs out (`until`, milliseconds), and forgotten at the next store after that.
CREATE TABLE challenges (
    server text NOT NULL,
    name text NOT NULL,
    value text NOT NULL,
    until bigint NOT NULL,
    PRIMARY KEY (server, name, value)
);

CREATE INDEX challenges_until ON challenges (until);
