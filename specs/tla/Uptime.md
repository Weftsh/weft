# `Uptime.tla`

## What it models

Uptime checks of one project's production (decision 0055; `crates/domain/src/uptime.rs`,
`crates/application/src/uptime.rs`): every control plane running the loop with no lock between them, each claiming the
minute's check in the store before making it, results moving the project's standing with a compare-and-set after any
delay and in any order, control planes crashing with checks in flight

## What was checked

**Yes**, every CI run that touches a spec: every state of `UptimeMC` (30,876 of them: two control planes, four minutes,
down after two failures, one crash), with liveness. Three naive designs must break: moving the standing before its alert
is written, checking without claiming the minute (every control plane checks every minute), and applying each result as
it arrives (a late success says production is up after newer checks found it down)

## What `Uptime` claims

- `OneCheckAMinute`: a project's production is checked once a minute, however many control planes run the loop.
  Claiming the minute must be one insert-if-absent; `UptimeMC.must-fail-unclaimed.cfg` checks without it, and
  each control plane checks every minute.
- `AlertsAlternate`: the activity log never says twice in a row that production went down, or came back.
- `FollowsTheNewest`: down means the newest check applied failed; up means the newest `DownAfter` checks did not
  all fail. A result for a minute no newer than the newest applied changes nothing; `UptimeMC.must-fail-unordered.cfg`
  applies each result as it arrives, and a success from a check that was slow to come back says production is up
  after two newer ones found it down.
- `ToldWhatStands`: what the standing says, the last alert says, whichever control planes stopped on the way: the
  alert is written with the change, in one step (`TellsOfUptime` in `crates/ports/src/tells.rs`, whose contract holds
  both stores to it). `UptimeMC.must-fail-split.cfg` moves the standing first, as Weft did until 21 December 2026, and
  a control plane that stops before the alert leaves an outage no later check tells of.
- `DownTakesFailedMinutes`: production is down only after as many minutes' checks failed as it takes.
- `Settles`: every check in flight is applied, or lost with the control plane that made it.

Not claimed: that every minute is checked. A control plane that stops mid-check leaves its minute claimed and
unchecked; the next minute is checked as ever, and failures are counted in a row of the checks there are.
