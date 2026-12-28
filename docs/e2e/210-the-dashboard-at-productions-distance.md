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

Then the same with `50 50`, and with `50 50 apart`, which has the servers call in again at moments of their own after the
second `up.sh`. Without it they all do at once, as after a real control plane starts, and come apart within a turn of 20
seconds (decision 0043). Each says once a minute how its apps are. With `busy` as well, they are visited and print
something too, and each server says so (decision 1416). In place of the two timings, or before them:

```sh
node web/dashboard/scripts/lists-timing.mjs http://127.0.0.1:4700 mona    # three minutes: both lists, and who of mona's is not online
node web/dashboard/scripts/lists-timing.mjs http://127.0.0.1:4700 hubot   # then the same of hubot's, which mona's run never sees
```

After its line `ready`, `two-teams.mjs` says each call of an agent that failed: those cut off by `up.sh`, and no other. To
count what the servers ask, `alter system set log_statement = 'all'` and `select pg_reload_conf()` in the stack's Postgres,
and its log is `/tmp/weft-e2e-pg/log`. For servers with nothing at all to do, `delete from jobs where state = 'queued'` and
`update agent_rollouts set stage = 'all', revision = revision + 1`: on this stack a release never leaves its first stage.

A real agent beside them: `tools/e2e/server.sh start b`, flow 1's project `site` deployed there, and flow 22's `deploy` and
`switch` with `ROUTER=http://127.0.0.2:8080` exported, before the database is moved away and after. Then a member signed in to
a preview is removed (`$W members remove`), and is refused there.

How long a deploy, a promote and a rollback take by themselves (decision 0043) is timed with one real agent and no
`two-teams.mjs`: `up.sh` without `WEFT_E2E_SRV_A=0`, flow 1's `site`, then once more with `WEFT_E2E_DATABASE_DELAY_MS=70`,
and 20 s for the agent to call in. With `W` exported, as a member (`$W members add octocat`; `WEFT_TOKEN` the token
`weft login` keeps, `SESSION` the browser's `weft_session` cookie, which is the dashboard's way), one at a time:

```sh
# Ten times, each after "site v<n>" was committed and pushed to $WEFT_E2E/git/acme/site.git. `deploy` asks for its status all
# the while, which is slower at this distance: `switch` only asks the router.
tools/bench/turnaround.py switch site "site v<n>" -- deploy site
# Ten times in turn, $ID the deployment before the newest, 1.5 s apart: the call's Server-Timing, and when it is served.
tools/bench/turnaround.py call site "site v<n-1>" -- promote $ID
tools/bench/turnaround.py call site "site v<n>" -- rollback
SESSION=<cookie> tools/bench/turnaround.py call site "site v<n-1>" -- promote $ID   # and `-- rollback`
```

