# `TeamActive.tla`

## What it models

The event that says a team still runs an app, once a UTC day (decision 0028; `crates/application/src/team_active.rs`,
`bins/control-plane/src/team_active.rs`): control planes looking at one team with no lock between them, each reading
whether it is active and which day it is, taking the day in the store in one step and sending; midnight, the store
dropping what was taken a day ago, a stop or a send that fails between any two steps; the team turning active and not

## What was checked

**Yes**, every CI run that touches a spec: every state of `TeamActiveMC` (39,076 of them: two control planes, three
days, two stops), with liveness. Three naive versions must break: what was sent kept in the process alone, looking for
the day and writing it in two steps, and sending after midnight what was taken before it

## What `TeamActive` claims

- `AtMostOneADay`: however many control planes look, stop and start again, no two events of a team carry one day.
- `HeardOf`: a team that is active and stays so is heard of that day, unless the control plane that took the day stopped
  before it sent, could not send, or took it just before midnight.

`TeamActiveMC.must-fail-memory.cfg` keeps what was sent in the process: another control plane, or the same one started
again, sends the day once more. `TeamActiveMC.must-fail-twosteps.cfg` looks whether the day is taken and then writes that
it is: two see it free and both send. `TeamActiveMC.must-fail-late.cfg` sends whatever it took: an event carries the time it
is sent, so one taken just before midnight falls on the new day, which then has two.

Taken as given: one clock for all control planes, and that no midnight falls between the last look at the clock and the
stamp on the event, which nothing is waited for between.
