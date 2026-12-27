# `LinesSwitch.tla`

## What it models

The agent's own switch for its lines (decision 0939; `bins/agent/src/lines_leaving.rs`): threads that see it on and put
their line in one buffer a moment later; one thread sending what waits; a team changing its mind at the control plane;
and that word reaching the agent in the answers to a claim and to a batch, which are on their way side by side, late, or
never

## What was checked

**Yes**, every CI run that touches a spec: every state of `LinesSwitchMC` (2,676 of them: two threads, three lines, a
team that changes its mind up to four times), with every agent of a team that leaves it off stopping. Three naive
versions must break: putting a line in without looking at the switch again, keeping what waited for the next time it is
on, and letting the answer to a batch turn it on. `lines_leaving_tests.rs` holds the agent to them

## What `LinesSwitch` claims

- `OffKeepsNothing`: while the agent's switch is off nothing waits to be sent.
- `NothingFromBefore`: what waits was written since the agent was last told to stop, so nothing from before is sent once its
  team turns it on again.
- `OnlyAClaimTurnsItOn`: it is on only while the last answer to a claim said so. The answer to a batch may be older.
- `StopsInTheEnd`: once a team that turned it off leaves it so, the agent stops and sends nothing more, whatever becomes of
  its calls.

`LinesSwitchMC.must-fail-peeks.cfg` puts a line in the buffer on the word of a look a moment before: one lands there after the
switch was turned off. `LinesSwitchMC.must-fail-keeps.cfg` leaves what waited in the buffer, and
`LinesSwitchMC.must-fail-revives.cfg` lets the late answer to a batch turn on what a claim turned off. A batch on its way as
the agent is told to stop cannot be called back: the control plane reads the switch for every batch, and passes none on.
How dropped lines are counted and told of is `LogsLeaving`'s to hold, for this buffer too.
