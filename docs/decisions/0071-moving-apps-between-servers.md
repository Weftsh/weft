# 0071: Moving apps between servers

Date: 2026-12-05. Status: accepted.

## Question

The PRD: "Level 2, servers. When a server crosses its threshold, the autoscaler adds a server. In v1 whole apps move to
it"; "Scale in quietly. Sustained low load moves apps off a server (snapshot restore from S3, or rebuild), drains it,
then destroys it"; and two v1 features: "With S3 connected, an app moves to another server without a rebuild" and
"When load drops, apps move off and the extra server is destroyed with no failed requests". Its lifecycle model holds
that "an app is never Running on two servers" and that "a request held during Waking is served or gets a retryable
error, never dropped".

Until now an app stayed on the server it was first placed on (decision 0024). The autoscaler drained only a server
that ran nothing (it logged "moving apps between servers is not built yet" for the rest), and removing a server that
ran apps was refused (decision 0063). How does an app move, without two copies running and without a failed request,
while the app's names still point at the server it is leaving?

## Decision

- **One app moves at a time, whole**: a project's production, or its previews, with all their processes. It
  moves to another of the team's servers that takes its kind (its labels) and has room for it, by the placement rules
  (decision 0024): never to another team's server (decision 0041), never to a draining one.
- **Who moves apps.** The autoscaler, when it drains a server it made (its existing scale-in decision), and a person,
  with `weft servers drain <server>` (API `POST /v1/servers/{id}/drain`, MCP `drain_server`, a button on the server's
  row): the server takes no new apps, and each of its apps moves while the rest of the pool has room. When an app
  fits nowhere, or its move is cancelled, the drain stops there and says so, and the server takes apps again; the
  apps already moved stay moved, and draining it again carries on. A person stops a drain with `weft servers undrain
  <server>` (API `POST /v1/servers/{id}/undrain`, MCP `undrain_server`, a "Stop draining" button on a draining
  server's row), at any point: the server takes apps again, the move under way off it goes on to its end, since its
  app may already be stopped there, and nothing more moves off it; the apps already moved stay moved. The autoscaler's
  drain stops the same way, though the autoscaler may drain the server again while its load stays low. A drained
  server is then destroyed by the autoscaler, or removed by a person (decision 0063). Nothing else moves apps;
  placement itself still never changes a placement (`specs/tla/Placement.tla`).
- **How a move goes** (`specs/tla/Moves.tla`):
  1. **Booked.** The control plane books the move with a compare-and-set on the app's placement: still on the server
     it leaves, the target still active and with room. The booking counts against the target's memory at once, so
     nothing placed meanwhile takes the room it needs.
  2. **Staged.** The target's agent gets the app's build: from the team's bucket when one is connected (decision
     0046), so nothing is built again; otherwise it builds it again from the same commit (decision 0036). It reports
     the build staged. Nothing of the app runs there yet. A stage that fails, or a target that stops calling in,
     cancels the move while it is booked or staged, and the app stays where it was: its server runs it again if it
     had begun to hand it over.
  3. **Handed over.** Seeing the move staged, the leaving server's router starts holding the app's requests, as it
     does while an app wakes (decision 0017), and its agent stops the app and reports so, naming the move. On that
     report the control plane moves the placement to the target with a compare-and-set: this move, still staged, the
     app still on the server it leaves. A report for a move since cancelled switches nothing. The app is never
     running on two servers: the leaving server stops it before the target may start it.
  4. **Started.** The target starts the app afresh; its router holds what reaches it before the app is up, as during
     a wake. No snapshot leaves the server it was taken on: a snapshot is the app's memory, its secrets included, and
     goes into no bucket (decision 0052). The leaving router forwards what it held, and every later request for the
     app, to the target. The app's names follow its placement to the target (decision 0050).
  5. **Done.** The leaving router forwards for ten minutes after the names point at the target, well past the minute
     resolvers may keep the old answer (`RECORD_TTL_SECONDS`), then forgets the app. A held request is answered by the
     target once it starts, or with a retryable 503 after the wait a wake has (decision 0017), never dropped. Where
     Weft publishes no names (no name server or DNS provider of its own, as in local runs), the window runs from the
     switch.
- **A move that never switches** within 45 minutes of its booking (`SWITCH_DEADLINE`: room for a build on the
  target and the hand-over) is cancelled, as is one whose target stops calling in before the switch.
