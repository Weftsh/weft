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
  placement itself still never changes a placement (`specs/tla/Placement.tla`). Changed 23 December 2026: the autoscaler
  also moves an app off a busy server (decision 0093) and from a full server to an emptier one, to even them out
  (decision 0246), and a failover starts a failed server's apps elsewhere (decision 0177).
- **An app with its only build on its server.** Changed 23 December 2026 (`UnroutedMoves.tla`, `BooksWhatCanGo`). An app
  deployed from a folder has no commit another server could build, so with no bucket the only build is where it was
  made. A drain booked its move by room alone, and the server it was to go to waited 45 minutes for a build it could
  never get. Now every booking asks first. A person's drain and the autoscaler's look at every app on the server before
  they move any, and are refused as a whole, naming each such app and what to do; one that becomes such an app after the
  drain began stops it at its turn, as an app that fits nowhere does; and the autoscaler moves none off a busy server or
  to even two out. Changed 28 December 2026 (#1654): that a team has a bucket does not say that the bucket holds the
  build. A server sends one made before the bucket was connected there on its own, one a minute, and never one that is
  too large to keep or that its app wrote into. A move was booked by the connection alone, the target could not stage
  it, and it was called off. Now each booking asks the bucket whether the very build is there (its object can be read;
  the seal stays the agent's to check), for each routed deployment that came from a folder: previews go once it holds
  all of theirs. While it does not, nothing is booked and nothing called off. A person's drain is refused as a whole and
  names each such app; one that stands already, from the moment it does, neither books nor stops, and asks again at the
  next turn: whoever began it is told that it stands, never that it was refused; the autoscaler moves and spreads none
  of them, and says nothing. It passes over such an app in the same look and decides again without it, so that a build
  which never gets to the bucket keeps no other app from moving, spreading or being evened out, and no other server from
  being removed; and it adds no server for a busy one none of whose builds are there; an app that waits for more memory
  stays where it is, and goes with the first turn after the bucket has its build; one that is taken down with its move
  booked has the move cancelled, as with no bucket. A bucket that cannot be read, refuses the read, or has not answered
  within ten seconds of one team's turn, for all that turn asks of it, is not taken for "none": a person's drain is
  refused with that reason, one under way waits at such an app, the next turn asks again, and the other teams take their
  turns. It is asked for all the builds of a decision together, six at a time, and for none again that it was seen to
  hold in the same turn: one after another, fifty at 200 ms each never fitted in the ten seconds. What a deploy that
  waits says goes by the connection still, so that a list of deploys asks no bucket. A move that is booked already is
  not cancelled by this: an app with nothing routed yet is built by the server it moves to.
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
     app, to the target. The app's names follow to the target once the move is led (decision 0050, and "Visitors are led
     to the new server once it has the certificates" below).
  5. **Done.** The leaving router forwards for ten minutes after the names point at the target, well past the minute
     resolvers may keep the old answer (`RECORD_TTL_SECONDS`), then forgets the app. Since 28 December 2026 those minutes
     run from a names pass that leaves none of the app's names at the address of the server it leaves, as the DNS
     provider lists them: while the provider refuses to change one that is there, the move stays under way, for as long
     as that takes. The app does not move again until then, and that server is not removed. Another app's name holds
     nothing up, nor one of the project's other environment. A held request is answered by the
     target once it starts, or with a retryable 503 after the wait a wake has (decision 0017), never dropped. Where
     Weft publishes no names (no name server or DNS provider of its own, as in local runs), the window runs from the
     later of the switch and the lead.
- **A move that never switches** within 45 minutes of its booking (`SWITCH_DEADLINE`: room for a build on the
  target and the hand-over) is cancelled, as is one whose target stops calling in before the switch.
- **A move no agent takes through.** Changed 21 December 2026 (`UnroutedMoves.tla`). An agent sees a move by the routes
  its table names, and an app with no deployment that worked, or one the operator took down, has none: its move waited
  out the 45 minutes, which stopped the drain, so a server that held such an app could be neither drained nor removed by
  the autoscaler; one taken down after the switch kept both servers from every other move for good. Nothing of such an
  app runs, so the control plane takes its move to the end itself at its next turn, waiting only for a build that is
  under way. Since 27 December 2026 a turn looks at all of the team's moves in one read and asks again of each app that
  read says nothing routes, before its move is taken on, so one put back in between is left to the agents
  (`CarriesOnlyTheUnrouted`). One whose only build is on the server it leaves (it came from a folder, and no bucket holds the build) stays,
  as it does when the target cannot stage it. And a target that has not said the app runs there 15 minutes after the
  switch (`START_DEADLINE`), as when it crashes at every start, is waited for no longer: the app is placed there, the
  activity log says it has not started, and the move goes on to its end. Since 28 December 2026 (issue 1835) an app its
  team stopped is one of these: its move is taken to its end or, for its only build, it stays, and its spreads end.
- **One look at every team finds who takes a turn.** Decided 27 December 2026 (issue 1232). Nearly every turn found
  nothing to do, and cost its team's reads all the same, so a pass grew with every team. The loop now reads the moves,
  the servers and the spreads of all teams once, and what is routed of the apps that move
  (`crates/application/src/moves_due.rs`). Only a team with something due by that takes its turn, and the turn reads for
  itself, as before: the look is old by the last team, so it hands on nothing but which projects to ask about again
  (`UnroutedMoves.tla`). What becomes due after the look waits for the next pass, half a minute later. Where the look
  cannot tell what is due, every team takes its turn. Each then reads for itself which of its projects are stopped
  (issue 1835). A new step of a turn needs its reason in the look, or it is never taken: a property test in
  `bins/control-plane/src/moving_tests.rs` finds a turn that does something the look passed over.
  Since issue 1458 a look also reads where every app is and every project, once each, and what waits where an app has
  less memory than its project says: a deploy that waits for memory (decision 0257) is a reason too. Since issue 1462
  the turn books that app's move, after the drains' (`crates/application/src/moving_for_memory.rs`). For it the look
  hands on which projects are short, and nothing else of them: a turn asks about those alone, and reads for itself.
- **On the wire.** Each route of a moving app in a server's routing table says that server's part in the move, by
  its phase: `arriving` (booked or staged: get the build, run nothing), `leaving` (staged: hold, stop, report),
  `arrived` (switched: run it, holding what comes first) or `forwarding` with the target's address (from the switch
  until the move is done). A target's table also names the servers forwarding to it (`forwarders`) through their
  windows, and from the booking on (since 24 December 2026), as the old server may read the switch first and a router
  refuses the channel to a key its table does not list. An agent says how far it got (`staged`, `stopped`, `running`) with every claim until its table moves on,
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
  Changed 24 December 2026: one that another router marked as sent on is not passed on. It gets this router's answer or
  a 404, since the router that marked it asks the app's other servers itself.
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
- **Visitors are led to the new server once it has the certificates.** Decided 23 December 2026
  (`specs/tla/MovedCertificates.tla`), and built in parts: #605 to #608. The names, and the edge address (decision 0086),
  led to the new server from the switch, or from the booking where that server held the address. It asks for its
  certificates only once the app has arrived, so every visitor until then was refused at the TLS: seen on three
  productions. A move now keeps since when visitors are led to its new server, `led_at`. It is written once, after the
  switch, as soon as one of these is true:
  - The new server says it has a certificate in force for each of the app's names that the old one says it has one for.
  - The old server's agent has been quiet as long as a failover waits (decision 0177), a control plane's first minute not
    counted, as every agent is quiet after an outage of its own.
  - 24 hours have passed since the booking. In a control plane's first minute this waits too: the new server may not
    have said yet what it has.

  Until then both lead to the old server, which ends the TLS, and serves the app, holds the request or forwards it over
  the channel between routers (decision 0167). It stops forwarding ten minutes after both `led_at` and the names' move. A
  names pass records that move only for one that was led before the pass read where apps run (built 24 December 2026:
  `crates/application/src/names.rs`). An authority's challenge
  goes the way a visitor goes, and from the old server on to the new one, which answers it or says it cannot, and passes
  on nothing the old server sent it, even while its own table is from before the switch.
  - *Why the old server ends the TLS:* it has the certificate, and the channel needs none at the new one. So no private
    key crosses between servers: each stays on the server that made it.
  - *Why the new server does not ask before the switch:* the app may never come, as a move can be cancelled until then,
    and an order refused for a name that leads elsewhere holds up the next one.
  - *Why one word for the whole app:* the edge's table, the names and the end of the forwarding all go by it, and could
    disagree about an app that was half led. The price is that one name whose certificate is late keeps the others at the
    old server, where they are answered as before.
  - *Why 24 hours:* the old server stays up, billed, and cannot be removed for as long as it leads. A day outlasts most
    outages of the authority; a name it still refuses then needs a person. After it, visitors are led to the new server all
    the same. The activity log says which name has no certificate there and what the authority answered, and that name's
    visitors are refused until it has one.
  - *Why a quiet old server is not asked whether its router still answers,* as a failover asks: that router may never have
    read that the app was switched. It would hold every visitor and pass no challenge on, for up to the 24 hours. So a
    server whose agent alone is cut off has its visitors led away too, and they may be refused until the new one has its
    certificates, which it can then get by itself.
  - *An agent from before decision 0210* says nothing of certificates. A move off its server lacks none, so it is led a
    minute after its switch. Not at once, as a router names no host of an app it is handing over: a word from before
    the old server read the switch says nothing of the app's certificates either. A move onto its server is led after the 24 hours, and the old server answers until
    then.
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
