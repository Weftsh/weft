# `SharedMoves.tla`

## What it models

Two apps of one revision leaving a server (decision 0071; `bins/agent/src/moves.rs`, `moved.rs`): production and the
preview it was promoted from, which a server runs once for both, each moved by a move of its own, one or both leaving,
in either order; the agent running the revision while any route of it runs there, started again after a crash, and
saying the leaving one stopped once the router says it holds that move's requests, or, for the last to leave, once
nothing of it runs and the router sends it nothing. A cancelled move, a dead server and the resolvers are `Moves.tla`'s

## What was checked

**Yes**, every CI run that touches a spec: every state of `SharedMovesMC` (1,965: a visitor of each, two crashes at any
point), with liveness. Two versions must break, on four claims: the one before 22 December 2026, which took a route's
part for the whole revision's, on three (the move never ends, production that crashed is not started again, and its
visitors are held for good where it leaves first); and one that says the leaving app stopped without the router's word,
on the fourth (a visitor is answered in two places)

## What `SharedMoves` claims

- `LiveWherePlaced`: a server runs the revision only while production or the previews are placed on it, so the two
  placements apart never make more than one copy each: production's workers run on production's server, and a second
  copy runs only where the previews are placed on another.
- `ServedInOnePlace`: no visitor of an app is answered by the server it left once it is placed on the other, but one its
  router had matched before.
- `MovesEnd`: every move that is booked ends, whichever app leaves first and whether the other follows or stays.
- `RunsAgain`: an app that stays, or waits its turn to leave, is started again after a crash meanwhile.
- `HeldAnswered`: a visitor held for a move, or while the process starts again, is answered.

`SharedMovesMC.must-fail-keyed.cfg`, `-keyed-crash.cfg` and `-keyed-held.cfg` are the agent before 22 December 2026: any
route leaving kept the whole revision from running, and the move waited for the router to send that revision nothing,
which it does for as long as the other route is served there. `SharedMovesMC.must-fail-hasty.cfg` says the leaving app
stopped without the router's word: the control plane places it on the other server while this one's router, a table
behind, still answers its visitors here.
