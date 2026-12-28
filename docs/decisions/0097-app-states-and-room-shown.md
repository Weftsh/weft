# 0097: Which apps run, idle and sleep, and how many more fit

Date: 2026-12-06. Status: accepted.

## Question

The PRD's lifecycle is "Building → Running → Idle → Frozen → Waking → Running; plus Failed", and its lesson from Heroku
is "Sleeping without warning ... Ours: ... quota usage visible in the dashboard and CLI." Weft froze idle apps
(decision 0017) and showed none of it: no surface said whether a preview was running or frozen, when it would freeze,
or how many more apps a server could take. Decision 0017 left "showing which apps are frozen in `weft deployments list`"
for later, because it needed the agent to say. Who knows each app's state, how does it reach the control plane, and what
does each surface say?

## Decision

- **The router says what it knows, the agent sends it.** The router decides when an app freezes and holds its requests
  while it wakes (decision 0017), so it knows each app's mode and when it was last visited. It adds both to the load
  report it writes for the agent every second (`apps` in `<data>/load.json`: `open`, `frozen`, `waking` or `starting`,
  and the last visit, which is when the router first saw the app when nobody has visited it since). The agent's own
  record of what it froze (`frozen.json`) wins over the router's word, which is a second old; an app with no web
  process, which the router does not freeze, runs.
- **What a server says of each routed app it serves** (`weft_domain::ServerApp`): running, idle, frozen or waking, its
  last visit, and how long it may go unvisited before it freezes (its route's `freeze_after_seconds`). An app is
  **idle** once it may freeze and nobody has opened it for a minute (`IDLE_AFTER`); it then freezes when its time is
  up. An app that never freezes is running however long nobody opens it.
- **The agent sends all of it**, on its own route (`POST /v1/agent/apps`), whenever what it would say of any app
  changes (an app came or went, froze, woke, turned idle or was visited again) and at least once a minute, so the
  control plane can tell the time left before a freeze from the last visit without being told every visit.
- **The control plane keeps each server's last word** (`AppStateStore`, in memory or in Postgres, migration 57), in
  place of what it said before, unless what it holds was sent later (two control planes, or a retried request, never
  put an older word back). Nothing acts on it: it is what people read, so a newest-wins register needs no model. A word
  older than three minutes (`FRESH_MS`) is not shown: a server that stopped calling says nothing of its apps. Since
  decision 0178 one thing acts on a word as it arrives: a starting spread serves once its own server says the
  production's current revision runs there, a compare-and-set in the spread store, so no model of the register is
  needed for it either.
- **Every surface says it.** Each deployment has `app` in the API (`deployments.list`), and so in the MCP tools: its
  state, the server that says so, its last visit, and how long it may go unvisited. `weft deployments list` shows the
  lifecycle in its status column (`building`, `running`, `idle`, `frozen`, `waking`, `failed`, `skipped`, or `ready`
  for a build no server runs now), with a line under an idle one ("idle for 10 minutes: freezes in 5 unless someone
  opens it") and a frozen one ("frozen: the next visit wakes it"). The dashboard says the same on each deployment.
- **Room is counted by what apps set aside.** Placement sets 512 MB aside on its server for a project's production and
  256 MB for its previews, all its preview branches together (decision 0024), whether they run or sleep. Each server
  says, in the API (`room` on `servers.list`), the CLI and the dashboard, how many more productions or projects'
  previews its free memory holds, or that it is full and new apps wait for another server, and how many of the apps
  it serves run, are idle, frozen or waking (`states`).
  Since a project says its own memory (decision 0257), what is said names the free memory and the two figures it counts
  with, and a server is full only under 128 MB, the least an app is set to; one whose agent takes no figures is full
  once neither of the two fits.

## Why

- The router already decides idleness and the agent already reads its report every second (decision 0035): one more
  field in a file both read costs no new channel, and the router's word is the one the freeze follows.
- Sending on change and once a minute keeps the control plane's word as fresh as the freeze it warns of, at the cost of
  one small request a minute per server; sending every visit would cost a request per visit.
- Counting room by reservation, not by the memory processes use at the moment, says what placement will do: a server
  whose apps are all frozen still holds their room, so a person is told the number the next deploy meets.

## Consequences

- A frozen app keeps its room on its server. Freezing saves memory the server's processes use, which the metrics show,
  not room for placement; giving frozen apps' room to others is a change to placement (`specs/tla/Placement.tla`).
- The last visit is the router's: a router that restarts counts an app's idle time from its start.
- A deployment served on two servers at once (an app moving, decision 0071) shows the more awake of their words.
