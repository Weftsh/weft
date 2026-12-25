# 12. The agent restarts

Send requests every 50 ms while you stop `weft-agent` with `TERM`, as an upgrade does, and start it again:
every request answers, and the app is the same process before and after (`pgrep -f '^node server.js'`).
Count the project's log lines, restart the agent with no traffic, and count again: the same number. On the
last run all 200 requests answered 200. The first run of this flow failed: a clean stop stopped every app (502
until the agent was back), and systemd's default `KillMode` would have killed them anyway (decision 0034).

Then freeze and wake through the restarted agent: with `counter`'s production allowed to freeze after a minute
(`$W projects update counter --freeze-production 1`), restart the agent, leave counter idle, and it freezes (its
container gone, in the agent's `frozen.json`); restart the agent again and a visit wakes it (200 in 0.39 s). Until
3 December 2026 neither happened: the restarted agent had heard no hello and refused every freeze and wake as from
a router that was gone, so the router took counter for frozen while it ran (uptime checks found it "asleep") and
answered its visitors 503 "could not be started" until the router itself restarted. The agent now answers such a
command `unheard`, and the router says hello again and asks once more (`specs/tla/FreezeWake.tla`, `HeardAgain`).

## Last run

- Date: 2026-12-03
- Flow: The agent restarts (an upgrade) and every app keeps serving; it freezes and wakes them as before
- Result: Pass, in containers (decision 0034), after a fix: a restarted agent refused every freeze and wake
