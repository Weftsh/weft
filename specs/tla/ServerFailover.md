# `ServerFailover.tla`

## What it models

A failed server's apps started on the team's other servers (decision 0177): control planes reading where apps are, which
servers' agents are quiet and whether the server's router answers, choosing an app and a target with room, and asking
the store to fail it over, while the server's agent dies or is cut off and comes back, its router stops and answers
again, and every control plane goes down and comes back; agents firing crons only from a table fetched in the same check

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServerFailoverMC` (13,812 of them: two planes, two apps on
one server, two servers with room for one each, four changes), with every app off a dead server in the end. Five naive
versions must break: a store that takes the plane's read of who is quiet, one that does not check where the app is, one
that does not count room again, an agent that fires crons from its last table while cut off, and a control plane that
fails over as soon as it is back from an outage

## What `ServerFailover` claims

- `NeverRoomExceeded`: no server is given more apps than it has room for, however many control planes fail apps over
  at once.
- `NeverWhileCalling`: no app is failed over off a server whose agent the store holds as calling.
- `NeverAfterAnOutage`: no app is failed over off a server that was quiet only because every control plane was down.
- `OnceEach`: each failover moves an app off the server it was on, and an app is moved off the failed server once.
- `NoDoubleCron`: no two servers fire an app's crons at the same moment, even a server cut off from the control
  plane whose apps were started elsewhere.
- `OffAInTheEnd`: once the server stays dead with its router silent and the control planes up, every app ends up on
  another server.

Decision 0177 has the store make each failover one compare-and-set, judged as the store holds things then: the app
still on the failed server, that server's agent still quiet and the target's calling, room on the target counted
again. `ServerFailoverMC.must-fail-stale.cfg` has the store take the plane's read of who is quiet: a plane that read
the server quiet fails its app over after its agent called again. `ServerFailoverMC.must-fail-unlocked.cfg` does not
check the app is still where the plane read it: a second plane moves it again, off a server that is calling.
`ServerFailoverMC.must-fail-roomless.cfg` does not count the target's room again: two planes put both apps on a
server with room for one. `ServerFailoverMC.must-fail-lasttable.cfg` has an agent that cannot reach a control plane
fire crons from the last table it fetched: a server cut off after its apps moved fires them beside the server that
runs them now. `ServerFailoverMC.must-fail-nograce.cfg` has a control plane fail over as soon as it is back from an
outage: it reads every agent quiet before any has had a chance to call, and moves an app off a server that is fine
once its router is restarting. Writing the model found that an agent must fetch the table it fires from in the same
check: one that fired from what it last believed, while it could call, fired an app it had not yet been told had
moved.

The store's side is `MoveStore::fail_over`, under the lock that books and steps moves. Two tests in the Postgres
adapter fail with a lock taken out: `control_planes_failing_over_at_once_never_give_a_server_more_than_its_room`
(roomless and unlocked: without the pool's lock, two to seven of twenty failed servers' apps land on room for one)
and `an_agents_call_lands_wholly_before_or_after_a_failover_off_its_server` (stale: an agent's call writes its
server's row without the pool's lock, so the failover holds that row too, or it moves an app off a server whose agent
has just called). The store's contract holds the rest, one step after another:
`fails_an_app_over_from_a_quiet_server_once`, `fails_over_only_from_a_server_whose_agent_is_quiet` and
`fails_over_onto_room_left_beside_a_servers_apps_and_bookings` among them.
