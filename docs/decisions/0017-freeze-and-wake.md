# 0017: Idle previews freeze, and the next request wakes them

Date: 2026-12-02. Status: accepted; the default idle time is provisional (an open question in the PRD).

## Question

The PRD: "App idle N minutes → frozen to the customer's S3 (or disk). Next request → router holds it,
restores, serves; branded waking page after 2 s." Per app, always on or freeze after N idle minutes; previews
freeze by default, production stays on; auth runs before wake; a held request is served or gets a retryable
503, never dropped. Only the router sees requests, and only the agent runs processes. Which decides, how do
they agree, and what does frozen mean while apps are plain processes (decision 0005)?

## Decision

- **The router decides, the agent acts.** The router knows when each app last had a request and what it
  has in flight, so it decides that an app is idle: open, nothing in flight or held, and no request for
  longer than its route's `freeze_after_seconds`. It marks the app frozen first, so it holds every request
  that arrives from then on, and only then asks the agent to freeze it. A request for a frozen app is held
  while the router asks the agent to wake it. An answer counts as in flight until its body has gone back,
  so a long download or a stream is never cut. A request counts as held until it goes to the app or its visitor
  leaves. (Changed 21 December 2026: hyper drops a request whose visitor leaves where it waits, and one that left
  while its app woke stayed counted, so that app never froze again. What a request counts is given back when the
  request is dropped, wherever that is; `FreezeWakeMC.must-fail-leaky.cfg` is the version before.)
- **They talk over a Unix socket in the data directory** (`<data>/agent.sock`), one JSON command a
  connection (`weft_contracts::AgentCommand`: hello, freeze, wake). The agent records a freeze in
  `<data>/frozen.json` before it stops anything, and clears it only once a woken app listens, so its reconcile
  loop, and the next agent after a restart, never starts a frozen app. Launching, reconciling, freezing and
  waking one app take turns in the agent (changed 28 December 2026, below: until then those of every app did).
- **One command per app at a time, fenced by the router's boot.** The router sends a wake only once the
  freeze is answered. Each command carries the router's boot (random, per start); a router that starts says
  hello first and serves no app until the agent has answered with what is frozen. The agent carries out a
  command only if it comes from the boot it heard last, so a freeze sent just before a router restart lands
  before the new router learns what is frozen, or not at all.
- **The handshake was modelled before it was built** (`specs/tla/FreezeWake.tla`): no request is ever sent to
  or being served by a stopped process, a frozen app stays stopped, and every held request is served or gets
  a retryable error, across a router restart. Four naive versions must break: the agent freezing on its own
  timer, a reconcile loop that ignores the record, a wake sent before its freeze is answered, and commands
  without the boot. The router's modes are `weft_domain::MODE_TRANSITIONS`, equal to the model's table by test.
- **Frozen means stopped while apps are processes**: a wake starts the app again from its build (the PRD's
  spin-down fallback). The checkpoint to the bucket (CRIU) comes with the container runtime, behind the same
  handshake.
- **Defaults.** Previews freeze after 15 idle minutes (`WEFT_FREEZE_PREVIEWS_AFTER` on the control plane, in
  minutes, or `never`); production never freezes. An app on several hosts freezes only if every host's route
  lets it, after the longest limit. The PRD leaves the number open: Heroku slept free apps after 30 minutes,
  and a preview is usually looked at in short bursts, so 15 holds more previews on a small server; it is a
  setting, and this record is where to change the default.
- **What a visitor sees.** The preview's sign-in or bypass check runs first, so nobody unauthorised, and no
  bot, wakes anything. A browser waits up to 2 s, then gets a waking page (503 with `Retry-After: 2`) that
  reloads itself while the wake goes on; anything else waits up to 30 s, then gets a retryable 503. An app
  that cannot start gets a retryable 503 that names no reason; the reason goes into the project's logs.

## What this leaves for later

- Checkpoint and restore with the container runtime, snapshots in the customer's bucket, and the PRD's wake
  target (p95 under 2 s); today a wake takes as long as the app takes to start.
- A per-project setting (always on, or N minutes) in the API, CLI and dashboard, and showing which apps are
  frozen in `weft deployments list`, which needs the agent to report them.

## Changed 28 December 2026: each app has a turn of its own

One turn was for every app on a server, and whoever had it kept it while an app began to listen, up to
`WEFT_START_TIMEOUT_SECONDS` (60). So every frozen app's visitors waited for whatever deploy, wake or restart was slow
beside them, and then for each other's (issue #1600). How slow one app is may only be that app's wait.

- **These take the turn of their app, and no other's:** its launch, its wake, its freeze, its restart after a crash, a
  replica more or fewer, and the disk floor's stop. Two of them on one app never overlap; on two apps they do.
- **The house-keeping looks at every app at once**, and no turn begins while it does. It waits for no app in that look, and
  leaves the apps whose turn was taken as they are until its next one, a second later. What it then stops or starts it
  stops or starts in that app's turn, one app after another; before a start it looks again whether the app is still to
  run. One thread keeps house at a time.
- **A removed preview's build is deleted** only while nobody has a turn and nobody keeps house (decision 1000).
- **A move is told that an app stopped here** (decision 0071) only while nobody has that app's turn: a wake that began
  before the move did may be about to start it.
- **What turns share is held for a moment, never while an app is waited for:** a port is picked and claimed in one step, and
  stays claimed until the app listens on it or its snapshot's record holds it; and the table the router reads is copied
  and written in one step, so none is older than the one before it.

`specs/tla/AppTurns.tla` holds this, with the one turn of before among the versions that must fail.
`bins/agent/src/turns_tests.rs` tries it on the agent.

A crashed app still waits for the crashed app before it to listen or fail, as the house-keeping starts one at a time.
