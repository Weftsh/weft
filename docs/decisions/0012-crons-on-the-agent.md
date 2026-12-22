# 0012: Crons run on the agent that serves production, at most once per server

Date: 2026-12-02. Status: accepted; what an agent that cannot reach the control plane fires changed by decision 0177.

## Question

The PRD has `vercel.json` crons "become cron jobs on the same schedule, invoked as HTTP GET requests to the
path, as on Vercel", and weft.sh says they carry over as written. Until now they were read and listed as
"not run yet". Where does a schedule fire, and what happens when servers restart or production moves?

## Decision

- The agent on each server checks once a minute, on a thread of its own (a long build never holds it up),
  for the production builds on its own server. Previews never run crons, as on Vercel.
- A check covers the minutes after the agent's watermark up to now, and calls each cron whose schedule
  matches one of them once. A server that was down calls a missed cron once when it is back (looking back a
  week at most).
- The watermark is written to `<data>/crons.json` before any call is made, so a restart never calls a minute
  twice. If it cannot be written, nothing is called.
  Changed 21 December 2026: a watermark more than five minutes past the server's clock was left by a clock that was
  ahead (a machine started before its time was set, one restored from a snapshot) and counts as none. It used to hold
  every cron on the server back, with nothing said, until the time passed it. The project's logs say how far ahead the
  clock was; a cron it ran early runs again at its time. A clock put back five minutes or less still runs nothing twice.
- The call is a GET through the router beside the agent, to the production host, so the deploy's rewrites
  and headers apply: `user-agent: vercel-cron/1.0`, and `Authorization: Bearer <CRON_SECRET>` when the
  revision has that variable. Redirects are not followed; a call may take as long as Vercel's longest
  function. Its answer goes into the project's logs from the process `cron`.
- Schedules are read as Vercel reads them (`weft_domain::CronSchedule`, UTC): a schedule Vercel would refuse
  (names such as `MON`, a sixth field) stops the deploy when `vercel.json` is read.
- `specs/tla/CronFiring.tla` holds it: at most once per server, only where production has been, and a
  settled production fires, whatever its server's clock said before.
  Changed 21 December 2026: a move (decision 0071) has two servers route production, so the model has moves too, and
  holds that the one production is placed on fires, up to the switch and from it on, and never the other.
  Changed 22 December 2026: which productions are on this server is still the newest table's word, and the crons of each
  are those of the deployment the router serves it with (`routes_as_served`). A deployment promoted a moment before, or
  while the agent worked on another job, had its crons called through a router that still sent them to the older one.
  `specs/tla/Promotion.tla` holds it (`CronsOfWhatIsServed`).

## Why

- Apps keep serving when the control plane is down, and so do their crons: the agent uses the last routing
  table when it cannot fetch a new one, and production cannot move while the control plane is down. Since decision
  0177 production can move off a server that is cut off, so an agent that cannot fetch a table fires nothing, and
  calls each cron it missed once when it next fetches one.
- The agent already knows which builds it runs; no new job type, queue or control-plane timer is needed.

## What this gives up

- Exactly once across servers. In the minute production moves to another server, both can call the same
  cron (TLC finds the trace). Vercel makes no stronger promise, and says a cron handler should be idempotent.
  If exactly once is ever needed, the calls become jobs in the control plane's queue with one idempotency key
  per scheduled minute (`specs/tla/JobLease.tla` already holds leases to one holder).
- Cron jobs as one-off containers (the PRD's "Workloads" row): today a cron is a request to the running app,
  which is what `vercel.json` crons are. Schedules for worker commands (platform.json, Procfile) come with the
  jobs API. (Decision 0095 runs them, by this same check, as `weft run` runs a command.)
