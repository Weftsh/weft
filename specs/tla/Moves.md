# `Moves.tla`

## What it models

Moving an app from one server to another (decision 0071; `crates/domain/src/moves.rs`,
`crates/application/src/moving.rs`): the move booked onto the target by compare-and-set, its build staged there, the
leaving router holding the app's requests while its agent stops it and reports so, naming the move, the placement
switched by compare-and-set, the app started on the target (its router holding requests as during a wake), the names
following the placement and resolvers keeping the old answer for their TTL, the leaving router forwarding until they
have forgotten it; moves cancelled while booked or staged and booked again, the leaving server running the app again;
requests arriving at whichever server a resolver may send them to, another app placed meanwhile, a person stopping the
drain at any point (`weft servers undrain`), and the autoscaler destroying the drained server; and either server dying
at any point, the failover cancelling a move that holds room and touches it and starting what it held on a third server,
or the first once it takes apps again, ending a move that had switched in the same compare-and-set, and ending one that
has switched off a server that then died, its app staying on the target, where this release cannot read its row
(decision 0177; `crates/application/src/failover.rs`, `crates/adapters/postgres/src/failover_unread.rs`); and a
marketplace service of the team's that takes room on either server, provisioned and deleted at any point (decision 0214;
`crates/adapters/postgres/src/marketplace_placing.rs`). The phases it moves through equal the domain's table (a
conformance test)

## What was checked

**Yes**, every CI run that touches a spec: every state of `MovesMC` (4,288 of them: two requests, two moves, another app
being placed, room for one app on each end of the move and two on a third server) and of `MovesFailMC` (23,828: the same
with one request, and A or B dying at any point), with liveness; and of `MovesServiceMC` (9,050: the same with no
request and with the service). Eight naive versions must break without failures: starting on the target as soon as the
build is staged, stopping before the router holds, forgetting the app at the switch, ending forwarding early, destroying
the drained server while it forwards, a booking that holds no room, a switch that is not a compare-and-set on the move,
and a report that names no move; and four with them: a failover that leaves a move holding room as it is, one that
refuses an app whose move has switched, one that moves the app but leaves its move as it was, and one that ends a
switched move because its target died, before the app is started elsewhere; and one with the service: what it holds left
out of what is taken

## What `Moves` claims

- `OneLiveInstance`: the app never runs on two servers. The target starts it only once the placement has moved,
  and the placement moves only on the leaving agent's report that it stopped the app for this very move, while the
  move is still staged. A move cancelled before then leaves the app placed where it was, which runs it again.
- `NoneFailed`: no request is refused or lost, wherever a resolver sends it during the move: the leaving server
  serves it, holds it, or forwards it, and the target holds what reaches it before the app is up, as during a wake.
  Once the names point at the target the leaving server forwards until no resolver can still send a request its way.
  A held request is answered (`HeldAnswered`), by the app or with a retryable 503.
- `RoomKept`: no server holds more than it has room for, its apps and the service. The booking counts against the
  target's room from the moment it is made, so nothing placed during the move takes the room it needs. So does the
  service, from the step it is provisioned in until it is deleted: no move, placement or failover is given its room, and
  it is given none of theirs. `marketplace_room_contract` holds both stores to it, and `tests_room.rs` Postgres under a
  race.
- `LiveWherePlaced`, `NothingOnGone`: the target runs the app only where it is placed, and nothing is placed on a
  destroyed server.
- `StepsInTable`: the move's phase changes only by the table `crates/domain/src/moves.rs` holds, and a new move
  starts booked.
- `MoveEnds`, `RunsAgain`: a move that is booked ends, done or cancelled, and after a cancellation the app runs
  where it is placed: the server it never left, or where the failover started it.
- `PhaseFollowsPlacement`: a move that has switched or started has the app placed on its target, and one booked or
  staged has it where it was; and `StepsInTable` holds that a move is done only with the app placed on its target.
- `Recovers`, `AppRecovers` (`MovesFailMC`): an app placed on a server that died runs again on one that did not,
  whatever phase its move was in. `NoneFailed` holds while no server has died: what reaches the one that died, or a
  router whose app the failover started elsewhere, may fail, and what a dead router held is lost with it.

A person may stop the drain at any point (`Undrain`): the server takes apps again, and every claim above still holds,
the move under way going on to its end, since its app may already be stopped on the server it leaves.

The service stays on its server: no drain moves it, and no failover starts it elsewhere. The model lets the drained
server be destroyed with it there, and claims nothing of that: what keeps such a server is not built yet (#2096, #2098).

`MovesMC.must-fail-overlap.cfg` starts the app on the target as soon as its build is staged: two copies run.
`MovesMC.must-fail-unheld.cfg` stops it before the leaving router holds its requests, and one arriving then fails.
`MovesMC.must-fail-no-forward.cfg` forgets the app on the leaving router at the switch, while the names still point
there. `MovesMC.must-fail-early-end.cfg` stops forwarding once the target runs the app, before resolvers have
forgotten the old address. `MovesMC.must-fail-early-destroy.cfg` destroys the drained server as soon as it runs
nothing, while it still forwards. `MovesMC.must-fail-unbooked.cfg` books without holding room, and an app placed
meanwhile overfills the target. `MovesMC.must-fail-unfenced.cfg` switches on the agent's report whatever became of
the move: a cancelled move is switched, its target overfilled. `MovesMC.must-fail-anonymous.cfg` takes a report
that names no move: a report from a cancelled move switches the next one while the leaving server runs the app
again, and two copies run.

`MovesFailMC.must-fail-uncancelled.cfg` leaves a move that holds room as it is when a server it touches dies: the
failover refuses the app while its move is booked, and both ends dead, nothing ends it.
`MovesFailMC.must-fail-blocked.cfg` refuses an app whose move has switched, as `MoveStore::fail_over` first did
(decision 0177): the target dies after the leaving server's report is on its way, the switch places the app on it, and
the app stays on a dead server for good. `MovesFailMC.must-fail-unended.cfg` moves the app but leaves its move switched
or started: the move says the app is on a target it has left, and would end done, forwarding to a server that is gone.
`MovesFailMC.must-fail-hasty.cfg` cancels a switched move whose target died while the server it left still forwards: no
move is left for the app's failover to end, so nobody tells that router to stop, and what it holds is never answered.

`MovesServiceMC.must-fail-uncounted.cfg` leaves what the service holds out of what is taken: an app is given the only
room of the service's server.
