# 42. Self-hosting in one command

The release of flow 40, its control plane archive packed with the dashboard's build beside `weft-control-plane` and
`weft`, and `self-host.sh` stamped with its version, served on :4799. The stack of the other flows runs beside it, so
ports 4700 to 4703 are taken. The database is a new one in the stack's Postgres (`CREATE DATABASE weft_selfhost`),
which this sandbox can run without systemd. `tools/e2e/systemctl` stands in for systemd, as in flow 41, and the
first deploy clones through the GitHub stand-in.

```sh
curl -fsSL http://127.0.0.1:4799/v0.1.0-rc.1/self-host.sh | PATH=$STAND_IN:$PATH WEFT_RELEASES_URL=http://127.0.0.1:4799 \
  WEFT_ADDRESS=127.0.0.1 WEFT_DATABASE_URL=postgres://weft@127.0.0.1:55432/weft_selfhost bash
echo WEFT_GIT_BASE=http://127.0.0.1:4701 >> /etc/weft/agent.env && systemctl restart weft-agent   # the stand-in
export WEFT_API_URL=http://127.0.0.1:4704 WEFT_TOKEN=$(cat /etc/weft/token)
weft projects create hello --repo acme/site && weft deploy hello
curl -H 'Host: hello.127-0-0-1.sslip.io' http://127.0.0.1/
curl -fsSL http://127.0.0.1:4799/v0.1.0-rc.1/self-host.sh | PATH=$STAND_IN:$PATH WEFT_ADDRESS=127.0.0.1 bash   # again
```

The first run took 11 s. It said `port 4700 is held by weft-control-pl, so the control plane takes 4704 instead`,
waited for it to answer with its own token, connected this server (`srv_31r6h3022m20722q`), ran the install script
the control plane made for it, waited for it to call in, and printed the dashboard's address, the apps' names under
`127-0-0-1.sslip.io`, where the token is, the steps for GitHub sign-in and the warning about plain HTTP.
`control-plane.env` and `token` were 0600 root, the control plane ran as `weft-control-plane` and the agent and router
as `weft`, the router on 80 and 443, the dashboard answered 200 at :4704, and `weft servers list` showed the server
online with agent `0.1.0-rc.1`. The site answered `<h1>site v1</h1>` with its own header 0.54 s after `projects
create` (it has no build step). Run again with no settings given (16 s), it kept the token and the key (the same
digests), `WEFT_LISTEN=0.0.0.0:4704`, the database, the releases address, the server and two lines added by hand to
the settings, restarted the control plane (a new process id), and the deployment was still listed and served. With
one byte of the control plane's archive changed it said `... does not match its SHA256SUMS (00f93e..., not 82fb1e...):
nothing was installed`, exited 1, left `weft-control-plane` as it was, and removed its download folder.

The first try found two faults, both fixed before the runs above: a port held by a program named like the control
plane counted as free, so it chose 4700, where the stack's control plane was; and the wait took the stack's `/healthz`
for its own. Any holder now counts, and the wait is for an answer to its own token. Postgres from the system's packages
(the default) is not run here: it needs systemd to start it. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Self-hosting in one command: `curl .../self-host.sh | bash` on this machine, with the release of flow 40 served on :4799 (the control plane's archive holding the dashboard), a database in the stack's Postgres and the stand-in for systemd; the control plane on 4704 (4700 to 4703 being the stack's and its stand-ins', and it said so) as its own user, the settings 0600 and the token 0600, this server connected to it and installed by its own script and online in 11 s; a first deploy of the static site answering 200 at `hello.127-0-0-1.sslip.io` on port 80; run again with no settings given, the token, the key, the port, the server, two lines of my own and the deployment all kept; a control plane archive changed by one byte refused, nothing replaced and nothing left in /tmp
- Result: Pass (decision 0060), after two fixes: the port check let a control plane that was not ours count as free, and the wait took any answer on the port for ours