- **A move no agent takes through.** Changed 21 December 2026 (`UnroutedMoves.tla`). An agent sees a move by the routes
  its table names, and an app with no deployment that worked, or one the operator took down, has none: its move waited
  out the 45 minutes, which stopped the drain, so a server that held such an app could be neither drained nor removed by
  the autoscaler; one taken down after the switch kept both servers from every other move for good. Nothing of such an
  app runs, so the control plane takes its move to the end itself at its next turn, waiting only for a build that is
  under way. One whose only build is on the server it leaves (it came from a folder, and the team has no bucket) stays,
  as it does when the target cannot stage it. And a target that has not said the app runs there 15 minutes after the
  switch (`START_DEADLINE`), as when it crashes at every start, is waited for no longer: the app is placed there, the
  activity log says it has not started, and the move goes on to its end.
- **On the wire.** Each route of a moving app in a server's routing table says that server's part in the move, by
  its phase: `arriving` (booked or staged: get the build, run nothing), `leaving` (staged: hold, stop, report),
  `arrived` (switched: run it, holding what comes first) or `forwarding` with the target's address (from the switch
  until the move is done). A target's table also names the servers forwarding to it (`forwarders`) through their
  windows. An agent says how far it got (`staged`, `stopped`, `running`) with every claim until its table moves on,
  and with the renewals of a job's lease while one runs (decision 0043, changed 21 December 2026);
  the control plane takes each step once, from the one server it is for. A stage fails when the target's build of the
  app again fails. Every control plane takes a turn over the moves each half minute: it cancels,
  ends and books them as above, each step a compare-and-set, so two at once never take a step twice.
- **Forwarding** is the leaving router acting as any client would: over HTTPS to the target's address with the app's
  name in SNI, the target's certificate checked for that name; over HTTP only where the routers themselves serve no
  TLS (local runs and tests). The leaving router screens the request first (the project's firewall and rate limit,
  decision 0056) and sends who it came from in `X-Forwarded-For`, which the target trusts from the team's own servers
  for the forwarding window and from nobody else. Sign-in and the signed identity header stay the target's (decision
  0059): the leaving router sends the request on whole, cookies and all. From the switch, while the names may still
  point at the leaving server, it also passes on the HTTP-01 challenges for the app's names that it cannot answer
  itself, so the target gets certificates for them; routers look for hosts lacking one every ten seconds, so that
  takes seconds. Until the target has them, what the leaving router sends on over HTTPS waits, as during a wake, and
  gets a retryable 503 when the wait runs out. On the target, a request for an app still arriving is held the same
  way until the app has arrived, then served: the leaving router forwards from the switch, a claim before the
  target's own table says the app arrived, and a 404 then failed requests in the moves features. An app arriving asks
  for no certificate there: its names point elsewhere, and a refused request would hold up the next for an hour.
  Changed 21 December 2026: a challenge is passed on as a request of the router's own, with its path and host alone. It
  crosses in plain HTTP, and carried the visitor's cookies when a browser asked for one.
- **A frozen app moves frozen.** It has no process to stop, so it is handed over at once, and the next request wakes
  it on the target. Its snapshot stays behind and is removed by the leaving agent's reconcile loop.
- **Production and a preview promoted to it** are one revision with two placements, each moved by a move of its own.
  Changed 22 December 2026 (`SharedMoves.tla`). The agent took one route's part for the whole revision's: as the previews
  left, production's workers were stopped and its web process was not started again once it ended, and the move, which
  waited for the router to send the revision nothing, never got further, so the drain stood still for the 45 minutes;
  where production left first, its visitors were held as long. A server runs a revision once for every route of it, so
  it runs on while any of them runs there, and the leaving one is said to have stopped once the router says it holds that
  move's requests (`holding` in `load.json`). The last to leave stops the processes, as any app does.
- **Its crons run on one server at a time.** The server an app leaves runs production's crons until the switch, and the
  one it moved to from then on. Changed 21 December 2026: both did, since both route the app while it moves, and for as
  long as the old server forwards a custom domain a cron that runs a command ran it twice. The two servers read the
  switch a few seconds apart, so a cron due in that minute may still run on both or on neither (decision 0012).
- **One move per app, and per server at a time.** A server moves one app off it and takes one app moving onto it at
  a time, until that app runs on its target, so a drain never has a server staging several builds at once. The
  forwarding windows of apps that have moved may overlap: a server forwarding for one app hands over the next.
- **A custom domain on an A record** (a zone's apex, or any custom domain while Weft's names are not published,
  decision 0064) points at the leaving server until its owner changes it. The autoscaler moves no production that has
  one: it does not drain a server that runs one, and a drain of its own that reaches one stops there, as for an app
  that fits nowhere. A person's drain moves it and says which record to change: the drain's answer for the app it
  books first, and the activity log for every app it books, since a drain books the rest later, one at a time;
  and the domain's record in `weft domains list` is the new one from the booking; once the move is over, the leaving
  server's table keeps a forwarding route for that domain alone (Weft's own names point at the target), its router
  keeps the domain's certificate, and the target keeps it among its forwarders, for as long as the server is the
  team's or the domain the project's. The autoscaler counts such a forward as one of the server's apps, so it never
  destroys it; removing or destroying it by hand says the domain still pointed there, and the record to make.
