# 0043: The agent's claim is held until something changes

Date: 2026-12-03. Status: accepted and built (`specs/tla/HeldClaim.tla` first, then the `ChangeFeed` port, the
control plane's hold and the agent's loop).

## Question

An agent asked for work every five seconds (`WEFT_POLL_SECONDS`), and read its routing table on the same turn. So
a deploy waited up to five seconds before any server started it, and a promote, a rollback or a domain added took
up to five seconds to reach the router: measured on the e2e stack with release builds, a static site took 4.9 s
from `weft deploy` to being served, almost all of it the wait, and a promote 5.0 s. Decision 0003 left room for
the control plane to hold the claim open; how should it, with control planes sharing one Postgres?

## Decision

- **The claim is held.** An agent's claim says how long it may be held (`wait_seconds`, at most 20) and which
  routing table it has (`routes`, the `ETag` its last `GET /v1/agent/routes` was answered with). The control plane
  subscribes to its team's changes first, then claims and compares the table, as it always did. A job, or a table
  that is not the agent's, is answered at once. Otherwise it waits until a change of the team is heard, checks
  again (a change elsewhere in the team that leaves this server's table and queue as they were keeps it waiting),
  and answers with the job, or with `changed`, or with nothing when the hold runs out: on a timer, and on the
  control plane's clock whenever something wakes it, so time a test's clock passes in one step ends the hold at the
  next change and the server calls in again. A claim without `wait_seconds`, from an older agent or a test, is
  answered at once, as before.
- **Every change through the API is announced, after it is made.** A request with a team that changed something
  (any method but GET and HEAD answered with success, the agent's log lines, lease renewals and claims aside)
  announces that team once its handler has returned, so the store has the change before anyone is woken. Since #1623 its
  answer does not wait until the other control planes are told (below). GitHub's
  webhook, which has no team, announces for everyone; the autoscaler and the moves loop, which act on their own,
  announce each team whose servers or moves a turn changed, in the turn itself, so a step that stands in for their
  timers in a test announces as they do.
- **Other control planes hear through the store.** With Postgres, an announcement is also `NOTIFY weft_changes`
  with the team as payload, and each control plane `LISTEN`s. When its listening connection drops and comes back
  (what it missed is unknown), it wakes every held claim. In memory there is one control plane and nothing to tell.
  This is the `ChangeFeed` port, with an in-memory fake, the Postgres adapter, and one contract. Changed 21 December
  2026: the listener was a task the Postgres adapter started and nobody held, so one that ended left a control plane
  that heard of nothing made on another. The port now hands it back as a future, which is one of the control plane's
  loops: the process stops, to be started again, when it ends.
- **The agent's loop.** It reads the routing table, runs what it says, and claims with a hold, again and again;
  an answer at once with nothing changed comes from a control plane that does not hold claims, and the agent
  waits its poll interval before asking again. Its log lines are sent and its apps reconciled every second on a thread
  of their own, so neither a held claim nor a job delays them. The lines go first, and the thread waits for no other's
  turn with the apps: while a deploy's launch has it, until its app listens, the apps are left for the next second and
  the lines go on. Whatever wakes it, the agent reads the table at once; only the claim after it is spaced out, four at
  once and then one every quarter second (`bins/agent/src/held.rs`), so a control plane that keeps answering at once is
  not asked in a loop. Every call to the control plane gives up after fifty seconds (the longest hold and thirty more),
  so one that stops answering mid-call cannot stall the agent.
- **When the agent reads its table** (Changed 25 December 2026). It read it with every claim, so an idle server had the
  control plane make its table twice a turn: once for the read, once to compare. A claim that carried the table's
  `ETag`, was held, and ended with nothing has just had the two compared: the agent claims again with the table it has,
  and does all else a turn does (`bins/agent/src/table.rs`). What changed between the two claims, or was heard by nobody
  (a server gone quiet), is found by the next claim's first look. So is a table of a later release that the agent cannot
  read (`unread.rs`): the `ETag` is a digest of the bytes sent, so it is never the one the agent has. After anything
  else it reads: `changed`, a job, a release to take, an error, an answer at once with nothing, a table with no `ETag`,
  a claim not held because a move waits on this server, and as it starts. A job is handed out before the table is
  compared, so the agent also reads as the job starts, beside it, and the job is not reported before that read has
  ended, whether or not it failed.
- **While a job runs** (Changed 21 December 2026) no claim is made, since a server does one job at a time, and a build
  may take an hour. Until then the agent also read no table and reconciled nothing meanwhile: a member removed, a
  share link revoked, a firewall rule or a rollback reached the router only once the build ended, and an app that
  crashed stayed down as long. Now a thread beside the job reads the routing table every two seconds
  (`bins/agent/src/claimed.rs`) and says how far the server has got with its moves as it renews the job's lease
  (decision 0071), and the apps are reconciled every second as ever, but for the revision being built
  (`bins/agent/src/building.rs`): its processes start before any table names them, so it is left as it is until a table
  read after the job's report says whether it is routed. An app routed to a revision whose build is not here goes on
  as it was until it is, since the job that builds it waits for this one (decision 0036). `specs/tla/HeldClaim.tla` and `specs/tla/AppsWhileBuilding.tla`
  hold both, each with the way it was as a `must-fail` config. The two seconds are a poll, not a held call: it asks
  nothing new of a control plane, and only of a server with a job running.
- **While no claim is held, the table is read at least every two seconds** (Changed 28 December 2026, #1815), whatever
  the agent is doing and however long that takes: how long an app takes to start, to listen or to stop never decides when
  the router learns of a change. A loop of its own looks every tenth of a second (`read_if_due`, `bins/agent/src/table.rs`)
  and reads once two seconds have passed since anybody's last read, or since the end of a claim that was held with the
  table on disk. So with reads answered, 2.5 seconds is the longest without one, and an idle server, whose claims are held,
  asks for nothing more. It lets the thread beside a job and the claim loop's next try go first. After a read that failed
  the next comes after the agent's poll interval, also where it was the agent's first, and the failure is logged once
  until a read works.
  - Who may ask is for the router at once, whatever the apps are doing. What runs here is for the apps as soon as the
    claim loop is done with the ones before: if the table was read since, it goes over them once more, then claims. Once
    only, so a table that moves at every read keeps no claim from being made: the claim says the `ETag` of the table the
    apps were last gone over with, and a newer one is answered `changed`.
  - A revision is routed once something will start it. While the apps are being gone over, with an older table and for as
    long as the slowest takes, a read that names one that does not answer yet leaves the app on the one that does: a
    rollback would otherwise take visitors from a revision that answers, hold them for 30 seconds and refuse them.
    Whoever goes over the apps next first writes the table whole. So a promotion waits as long as the pass under way
    does, and its app is up meanwhile. A revision that answers is routed at once, and so is one whose app answers with
    none. This holds for every read, also beside a job, where a rollback waits for the house-keeping's next pass.
  - One that a job is building is not routed until a table read after the job's report.
  - An app that is to leave this server is served here as before until whoever goes over the apps comes to it: the router
    would hold its visitors from the read on, and only that stops it, for the control plane to be told (decision 0071).
  - Held by `specs/tla/HeldClaim.tla` (`must-fail-waits`), `specs/tla/HeldRevision.tla`, `specs/tla/TableTag.tla` (the
    look before a claim, #2373), and `following_tests.rs` and `not_yet_tests.rs` in `bins/agent/src`.

- **What a server says of its apps goes beside its claims** (Changed 28 December 2026, #1842). The agent sent its apps'
  minutes, what they wrote to disk and what they are doing one after another and claimed only then, so a deploy right after
  another waited 1.0 to 1.6 s for the server to say what the last one did, 70 ms from the database. The thread beside a job
  sent the last of the three itself, and a build and its report waited for that as they ended. Now whoever has something new
  asks for it to be sent and goes on (`bins/agent/src/sending.rs`).
  - Each of the three has a thread of its own, so there is one call of a kind at a time and no older word comes after a
    newer one. Asked for while a call is under way, it goes once more after it, with what there is to say then.
  - They are asked for where they were sent before: once a turn has taken a table and gone over the apps, and by the thread
    beside a job after each table it reads. No clock asks, so an agent that cannot take its table sends none and its server
    reads offline (1416).
  - What was not taken goes with the next one asked for. An agent told to stop sends what its last job left to say: at
    most two calls of a kind one after another, the one under way and the one asked for meanwhile. Where the control plane
    answers neither, that is 100 s, past the 90 s systemd gives it, which then ends it. It says its apps' states anew once
    it starts again. The agent before took 115 s.
  - The log lines are sent in the turn itself, before its claim, as ever.
  - Held by `specs/tla/AgentReports.tla`, `bins/agent/src/sending_tests.rs` and a scenario in
    `specs/features/deployments.feature`.

## Why

- `specs/tla/HeldClaim.tla` holds the order: subscribe, then read; announce after the write; tell every control
  plane. Each of the three naive orders loses a wake-up (`must-fail` configs), and a lost wake-up is a deploy that
  waits for the hold to run out. The hold running out is given no fairness in the model: it is for lost
  connections, never how news arrives.
- Comparing the table's `ETag` after subscribing closes the gap between the agent reading its table and its claim
  arriving: a promote in that gap is otherwise announced to nobody (the `unordered` design, at the protocol's
  level). The `ETag` is the control plane's own digest of the bytes it sent, so agents and control planes of
  different versions never compare their serialisations.
- Fewer requests, not more: an idle agent asked twice every five seconds (routes, claim); held, it asks twice
  every twenty, and at once when something of its team changes. Since 25 December 2026 it asks once.

## Consequences

- Measured on the e2e stack with release builds (`tools/bench/turnaround.py`, docs/e2e.md flow 22), from the
  command to srv_a's router answering with the change:

  | | Polling every 5 s | Held |
  | --- | --- | --- |
  | `weft deploy`, a static site | 4.9 s | 0.08 to 0.13 s |
  | `weft deploy`, a Node server (most of it Node starting) | 3.7 to 5.8 s | 0.46 to 0.58 s |
  | `weft promote` | 5.0 s | 0.016 to 0.022 s |
  | `weft rollback` | 1.05 s | 0.017 to 0.022 s |
  | A promote made on a second control plane, heard through `NOTIFY` | | 0.016 to 0.029 s, and the same once every Postgres connection was cut and came back |
  | A request's log line in `weft logs` | up to 5 s | 0.6 to 1.0 s |

  An idle agent uses 0.2% of a CPU. The CLI's own call is 7 to 15 ms of each.
- A job whose lease ran out is handed to another server on the next claim that checks, as before; with claims
  held, that can be up to twenty seconds after the lease ran out (it was up to five). Leases are thirty seconds.
- A server counts as offline after sixty seconds without a claim (`OFFLINE_AFTER`); a held claim arrives at
  least every twenty. Since 1416 its metrics, its disk and its apps' states count as a claim does.

Changed 21 December 2026: a server's agent has one claim for work and one for deliveries that look again at a change of
its team (`Hold`, `bins/control-plane/src/changes.rs`); a newer one takes the older's place. Each look makes the team's
whole routing table, one statement of Postgres (below), and nothing counted the claims held: with one server's key a tenant
could hold thousands and have each made again by every change it made itself, which every other team then waited behind.
A claim whose place was taken is answered with nothing as its hold runs out, not at once: two agents with one server's
key (a server copied whole) would otherwise take the place from each other as fast as they could ask. To the model that
is a hold that ran out, which it lets happen at any moment, so `HeldClaim.tla` stands as it is.

Changed 26 December 2026 (#1066): a look is one statement (`LOOK`, `crates/adapters/postgres/src/routing_look.rs`,
decision 0265), whatever the team has: what its table is made of, its jobs that wait, whether it has a bucket, and whether
any team's build ran out of its last attempt or ended with nobody told. Nearly always there is none of these and the table
has not moved, and then the look is all that the queue and the table cost, with no transaction. Where there is one, the
claim goes on as before, and the table is read again after it, in one statement too, as the claim may have placed an app
or ended a build. A lease of another team's that ran out with attempts left is not asked about: it is that team's to hand
on, and while its servers are all away it would have every claim of every team go on for nothing.

Changed 27 December 2026 (#1065): so is a look while a build waits that the server cannot take, but for at most three
statements more. One preview that no server takes had every server of its team go through all of a claim, about a dozen
statements, with each look for as long as it waited. Now such a look first reads what `projects.list` reads (one
statement), which of the builds that wait are of a removed deployment, and, where the control plane bills, the team's plan
(`bins/control-plane/src/http/anything_here.rs`); with no plan on, the team's live apps are read too. All are read after
the claim has subscribed, so what changes after them wakes it. Where nothing was removed, the plan holds nothing back and
`WhereTo::nothing_for` says "nothing", the look is over: nothing is written, and the table it read is the one compared.
Otherwise the claim goes on, as it does at once where a lease ran out or an ended build is untold. A build that could be
handed out cost those statements once more, until #1427 (below). `nothing_for` may only ever say "nothing" when it is sure, whatever
it costs to go through the claim in vain: a claim wrongly left out is a build that waits for good, since no change comes
to wake it. A read that fails is a 503.

Changed 27 December 2026 (#1411), **servers call in at moments of their own**: every claim was held for the same 20
seconds, so servers cut off together, as a control plane that starts again does to all of them, called in together from
then on, and the pages of the dashboard waited for a connection each time. Now a claim is held until its server's own
moment, which comes round every 20 seconds and is made from the server's id and what the claim is for (`held_for`,
`bins/control-plane/src/changes.rs`), by the control plane's clock. A server's first claim is so held for some part of
the 20 seconds, and each one after a hold that ran out for nearly all of them, which costs no turns. One after a claim
that a change or a job answered ends at the next moment too: held for 2 to 20 seconds, about 11 on average, where it was
20, so each such answer costs its server about half a turn more. Nothing is remembered, and control planes that share a
store agree. No claim is held for less than two seconds for this, since an agent takes an answer
within one for a control plane that holds none: a claim made less than two seconds before its server's moment is held for
some other part of the turn, and the next one meets the moment. One made within a quarter of a second before it is held
for all of the 20 seconds, since control planes' clocks differ by about as much. The agents that are out there need
nothing new. A claim of a random length was the other way: servers would come apart over some turns, and each turn after
that would be shorter for good. A change of the team still wakes every claim at once, and to the model this too is a hold
that ran out, so `HeldClaim.tla` stands as it is.

Changed 27 December 2026 (#1427): **a build is handed out by what the look has just read** (`Builds::claim_by_look`,
`crates/application/src/offers.rs`), not by reading it all again, which is 12 statements fewer for each build. Where a
lease ran out or an end is untold, where one of the builds that wait was removed, or where the plan holds a deploy back,
the claim reads all of it for itself as before (`Builds::claim_for`), and a deploy held back ends in its team's turn. What
the look read only chooses the job, so what changed since is found by the steps that take it, which are as they were: the
memory is set aside only on the server the app is on by then, the queue hands a job to one server, and a deploy's
deployment is read once more when its job is taken. Nothing asks that of a rebuild or a prebuild, so while one waits, or
as one is made for a server at work, the claim reads after the look what was removed. The plan is read once, by the look,
and judged again as the deploy goes live (decision 0087). The models stand as they are.

Measured again 27 December 2026 (#1431), after #1423 to #1430 took statements out of these calls: release builds of
a81c1d3c, one real agent and no other server (docs/e2e/210-*). With the database 70 ms a trip away, as production's is
(72 to 73 ms through the stack's relay), and "before" on 8415291a, the same day (#1069):

| | Before | Now | Aim (#1422) |
| --- | --- | --- | --- |
| A promote's and a rollback's call, with a token as the CLI makes it, by its `Server-Timing` | 1.2–1.3 s | 432–438 ms | under 500 ms |
| until the router serves it | | 0.45–0.54 s | |
| The same with a session and an `Idempotency-Key`, as the dashboard makes it | | **504–658 ms** | under 500 ms: missed (#1623) |
| until the router serves it | | 0.59–0.82 s | |
| `weft deploy` of a static site until served, the first after a start | | 9.7 and 11.2 s | none |
| the eighth to the tenth in a row after it, two runs | 11.4 s, one deploy | **5.6–6.9 s**, two of six within the aim | 6 s: missed (#1624, split into #1628 to #1631) |
| the eleventh to the sixteenth, two runs | | 5.3–6.5 s | |
| four in a row after sixty promotes and rollbacks more | | 5.1–5.5 s | |

The "before" figures are #1419's, from another machine and set-up, so the two columns do not say what #1423 to #1430
gained. Its 11.4 s was one deploy, with the agents of a hundred played servers paused, timed by `turnaround.py deploy`,
which asks for the status all the while and is slower at this distance; those beside it are timed by `switch`.

All of a promote's time is trips one after another: six with a token, seven with a session and a key, and one or two more on
a connection that has not seen the key's two statements. A deploy on well-used connections is 0.9 s for the call, 2.1 s for
the claim that is handed it, 0.9 s for the build with its log lines, 1.5 s for the report, and 0.25 s until the router has
it. On newer ones each statement costs a second trip, to prepare it, and ten connections take turns: 129 were prepared
during the first deploy after a start, and 22 still during the tenth.

With the database next door it is no slower than 8415291a on the same machine and data, taken in turn: a deploy 0.13 to
0.19 s, 0.15 in the middle of twenty (0.14 to 0.24, 0.16), a promote and a rollback 0.025 to 0.043 s, 0.032 in the
middle (0.031 to 0.048, 0.037). The first table's figures, 0.08 to 0.13 s and 0.016 to 0.022 s, were not reached there
by either commit in these runs. In the first run of the day the new one had a deploy in 0.12 to 0.17 s, and a promote
and a rollback in 0.019 to 0.027 s.

Changed 28 December 2026 (#1623), **the answer of a call through the API does not wait for `NOTIFY`**: claims held on the
control plane that made the change hear of it before the answer, as ever, and the others are told beside it
(`Changes::announce_aside`), once the change and the answer under its `Idempotency-Key` are in the store. A control plane
that stops ends only once all is told (`all_told`; `Tell`, `Leave` and `HeldClaimMC.must-fail-leaves.cfg` in the model). One
that is killed in between tells nobody, as one killed between the write and the `NOTIFY` did before, and claims held
elsewhere then hear as their hold runs out. The key's two statements are prepared as a connection opens (decision 0268). So
a promote and a rollback with a session and a key wait for six trips one after another, on a new connection as on an old
one (`database_trips_writes_fresh_tests.rs`). Measured as in docs/e2e/210-*, on release builds, 70 ms a trip, one real
agent and no other server, ten promotes and ten rollbacks in turn with a session and a key, on 27a39c1f and on it with this
change, the same day and data:

| | Before | Now, two runs |
| --- | --- | --- |
| The call, by its `Server-Timing` | 502–657 ms, 580 in the middle | 434–441 ms; 435–441 ms and one of 506 |
| until the router serves it | 0.52–1.44 s, 0.68 in the middle | 0.45–1.19 s, 0.61; 0.47–1.12 s, 0.67 |

The one of 506 ms waited a trip for a connection: its `db` was as the others'. Each change also wakes the agent's claim and
the loops, which now and then have all of the ten connections for a moment. Of 164 more calls none took 480 ms.

Measured again 28 December 2026 (#1631), after #1628 to #1630 had connections prepare a deploy's statements while they are
idle (decision 0268): the ten deploys in a row of #1431, from one minute after a start, the same way and at the same
distance, on another machine. `weft deploy` of a static site until served, two runs of each:

| | a81c1d3c (#1431) | d5f5c36f | 446c49b1, six statements more (#1631) |
| --- | --- | --- | --- |
| the first after a start | 9.7 and 11.2 s | 7.2 and 7.2 s | 8.4 and 7.2 s |
| the eighth to the tenth, aim 6 s | 5.6–6.9 s | **6.2–6.7 s**, none of six within it | **6.3–6.5 s**, none of six |
| the first less the middle one of those, aim 1 s | 3.1 and 4.8 s | 0.6 and 0.8 s | **2.0** and 0.7 s |
| statements prepared during the first | 129 | 90 and 106, of them 36 and 40 by idle connections | 112 and 98, of them 45 and 39 |

On this machine the commit before #1628, 8f403957, took 9.9 s for the first and 6.8–7.5 s for the eighth to the tenth, in
one run. What still takes the time is not the statements:

- **A deploy right after another waits for the agent**, which says its apps' metrics, disk and states of the last one before
  it claims: the claim began 1.0 to 1.6 s after the deploy was answered, in nine of nine (#1842). Six seconds apart, once a
  claim is held, a deploy takes **5.04–5.14 s**, five of five. The first after a start finds a claim held too, so the third
  row flatters it: against those it is 2 s slower.
- **A build and its report wait for the apps' states** where the agent sends those beside them. The 8.4 s was one such: the
  new table was read a second after the report was answered (#1842).
- **A minute after the start the connections are not all prepared** yet: 62% was there, and all after 88 to 96 s (#1843).

Measured again 28 December 2026 (#1842), once a server claims without waiting until what it says of its apps is taken: the
same ten deploys, from one minute after a start, on one machine and the same data, release builds, 70 ms a trip:

| | 3d2f073c | With #1842, two runs |
| --- | --- | --- |
| the first after a start | 5.5 s | 4.9 and 5.0 s |
| the second to the seventh | 6.3–7.0 s | 4.9–5.0 s |
| the eighth to the tenth, aim 6 s | 6.3–7.0 s, none of three within it | **4.92–4.96 s**, all six |

With the three calls never answered at all, three deploys in a row took 4.8 to 4.9 s; the agent before served neither of
two within 30 s.

Measured again 28 December 2026 (#1631), with all of that and with every idle connection prepared half a minute after a
start (#1843): the ten deploys in a row of #1431 from one minute after a start, the same way, on another machine. **Both
limits of #1631 hold**: the first deploys after a start are as fast as later ones.

| | a81c1d3c (#1431) | 1553ca34, two runs |
| --- | --- | --- |
| the first after a start | 9.7 and 11.2 s | 5.08 and 5.09 s |
| the eighth to the tenth, aim 6 s | 5.6–6.9 s, two of six within it | **5.07–5.08 s**, all six |
| the first less the middle one of those, aim 1 s | 3.1 and 4.8 s | **0.00 and 0.01 s** |
| statements prepared during the first | 129 | 28 and 36, none of them by idle connections |

No call that the build waited for prepared one. They are of the control plane's loops and of the claim for deliveries, but
for `SELECT team FROM servers` in one run: `/v1/agent/apps` asks it for an agent on the operator's token alone, beside the
build.
