-- When Weft gives up its own SSH key to a server (decision 0251, specs/tla/SshKeyGivenUp.tla): whether the team wants the
-- key kept, from which install on the key counts, and the installs over SSH, a row for each until a newer one begins.
-- Only added to: every connection from before counts as kept, and so does one an older control plane makes beside this.
ALTER TABLE server_connections
    ADD COLUMN keep_key boolean NOT NULL DEFAULT true,
    ADD COLUMN key_mark bigint NOT NULL DEFAULT 0;
CREATE TABLE ssh_installs (
    server text NOT NULL REFERENCES server_connections (id) ON DELETE CASCADE,
    stamp bigint NOT NULL,
    began_at bigint NOT NULL,
    worked boolean,
    PRIMARY KEY (server, stamp)
);
