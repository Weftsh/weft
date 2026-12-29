# `CallsAcross.tla`

## What it models

How a call in a private network that crosses to another server gets through a move of the app it calls (decisions 0167
and 0071; `answer` in `bins/router/src/calls.rs` and `send` in `crossing.rs`, held to it by `calls_across_tests.rs`,
with three routers): a caller on a server with no part in the move and one on an end of it; the move booked, staged,
cancelled, switched, started and over, there and back; the app stopped on one server and started on the other, or never;
each router acting on a table it read earlier and that was built in two reads, one of them perhaps from before the
booking; the call held, told that the app moved, sent again, given up after its wait, or its answer cut off

## What was checked

**Yes**, every CI run that touches a spec: every state of `CallsAcrossMC` (163,312 of them: one app, three servers, one
call at a time), with every call ending. Six naive versions must break: refusing a call that crossed while the app moves
(the code of today), the old server passing it on, sending it again after the app may have had it, sending it to a
server the sender's table does not name, sending it to the app before it has arrived, and holding it for as long as the
old server forwards

## What `CallsAcross` claims

"A" is the server the app leaves, "B" the one it moves to, "C" any other server of the team.

- `NoneRefused`: no call a network lets in is refused because of the move. One is given up only while the app is on its way
  (staged, or not started yet), so only when the switch or the start takes longer than the call waits; and one is refused
  whose caller's router had not read of the move by the time it switched, nor since: its table does not name B.
  `CallsAcrossMC.must-fail-today.cfg` is the router as it was before #1006: A refuses a call that crossed to it, while it
  lets go of the app and once it forwards it.
- `NoneLost`: the app is reached only on a server that runs it at that moment. `CallsAcrossMC.must-fail-early.cfg` has B
  send a call to the app before it has arrived.
- `AtMostOnce`: the app gets each call at most once. `CallsAcrossMC.must-fail-again.cfg` sends a call again when its answer
  was cut off, though the app has had it.
- `FromItsOwnRouter`: every router that takes a call has it from the router of the server the caller runs on, so nobody is
  believed about an app they do not run. `CallsAcrossMC.must-fail-passes.cfg` has A pass the call on to B.
- `OnlyWhereNamed`: a router sends a call only to a server its own table names for the app.
  `CallsAcrossMC.must-fail-unnamed.cfg` goes where the answer says, whatever the table names.
- `EveryCallEnds`: each is answered or refused, though the move or the app may stand still for ever.
  `CallsAcrossMC.must-fail-keeps.cfg` has A hold a call for as long as it forwards the app.

It takes for given that an app does not switch within the wait of one call after another move of it switched or was over
(such a call is told a second time that the app moved, and refused); that A forwards the app for longer than a call waits,
and until every router has read of the switch; that A runs the app again after a cancelled move before the next one stages it;
that A says the app moved only when it has neither read the call's body nor sent the call to the app; and that the call is
still whole then, as every call is but one with a body, sent before the caller's router had read of the move. Left out: a call
no network lets in, which each router refuses at once; a caller that itself moves or spreads (`SpreadCallers`); an app that
spreads; and a server that fails (`ServerFailover`).

An app's connection to a service on another server (decision 2051, `services_across.rs`) crosses by the same channel, and
is held to `FromItsOwnRouter` and `OnlyWhereNamed` by
`the_other_end_decides_again_by_its_own_table_and_never_sends_it_on` in `services_across_tests.rs`. It needs nothing more
of this model, as a service does not move.
