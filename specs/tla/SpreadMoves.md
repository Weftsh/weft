# `SpreadMoves.tla`

## What it models

Whom each router believes about a visitor while the home of a spread production moves (decisions 0071 and 0178;
`routing_read.rs`, which reads the table's parts, and `routing_spreads.rs` and `routing_moves.rs`, which build it, in
`bins/control-plane/src/http`, held to it by `routing_spread_moves_tests.rs`): the move booked, staged, cancelled,
switched and over, there and back; the old home, the new one, a spread, and a server that forwards a custom domain from
an earlier move, each acting on a table it read earlier and that was built in two reads; the home failing at any time
and the spread becoming the home; and visitors sent on from router to router meanwhile

## What was checked

**Yes**, every CI run that touches a spec: every state of `SpreadMovesMC` (53,588 of them: one app, two homes, one
spread and one forwarding server), with liveness. Five naive versions must break: the new home and the spread learning
each other at the switch, the old home forgetting the spread there, the new home learning of the forwarding server
there, the old one forgetting it there, and the new home named as running the app from the booking on

## What `SpreadMoves` claims

- `NoneRefused`: no visitor one router sends on to another is refused there, taken for a call, or left at a server that no
  longer has the app. A router takes the channel only from the keys its table lists, and a visitor only from a server it
  names, and the two routers read their tables at different moments. `SpreadMovesMC.must-fail-switch.cfg` is the control
  plane as it was until 24 December 2026: the new home and the spread learn each other at the switch.
  `SpreadMovesMC.must-fail-forgets.cfg` has the old home forget the spread there, while the spread still sends to it.
  `SpreadMovesMC.must-fail-far.cfg` and `SpreadMovesMC.must-fail-farforgets.cfg` do the same with a server that forwards a
  custom domain to the app: the new home learns of it at the switch, or the old one forgets it there.
- `NoneTooEarly`: nobody sends a visitor to the new home before the switch. `SpreadMovesMC.must-fail-early.cfg` names it as
  running the app from the booking on.
- `SentOnTwiceAtMost`: a visitor goes to the old home and from there to the new one at the most, and never round.
- `EveryVisitorEnds`: each is answered, or lost with a server that failed.

It takes for given that no router is two steps of a move behind: one out of the control plane's reach from before the
booking until after the switch is still refused.
