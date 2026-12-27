# `SpreadMemory.tla`

## What it models

How much memory a production has set aside on each server it is spread over, and how that changes as it is deployed
(decisions 1028 and 0257; the steps of deploys, moves and spreads in
`crates/application/src/{builds,builds_end,moving}.rs` and `crates/adapters/postgres/src/{pool,moves,spreads}.rs`,
`bins/control-plane/src/http/routing_memory.rs`; the code follows with epic #371): its home, which `AppMemory` holds
alone, and two other servers, one with an agent that takes no figures until it is updated, deploys handed out with any
figure, that go live, fail, lapse or are rolled back, a spread starting, serving, leaving and gone at any time, the home
moved by a drain, or for a deploy it has no room for, or its server failing, after which the app may have another
figure, and another app coming, growing and leaving

## What was checked

**Yes**, every CI run that touches a spec: every state of `SpreadMemoryMC` (212,023: three deploys, a lapsed lease, a
failure of the home) and of `SpreadMemoryMovesMC` (78,372: two deploys, any figure at first, a failure and a move, for a
drain or for memory), with liveness: no server promises more than it has; none is told more than is set aside there;
nothing that serves has less than the live version was given, but a spread after the home got another figure with a
server, until a deploy has a figure of its own again; the home has less on the server it is on only when a deploy with a
figure of its own is live; every server is told the live deploy's own figure where that is less than what is set aside
there, and else just what is set aside; a spread loses memory only to that figure, and nothing while a move holds room;
the home and the spreads get less in one step; a deploy, a move or a failover ends a spread only where that has no room
or an older agent; and in the end every spread that serves has what the home has, or what its older agent holds it to.
Twelve naive versions must break: the spreads given more in a later step than the home, a spread without room serving on
with less, the spreads given less as a deploy starts, only the home given less once it is live, the figure of the home's
new server set aside for the spreads with no deploy, a server told the live deploy's figure only while the home has
more, the mark that says a figure is a deploy's own kept when the home's new server gives less, that mark not set again
by the next deploy, a server told the figure that came with the home's new server, a deploy ending a spread that has
room, a spread that starts passed by when less is set aside, and the switch of a move for memory leaving the deploy with
the say its own figure and mark
