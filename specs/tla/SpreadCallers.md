# `SpreadCallers.tla`

## What it models

Which server a router believes about which app called, in a private network, while that app spreads and moves (decisions
0167, 0178 and 0071; `Places` in `bins/control-plane/src/http/routing_calls.rs`, held to it by `routing_calls_tests.rs`
and `routing_spread_moves_tests.rs`, and `runs_on` in `bins/router/src/crossing.rs`, by `crossing_tests.rs`): a spread
starting, serving, leaving, gone or ended at once; a move booked, cancelled, switched and over, there and back; the home
failing and the spread becoming the home; copies of the app coming up and stopping on each server; the router acting on
a table it read earlier and that was built in three reads; and calls on their way meanwhile, by the production and by a
preview of the same project on another server

## What was checked

**Yes**, every CI run that touches a spec: every state of `SpreadCallersMC` (49,596 of them: one production, its two
homes and one spread, one preview, one router), with every call ending. Seven naive versions must break: believing the
home alone, a spread only while it serves, a move's new server from the switch on, its old one until the switch, a
spread's server about every app of the project, any server of the team, and a table that reads the placement before the
spreads

## What `SpreadCallers` claims

- `NoneRefused`: no call is refused that comes from a server the store has run the app from the moment it was sent until it
  arrived. `SpreadCallersMC.must-fail-home.cfg` is the control plane as it was until 24 December 2026: only the home is
  believed, so every call from a spread is refused. `SpreadCallersMC.must-fail-serving.cfg` believes a spread only while it
  serves, though it runs the app before and after. `SpreadCallersMC.must-fail-switch.cfg` believes a move's new server from
  the switch on, which the router may read after it calls, and `SpreadCallersMC.must-fail-forgets.cfg` its old one until
  the switch, which the router may read first. `SpreadCallersMC.must-fail-placements.cfg` reads the placement before the
  spreads, and a failover between the two leaves the only copy out.
- `OnlyWhereItRuns`: a router whose table is up to date believes a server only of an app it runs, or that is moving to or
  from it: none once a spread is gone, or a move is over or cancelled. `SpreadCallersMC.must-fail-project.cfg` believes a
  spread's server about a preview of the project too, and `SpreadCallersMC.must-fail-team.cfg` any server about any app.
- `EveryCallEnds`: each is answered or refused.

It takes for given that no router is two steps behind: it has read of a spread before the app has been built and started
there, and of a move before its switch. A server that a failover starts the app on, with none of it there before, is left out.
