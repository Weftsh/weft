# 210. The dashboard at production's distance

As root, on an empty stack that is open to sign-up, with nothing else at work on the machine:

```sh
cargo build --release -p weft-control-plane -p weft-agent -p weft-router -p weft-cli; pnpm --dir web/dashboard build
export WEFT_E2E_PROFILE=release WEFT_E2E_SRV_A=0 WEFT_OPEN_SIGN_UP=1
tools/e2e/down.sh --wipe; tools/e2e/repos.sh; tools/e2e/up.sh
node web/dashboard/scripts/two-teams.mjs 15 5 &      # goes on until it is stopped; wait for its line `ready`
WEFT_E2E_DATABASE_DELAY_MS=70 tools/e2e/up.sh        # the same data, now far away; wait 25 s for every server to call in
node web/dashboard/scripts/api-timing.mjs http://127.0.0.1:4700 mona     # two minutes
node web/dashboard/scripts/flow-timing.mjs http://127.0.0.1:4700 mona
```

Then the same with `50 50`, once as it is and once with `WEFT_DATABASE_MAX_CONNECTIONS=40`. Before its `down.sh --wipe`,
`kill %?two-teams`: `down.sh` leaves that script alone, and the next one needs its port, 8080. A call's
`db` stays what it was, and its `total` less its `db` is what it waited for a connection. On a commit
from before #1047, `metrics.full` is given up there after 30 s. To time another commit, build it in a worktree, copy its four programs to `target/<name>` and its
`web/dashboard/out` here, and give `WEFT_E2E_PROFILE=<name>`. One older than bdb9dcb5, as b5f901f0 is, refuses `keep_key`:
take it out of `server()` in `two-teams.mjs` for that run.

By hand, signed in as `mona` at 1280 and 375 pixels: both lists, a project and each of its tabs, a reload on each, a new
tab. Sign out in one tab with another open: the other shows the sign-in page by itself, and `weft_kept` in the browser's
storage holds nothing. Sign in as `hubot`: nothing of mona's is there. Then a second control plane on :4710 with the first's
environment (`/proc/<pid>/environ`) but for `WEFT_LISTEN` and `WEFT_DNS_LISTEN`: a session signed out at :4700 gets a 401
from :4710 at its next call, and a member removed at :4700 a 404 for the team's project.

Last run 25 December 2026: see below.

## Last run

- Date: 2026-12-25
- Flow: The dashboard at production's distance (decision 0042, "Fast by construction"): `up.sh` on Postgres, release builds, two teams of 15 projects on 5 servers each (`two-teams.mjs` plays their agents), then the database 70 ms a trip away. On 8b758403 the lists of projects and servers answered in 330–370 and 240–400 ms (3.8 and 2.4–2.6 s on b5f901f0, before epic #398). Not within their aim: `metrics.full` (10.7 s, #1047), `app_key.get` and `marketplace.list` (#1048), a page seen before (64–73 ms after its HTML when reloaded, 104–117 in a new tab, #1049), and every call while agents hold all the connections: 5 s with 50 servers a team (#1069). By hand at 1280 and 375 pixels: both lists, a project's eight tabs, each reloaded, a new tab; signed out in one tab, the other showed the sign-in page by itself and nothing was kept; signed in as another person, nothing of the first was there. With a second control plane on the same database, signing out and removing a member on one were refused by the other at its next call
- Result: Pass for the lists and by hand; what missed its aim is in #1047, #1048, #1049 and #1069
