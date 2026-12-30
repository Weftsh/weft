# The stack

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
tools/e2e/repos.sh            # three git repositories: acme/site (static), acme/shop (a Node server with a cron), acme/edge (a build output with middleware)
tools/e2e/up.sh               # Postgres on :13432, a GitHub stand-in (sign-in, the App, git) on :4701, control plane on :4700 (answering DNS on :5353), agent srv_a, router on :8080
source tools/e2e/env.sh       # $W is the CLI with the operator's token; r HOST PATH asks srv_a's router; ready PROJECT waits
tools/e2e/server.sh start b   # another server, when a flow needs one: srv_b at 127.0.0.2:8080 (below)
tools/e2e/down.sh             # afterwards: stops Weft and the apps its agents ran (they outlive the agent, decision 0034)
tools/e2e/down.sh --wipe      # the same, and stops Postgres and removes its data and $WEFT_E2E: the next up.sh starts from nothing
```

The agent runs its apps in containers when it is root and runc is installed, as here, and says so as it starts:
"apps run in containers, each held to its limits" (decision 0047). `runc --root $WEFT_E2E/data-a/containers/state
list` shows them, and `down.sh` removes them. As anyone else it runs them in containers held to no limits, and
without runc as plain processes (`pgrep -f '^node server.js'` finds those).

`r` and `host` take a project's bare host, `shop.weft.localhost` or `feature--shop.preview.weft.localhost`, for the address it
has, with its scope or its custom domain (decision 0195), and any other host as it is; `curl` needs `$(host shop.weft.localhost)`.

`up.sh` starts whole, whatever was run before it, or starts nothing and says why:

- It makes the repositories itself when `$WEFT_E2E/git` is not there, and leaves them as they are when it is, with what a
  flow has pushed. Running `repos.sh` first still works, and makes them anew.
- The cloud stand-in keeps its servers and floating IPs in `$WEFT_E2E/cloud.json`, which goes when a new database is made.
- It stops this checkout's programs, of every profile, as `down.sh` does. A port that something else still holds after five
  seconds, a stack of another checkout for example, is named with its program and what stops it.
- What the database holds is sealed under `$WEFT_E2E/secret-key`. Where Postgres runs and that key is gone, it says how to
  begin with an empty database.

`server.sh` starts another server beside srv_a, with its agent, its router and all that they need. Do not put one together
by hand: what is left out shows as something else.

```sh
tools/e2e/server.sh start b                    # srv_b at 127.0.0.2:8080; c is srv_c at 127.0.0.3, and so on
WEFT_CPUS=1 tools/e2e/server.sh start b        # again, with one processor; its apps run on meanwhile
HCLOUD_TOKEN=e2e-hetzner $W clouds connect hetzner --region fsn1 --max-servers 2 && $W servers create hetzner
tools/e2e/server.sh start 1                    # the server with number 1 in the Hetzner stand-in, at 127.0.1.1:8080
WEFT_TOKEN=<its token> HCLOUD_TOKEN=<its account's> tools/e2e/server.sh start 2    # another team's: refused without both
tools/e2e/server.sh stop b                     # its agent, router and apps, and no other server's
```

- It comes back once `weft servers list` says the server is online; after 30 seconds it gives up, with the end of the
  agent's log. `up.sh` stops these servers with the rest: start them again after it.
- Its apps run as plain processes (`WEFT_RUNTIME`), it says it has 2048 MB (`WEFT_MEMORY_MB`) and as many processors as this
  machine (`WEFT_CPUS`), and it takes repositories from the GitHub stand-in (`WEFT_GIT_BASE`): each as the caller sets it.
- With `WEFT_RUNTIME=containers` two servers can run one deployment at once where the machine has cgroup v1: each has
  cgroups of its own there. On cgroup v2 they cannot, and the second one's app ends in `container's cgroup is not empty`.
  `tools/e2e/server.sh runc b exec <container> <command>` runs a command in a container of srv_b, where plain `runc` fails.
- `WEFT_E2E_HTTPS=1` has its router on :8443 too. A router sends a request on to the port it listens on itself, so every
  server of a stack has the same one; `WEFT_E2E_ROUTER_PORT=80` is for a stack without srv_a (`WEFT_E2E_SRV_A=0`).
