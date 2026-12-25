# The stack

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
tools/e2e/repos.sh            # three git repositories: acme/site (static), acme/shop (a Node server with a cron), acme/edge (a build output with middleware)
tools/e2e/up.sh               # Postgres on :55432, a GitHub stand-in (sign-in, the App, git) on :4701, control plane on :4700 (answering DNS on :5353), agent srv_a, router on :8080
source tools/e2e/env.sh       # $W is the CLI with the operator's token; r HOST PATH asks srv_a's router; ready PROJECT waits
tools/e2e/down.sh             # afterwards: stops Weft and the apps its agents ran (they outlive the agent, decision 0034)
tools/e2e/down.sh --wipe      # the same, and stops Postgres and removes its data and $WEFT_E2E: the next up.sh starts from nothing
```

The agent runs its apps in containers when it is root and runc is installed, as here, and says so as it starts:
"apps run in containers, each held to its limits" (decision 0047). `runc --root $WEFT_E2E/data-a/containers/state
list` shows them, and `down.sh` removes them. As anyone else it runs them in containers held to no limits, and
without runc as plain processes (`pgrep -f '^node server.js'` finds those).

`WEFT_E2E_PROFILE=release` on all of them runs release builds (`cargo build --release -p ...` first), which is how
anything timed is run (flow 22).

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
