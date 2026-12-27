# `CallMoves.tla`

## What it models

A call in a private network to an app that moves between servers, made by an app on the server it leaves or on the one
it moves to (decisions 0167 and 0071; `answer` in `bins/router/src/calls.rs`, held to it by `calls_moves_tests.rs`):
each router looking again and again at a table it read earlier and that was built in two reads, holding the call,
sending it to the other server or matching it to its app; the move booked, staged, cancelled at any point before the
switch, switched and over; the app stopped on one server and started on the other. `Moves` has the same of a visitor

## What was checked

**Yes**, every CI run that touches a spec: every state of `CallMovesMC` (1,816 of them: one app, two servers, one call
at a time), with every call ending. Five naive versions must break: refusing a call while the app moves, sending a
forwarded app's call to where the same table places it, holding a call on the new server until the app arrives though it
still runs on the old one, sending on a call that has crossed, and stopping the app though a call is matched to it

## What `CallMoves` claims

- `NoneRefused`: no call made on the server the app leaves is refused, at any point of a move or after one that was
  cancelled, nor one made on the server it moves to that ended before the old one began to let go of the app.
  `CallMovesMC.must-fail-refuses.cfg` is the router as it was until 25 December 2026: a part in a move it did not serve
  was a refusal. `CallMovesMC.must-fail-home.cfg` sends a forwarded app's call to the server the table places it on: a
  table reads the placement before the move, the switch may fall between, and the call goes to the server it is on.
- `NoneLost`: no call is sent to the app on a server that has stopped it. `CallMovesMC.must-fail-uncounted.cfg` has the
  agent stop it though the router has matched a call to it (`RouterLoad::routed`).
- `CrossesOnce`: a call crosses between servers once. `CallMovesMC.must-fail-back.cfg` has the new server's router send on
  a call that came to it before the app did.
- `EveryCallEnds`: each is answered or refused. `CallMovesMC.must-fail-holds.cfg` holds a call made on the new server until
  the app has arrived, which a move that waits for its build never says when.

Left out: a call that crosses to the old server once it has begun to let go of the app, so a caller on a third server
(`CallsAcross`); and a server that fails. Taken for given: a held call's wait is longer than a switch takes.