- Its programs get no `HTTP_PROXY`, `HTTPS_PROXY` or `ALL_PROXY`, through which an agent may not reach the control plane.
  `WEFT_E2E_PROXY=1` hands them on, for a build that needs them (npm, a git host outside).
- For a server from the cloud it puts `/usr/local/lib/weft/edge-addresses` in place, without which edge mode refuses the
  server; `down.sh` takes it away. An account scales by itself unless told otherwise, and removes a server that stays idle:
  the script says so, and `$W clouds scaling hetzner off` ends it.

The last lines of `up.sh` say how to sign in to the dashboard (`$W members add octocat`, and reload the page), how to ask the database
(`psql postgres://weft@127.0.0.1:13432/postgres`), and how to get a second team: start it with `WEFT_OPEN_SIGN_UP=1`
(before `tools/e2e/up.sh`, or `tools/factory/stack.sh up --keep-data`), then sign another login in.

`tools/e2e/login.mjs` signs anyone in with the stack's own `weft login` and no browser. It prints the folder their token is
in, and ends with 1 and the CLI's words when they may not sign in:

```sh
$W members add mona                          # or a login nobody added, with WEFT_OPEN_SIGN_UP=1: on a team of their own
mona=$(node tools/e2e/login.mjs mona)
env -u WEFT_TOKEN WEFT_CONFIG_DIR=$mona $W whoami    # the operator's token, set by env.sh, would win over the folder
```

A call to the agent API as a server makes it is signed, which curl cannot do (decision 0181). `tools/e2e/as-server.mjs` can,
as a server whose agent has not called yet; one folder is one server, as its key pair is kept there:

```sh
mkdir a; (umask 077; $W servers install-script <server> | sed -n 's/^WEFT_AGENT_TOKEN=//p' > a/key)
node tools/e2e/as-server.mjs a GET /v1/agent/routes      # the status, then the body
node tools/e2e/as-server.mjs a POST /v1/agent/claim body.json
```

`WEFT_E2E_PROFILE=release` on all of them runs release builds (`cargo build --release -p ...` first), which is how
anything timed is run (flow 22). To all of them it is a folder in `target/`: `WEFT_E2E_PROFILE=v0.1.11` runs the `weft`,
`weft-control-plane`, `weft-agent` and `weft-router` in `target/v0.1.11`, of a release or of another commit.
`tools/factory/stack.sh up` takes it too. It builds `debug`, `release` and any profile `Cargo.toml` defines, and starts what
is in a folder of another name as it is, with this checkout's dashboard. Where one of the four is missing it changes nothing
and says so.

Everything lives in `$WEFT_E2E` (`/tmp/weft-e2e` unless set). Tokens are made there, readable by you alone,
and never put on a command line. `FREEZE_MINUTES=1 tools/e2e/up.sh` starts it with previews freezing after
a minute. Postgres runs as the `postgres` user in `/tmp/weft-e2e-pg` (CLAUDE.md, "Known fixes"). Signing in with
GitHub goes to a stand-in (`tools/e2e/github.mjs`) whose page takes any login typed in, so `weft login` and the
dashboard can be signed in to as anyone; a member is added with `$W members add <login>`. When the dashboard
has been built (`pnpm --dir web/dashboard build`), the control plane serves it at `http://127.0.0.1:4700/`.

`WEFT_E2E_ACME=1` (with `WEFT_E2E_HTTPS=1`) points srv_a's router at an ACME stand-in on :14000
(`tools/e2e/acme.mjs`, decision 0101), which proves each name as Let's Encrypt does, an HTTP-01 answer asked of the
router on :8080 or a DNS-01 value asked of the control plane's name server on :5353, and signs with the stack's
throwaway authority; without it the router's directory leads nowhere.

Custom domains are checked (decision 0098) through a DNS stand-in on :5354 (`tools/e2e/dns.mjs`), whose records a
flow makes with `POST :4708/_stand-in/records`, and HTTPS on :8443, where srv_a's router listens with
`WEFT_E2E_HTTPS=1`. `tools/e2e/cert.sh <host>` signs a certificate for a host with the stack's throwaway authority
(`$WEFT_E2E/ca`, which the control plane trusts in place of the system's roots) and starts the router again to serve
it, as its ACME client would have.
