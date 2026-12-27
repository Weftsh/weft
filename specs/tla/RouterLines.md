# `RouterLines.tla`

## What it models

The router's own lines on their way to the agent beside it (decision 1336; `bins/router/src/lines_leaving.rs`,
`bins/agent/src/router_lines.rs`): two routers that each look a socket's path up and hand a line over a moment later; an
agent that makes the socket after it saw the switch on, reads it, keeps a line a step later and takes the socket away; a
switch that turns at any moment; an agent that ends and is started again, or stands still for ever with the socket in its
hand.

## What was checked

Every state of `RouterLinesMC` (14,812 of them: two routers, three lines, a socket with room for one, a switch that turns
four times, one restart), at every CI run that touches a spec. Four naive versions must break: a router that waits for
room, a line kept because the switch is on as it is read, a socket kept through a turn nobody saw, and an agent that leaves
the file of the one before it. `router_lines_tests.rs`, `lines_leaving_tests.rs` and `bins/router/tests/lines.rs` hold the
two programs to them.

## What `RouterLines` claims

- `RoutersGoOn`: a router that began to hand a line over is done with it, whatever the agent does or does not do.
- `NothingFromBefore`: a line that waits to be sent was written since the switch was last turned on. `turns`, by which that
  is told, is a history that no step reads.
- `LinesGetThrough`: a line on its way to the socket the agent holds ends with one kept, unless the switch turns, or the
  agent ends or stands still.
- `HeldIsThere`: the socket the agent holds is the one the file leads to.
- `GoneInTheEnd` and `ThereInTheEnd`: once the switch stays off there is no file, and once it stays on there is a socket
  whose lines are kept.

`RouterLinesMC.must-fail-waits.cfg` has a router wait for room: an agent that stands still holds it for ever.
`RouterLinesMC.must-fail-trusts.cfg` keeps a line because the switch is on as it is read: one written while it was off goes
out. `RouterLinesMC.must-fail-keeps.cfg` lets go of the socket only on seeing the switch off: turned off and on between two
looks, the old socket stays and nothing from it is ever kept. `RouterLinesMC.must-fail-leaves.cfg` starts an agent without
clearing the file of the one before it. How the switch gets its value is `LinesSwitch`'s to hold, and what becomes of a line
that is kept or dropped is `LogsLeaving`'s.