The first deploys after a start (#1631): `up.sh` again, a minute after `/healthz` first answered, and ten deploys, each as soon
as the one before was served. Six seconds apart they took a second less until #1842, as the agent then holds a claim. What was prepared
is in Postgres's log with `alter system set log_min_duration_statement = 0`: each `parse`, by an idle connection where it
stands between two `set_config` of `lock_timeout`.

After the last rollback, promote $ID and then the newest: a deploy after a rollback waits for a promote (decision 0040).

Before its `down.sh --wipe`,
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

## Last run

- Date: 2026-12-27
- Flow: The dashboard at production's distance (decision 0042, "Fast by construction"), on 8415291a: `up.sh` on Postgres, release builds, two teams of 50 projects on 50 servers each, ten connections, the database 70 ms a trip away, a build waiting in each team. No agent's call was refused and every server of mona's read online throughout; hubot's were looked at in a run of their own, on e4f3bc0d, for three minutes just after a start, and all fifty read online. Postgres's log has 11 statements for each server every 20 seconds, its deliveries claim and the uptime checks among them (53 on 25 December without that claim), and 7 with nothing waiting and the release gone out. Then both lists were under 400 ms in all of 86 calls. With the build waiting and the release in stages, 20 of 238 were over (#1412), and just after a start, when every server calls in at the same moment, 59 of 110 (#1411). A Variables tab never opened took 416–587 ms (#1412). A real agent beside them, with the database next door: a deploy served in 0.09–0.10 s, a promote and a rollback in 0.016–0.020 s, a removed member refused after 16 ms, as decision 0043 has it; at 70 ms a trip 18–26 s, 3.3–6.5 s and 0.9–1.6 s (#1422). The walk by hand was last done on 25 December, on 8b758403, and passed
- Flow, since #1411 (the same day, its branch): `50 50` without `apart`, the lists timed for three minutes after the second `up.sh`, twice, and once on the commit before it with the same data. Work and deliveries claims came in all of the 20 seconds from the second minute on, where deliveries had come in 10; every server of mona's read online throughout; what the lists took is in decision 0042
- Flow, since #1412 (the same day, its branch): `50 50 apart`, a build waiting in each team and the release in stages, on one stack before and after. Both lists under 240 ms each time for three minutes (8 of 120 were over 400 before); a Variables tab never opened 398 ms in the middle of thirty tries and over half a second in the first two (19 before); every server of both teams read online and no agent's call was refused. Claims waited 10.2 s for a place in the middle and 16.1 at most; a real agent beside them had a promote after 1.5–9.4 s (1.8–4.6 before) and a deploy after 16.7–20.0 s (16.7–20.8)
- Flow, a deploy, a promote and a rollback by themselves (#1431, 2026-12-27, a81c1d3c): one real agent, no other server, 70 ms a trip. The CLI's promote and rollback answered in 432–438 ms by `Server-Timing` (1.2–1.3 s before) and served after 0.45–0.54 s; the dashboard's in 504–658 ms, over the aim of 500 (#1623). `weft deploy` served after 9.7 and 11.2 s as the first after a start, 5.6–6.9 s as the eighth to the tenth, over the aim of 6 s in four of six (#1624, split into #1628 to #1631), 5.3–6.5 s as the eleventh to the sixteenth, and 5.1–5.5 s after sixty promotes and rollbacks more (11.4 s before, on another machine and timed another way: decision 0043). With the database next door no slower than 8415291a on the same machine: a deploy 0.15 s in the middle (0.16), a promote and a rollback 0.032 (0.037)
- Flow, since #1416 (2026-12-28, its branch): `50 50 apart` with development builds, the lists timed for a minute from 40 s after the second `up.sh`, before and after on the same data. `projects.list` 208 ms at most (481 before), `servers.list` 298 (587), a report 5.6 s in the middle and 6.8 at most (1.1, 1.8), every server of mona's read online throughout, hubot's not looked at, and no agent's call was refused. With `busy`: 460 and 612 at most (1,638 and 1,911), and five of mona's fifty read offline at some moment just after the start (two before); with `WEFT_DATABASE_MAX_CONNECTIONS=30` none, and 159 ms at most. Again with `busy`, once a server's reports counted as a sign of it: three minutes at 70 ms a trip and at 100, main, the branch before that and since on the same data. Read offline after the first minute 58 times at 70 ms on main and 30 since; at 100 ms 372 on main, 1,470 before it and 118 since; `projects.list` 505 ms at most at 70 ms (2,781 on main), `servers.list` 567 (2,961)
- Flow, since #1623 (2026-12-28, its branch, release builds): one real agent, no other server, 70 ms a trip. Ten promotes and ten rollbacks with `SESSION` answered in 434–441 ms by `Server-Timing` (502–657 on the commit before it, the same day) and served after 0.45–1.19 s, 0.61 in the middle (0.52–1.44, 0.68). In a second run one of the twenty took 506 ms, having waited for a connection; of 164 more calls none took 480. A second control plane on :4710 that was sent SIGTERM as it had answered one (three times) left with status 0, and the agent held on :4700 had it served after 0.60–0.68 s
- Flow, the first deploys after a start (#1631, 2026-12-28, d5f5c36f, release builds): one real agent, no other server, 70 ms a trip, ten deploys in a row from a minute after a start, twice. The first served after 7.2 s both times (9.7 and 11.2 in #1431), the eighth to the tenth after 6.2–6.7 s, over the aim of 6 s in all six: each waits 1.0–1.6 s until the agent has said what the last one did and claims (#1842). Six seconds apart 5.04–5.14 s. Prepared during the first: 90 and 106 statements (129), 36 and 40 of them by idle connections, which a minute after the start had 62% of theirs (#1843). With six statements more in `AT_REST` 8.4 and 7.2 s, and 6.3–6.5 s. `projects.list` 20 times in the first minute after a start, three times each in turn, by `Server-Timing`: 149–151 ms in the middle and 158 at most, on 8f403957, before #1628, 148–151 and 156
- Flow, what idle connections have prepared a minute after a start (#1843, 2026-12-28, its branch, release builds): one real agent, no other server, 70 ms a trip, read from Postgres's log as above. All 549 statements, 61 on each of nine connections, after 27–28 s in three starts, five connections at once at most (315–329 of them after 60 s on 4afb0396, in four). `projects.list` 20 times in that minute, twice each in turn: 150 and 151 ms in the middle, 225 and 277 at most (150 and 151, 364 and 366)
- Flow, a deploy right after another (#1842, 2026-12-28, its branch, release builds): one real agent, no other server, 70 ms a trip, ten deploys in a row from a minute after a start. Two runs: the eighth to the tenth served after 4.92–4.96 s, all six within the aim of 6 s, and the first after 4.9 and 5.0. On 3d2f073c between them, the same machine and data: 6.3–7.0 s and 5.5. With a proxy that never answered the agent's metrics, disk and apps calls, three in a row took 4.8–4.9 s with the server online, and one call of each kind was under way; the agent of 3d2f073c served neither of two within 30 s
- Flow, the first deploys after a start again (#1631, 2026-12-28, 1553ca34, release builds), once #1842 and #1843 were in: one real agent, no other server, 70 ms a trip, ten deploys in a row from a minute after a start, twice. The first served after 5.08 and 5.09 s (9.7 and 11.2 in #1431), the eighth to the tenth after 5.07–5.08 s, all six within the aim of 6 s, and all twenty after 5.05–5.12. Prepared during the first: 28 and 36 statements (129), none by idle connections, which were done, and none by a call that the build waited for. `projects.list` 20 times in the first minute after a start, twice each in turn, by `Server-Timing`: 149 and 150 ms in the middle, 249 and 232 at most, on 8f403957, before #1628, 149 and 150, 249 and 232
- Result: Pass for idle servers, #1411, #1412, #1631 and #1842; what missed its aim is in #1422 and #1532, and in the first minute after a start
