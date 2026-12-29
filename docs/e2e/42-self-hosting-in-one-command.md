# 42. Self-hosting in one command

The release of flow 40, its control plane archive packed with the dashboard's build beside `weft-control-plane` and
`weft`, and `self-host.sh` stamped with its version, served on :4799. The stack of the other flows runs beside it, so
ports 4700 to 4703 are taken. The database is a new one in the stack's Postgres (`CREATE DATABASE weft_selfhost`),
which this sandbox can run without systemd. `tools/e2e/systemctl` stands in for systemd, as in flow 41, and the
first deploy clones through the GitHub stand-in.

```sh
curl -fsSL http://127.0.0.1:4799/v0.1.0-rc.1/self-host.sh | PATH=$STAND_IN:$PATH WEFT_RELEASES_URL=http://127.0.0.1:4799 \
  WEFT_ADDRESS=127.0.0.1 WEFT_DATABASE_URL=postgres://weft@127.0.0.1:13432/weft_selfhost bash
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
(the default) is not run here: it needs systemd to start it. This part was last run on 4 December 2026.

## The quick start's own commands

"On a server of your own" in [the quick start](../quick-start.md), each command as it stands on the page, with the
published release. What this sandbox has to change first, and nothing in the commands themselves:

- `tools/e2e/systemctl` copied to `/usr/local/sbin`, first on `sudo`'s path, and Postgres (already installed from the
  system's packages) started by hand, as the stand-in starts only Weft's units. `sudo` keeps the sandbox's proxy settings.
- The repositories come from the GitHub stand-in: `WEFT_GIT_BASE=http://127.0.0.1:4701` in `/etc/weft/agent.env`, then
  `systemctl restart weft-agent`. Without runc's network here the agent waits a minute for its runtime service before it
  calls in, and runs apps as plain processes.
- For sign-in, `WEFT_GITHUB_URL` and `WEFT_GITHUB_API_URL` name the stand-in beside the OAuth app's two settings.

What it showed: the script took 1 min 56 s, took port 4700, needed no setting, and ended with "Weft 0.1.35 is running on this
server", the dashboard's address, the apps' names under `192-0-2-2.sslip.io` and where the token is. With `WEFT_TOKEN` alone
set, `weft projects create`, `weft deploy` and `weft deployments list` made a repository of one `index.html` live, the
line with `*` naming `https://hello-7h7awf7q.192-0-2-2.sslip.io`; `http://` there answered 200 with the page.
`weft deploy` prints the preview's address, `main--hello-…`, which answered 401: the page says which of the two to open.

The four failures: `weft servers diagnose <id>` said online, the release and the last call; `weft deployments logs` ended
with the failing command's own words; a repository that is not there read "was not found: check the branch, and that Weft's
GitHub App reads it if it is private (`weft github repos`)" in `weft deployments list`, and `weft github repos` said that the
App is not set up; and the list said `building` until the address answered.

Before sign-in was set up, `/v1/auth/github` said "Sign-in is off". After `systemctl restart weft-control-plane` and
`weft members add octocat`, octocat signed in at :4700 and saw the projects. Step 1's block, run whole in a new login
shell, failed twice before the page had its two additions: `no API token` without the `export` line, and `Connection
refused` without the wait, as the control plane answers 0.2 s after systemd has started it. With both it added octocat.

The domain, with bind (`named`) on 127.0.0.1:53 serving `example.com` with the page's two A records and nothing else of
Weft's, asked through a `resolv.conf` of its own (`unshare -m` and a bind mount): `getent hosts` printed the server's
address for both names. The page's block with `WEFT_DOMAIN=apps.example.com` took 25 s and listed `hello` under
`apps.example.com`. By those records `http://hello-<scope>.apps.example.com` answered 200, the preview's address under
`preview.apps.example.com` 401, and the sslip.io address that had answered 200 before the run 404.

Not run: a certificate (no authority reaches this sandbox, so `https://` had none), records at a real DNS provider, HTTPS
in front of the control plane, GitHub itself, and registering a GitHub App.

## Run again over settings added by hand

This checkout's programs packed as release 0.0.2106 and served on :4799, on the stack's Postgres and under
`tools/e2e/systemctl`, as in the first part. Then five lines more in `/etc/weft/agent.env` (`WEFT_GIT_BASE` with a
password in it, `WEFT_DISK_FLOOR` twice, an empty `WEFT_CPUS=` and a comment), two in `/etc/weft/router.env`, and
`self-host.sh` again, twice:

```
left out of /etc/weft/agent.env, which every install writes afresh: WEFT_GIT_BASE WEFT_DISK_FLOOR. Add again what you still want, then: systemctl restart weft-agent
left out of /etc/weft/router.env, which every install writes afresh: WEFT_TRUSTED_PROXIES WEFT_ROUTER_SCHEME. Add again what you still want, then: systemctl restart weft-router
```

The second run (23 s) said these two lines on standard error and neither the password nor the agent's token. The first
run and the third, with nothing added, said nothing of settings. Both files were as the first run had left them, but for
the agent's token, which is new each time, and the server was online. Last run 29 December 2026.

## Last run

- Date: 2026-12-29
- Flow: `self-host.sh` run again over settings added by hand to `agent.env` and `router.env`, then once more with nothing added
- Result: Pass: the names alone, once each, with what to do, then nothing. The quick start's commands and the first part (a port that is taken, settings kept, a changed archive refused) were not run again