- **A deploy during a move** builds where the app is placed when its build is claimed: on the leaving server before
  the hand-over, which the target then builds again from the same commit or takes from the bucket (decision 0036),
  and on the target after it.
- **Visible and audited.** Each move is in the activity log (booked, started, done, or why it stopped). `weft servers
  list` and each server's row in the dashboard name every move onto or off the server and what it waits for now, count
  a booked move's room on its target, and name each custom domain a server still forwards with the record that ends
  it.

## Consequences

- Moving takes the time of a stage plus a cold start: seconds with a bucket, the length of a build without one.
  Requests wait only through the cold start, held as during a wake.
- The leaving server must stay up through the forwarding window: the autoscaler destroys a drained server only ten
  minutes after its last app moved, and a server whose apex custom domain still points at it is kept.
- A move moves the app's processes, not what they wrote to local disk. The PRD's rule stands: apps are stateless, and
  the dashboard warns when one writes to local disk.
- Replicas across servers and a mesh between routers (Phase 4) replace the forwarding window: every router can then
  reach every replica.

## Changed 22 December 2026: a step is written with its entry

Each step was made first and its entry written after. A store that failed between the two, or a control plane that
stopped there, left an app on another server, a drain begun or stopped, or a spread made, and nothing in the activity log
to say when or why. The autoscaler reads there when it last acted, so it also acted again before its cooldown was over.

- **The change and its entries are one step of the store's** (`TellsOfThePool`, `crates/ports/src/tells_of_the_pool.rs`):
  a drain begun with the first app booked off it, or stopped; a move booked, cancelled, begun without its server's word,
  or ended; an app started again after a failure (decision 0177); a server's spreads dropped, and a spread made or ended
  by the autoscaler (decision 0178); a server the autoscaler retires, or gives up on as its agent never called in
  (decision 0038). In Postgres they are one transaction, under the pool's lock.
- **What cannot be told is not done.** The step is left for whoever comes next: the loop half a minute later, the next
  failover pass ten seconds later, or the person, who is told that it did not happen. Both are in one database, so what
  keeps an entry from being written nearly always keeps the step from being made too.
- What an entry needs (an app's name, the domains to point elsewhere) is read before the step.
- A drain that could book nothing yet, because an app is on its way off the server already, now says that it began.
- A cancelled move and the end of the drain it was part of are one step, and so are a drain and its first booking.
- **The autoscaler asks a provider to destroy a server only once the log says why.** It retires an empty, draining server
  with the entry "retired srv_x, to remove it", then asks, then writes "destroyed srv_x": two entries, where there was one
  after the fact. No store can undo what a provider did. A server given up on was retired first and its entry written
  after: where that entry was lost, the next look destroyed the server as any retired one, and nobody read that its first
  boot had failed.

A step nobody is told of stays as it was: an agent's report, the names of a move seen to have moved, a spread that
serves. Still written after the change: a server made or destroyed, which happens at its provider and not in the
database; and a server a person removes, told by the API's own log (decision 0029), where a removal refused changes
nothing there is to tell (decision 0063, changed the same day). Two more could be one step with their entry and are not,
since what they would lose is said elsewhere: a create whose answer was lost, found or freed by the provider's list
(`weft servers list` shows the server, or shows it no more), and that the autoscaler began a drain, whose first move was
told with it. Which servers hold a team's edge address is written with its entry too (decision 0086).

`weft_testkit::tells_of_the_pool_contract!` holds every store to it: each step, with a word that cannot be written, leaves
the pool as it was. The rule `pool-changed-untold` refuses in `crates/application` each of these steps taken by the stores'
own methods, a move advanced by an event held in a variable among them, since that may be any. Four take one and say why:
an agent's report; the steps on the way of a move whose end is told; the end of a spread that ran nothing, since its
project was made private or taken down, which is what the log says; and a person's removal of a server.

The rule `entry-written-apart` refuses any other entry written by itself in `crates/application` and the control plane,
so that the next change with an entry is written as these are; what it lets by says why on the line before. It reads
each call of the autoscaler's own helpers (`enter`, `write`) that says something was done the same way, so an exemption
is of one entry and not of all that a helper writes. There an entry stays apart from what it tells of, because no
transaction holds both, but for the two above: what a provider did (a server made or destroyed, an address given back or
not routed, a second plan paid for at Stripe), an SSH session on a server, whose beginning is written first and which is
not begun without it (decision 0016), what the store did not do (a push skipped, a deploy or a push held for a card, a
build that failed on its server, a drain asked for again), and the API's own trail of what each request did, written
once it is answered (decision 0190).
