# `CronFiring.tla`

## What it models

A project's cron jobs fired by agents (`bins/agent/src/crons.rs`): each agent checking once a minute against the routes
it has just read, a watermark written before any call, production moving to another server with a deploy, or by a move
while both servers route it (and the one it left forwarding for good, where a custom domain still reaches it), agents
crashing and starting again, a server's clock ahead for a while and then set right, a watermark that is there and cannot
be read

## What was checked

**Yes**, every CI run that touches a spec: every state of `CronFiringMC` (49,165 of them: two servers with their clocks
right, five minutes, a deploy and two moves), of `CronClockMC` (5,166: one server, its clock set twice) and of
`CronUnreadMC` (815: one server, its watermark twice not to be read). Six naive agents must break: one with no
watermark, one that keeps its watermark in memory only, one that takes any watermark past its clock for minutes covered,
one that fires wherever production is routed, one that holds a moving app's crons back as it does its processes, one
that takes a watermark it cannot read for none

## What `CronFiring` claims

- `AtMostOncePerServer`: no server calls a cron for the same scheduled minute twice, restarts and a clock put back a
  little included. Each time a server's clock goes back further, a minute it had covered may be called once more.
  The check that cannot read its watermark calls nothing and writes it anew: `CronUnreadMC.must-fail.cfg` keeps the
  agent before 30 December 2026, which took it for none and called the minute it had covered again.
- `OnlyProductionFires`: only a server that has held production calls crons, and never ahead of the time unless its
  clock is.
- `OnlyItsHomeFires`: only the server production is placed on as it checks calls its crons, not the other server of a
  move, nor the one it left while that forwards for it (`must-fail-routed`, the agent until 21 December 2026).
- `ItsHomeAlwaysFires`: and that server calls them for every minute it checks in with a watermark it can read,
  one it is leaving included: the server it moves to has covered those minutes already (`must-fail-arrived`).
- `SettledProductionFires`: once production stays on a running server whose clock is right, its schedule fires,
  whatever that clock said before. `CronClockMC.must-fail.cfg` keeps the agent before 21 December 2026, which took a
  watermark left by a clock far ahead for minutes covered, and called nothing until the time passed it.

Not claimed, because it does not hold: once across servers. In the minute production moves, the old server
(by routes read just before the move) and the new one can both call the same cron; TLC finds that trace.
Vercel says the same of its crons (a call may arrive more than once), so a cron handler should be
idempotent. `CronFiringMC.must-fail.cfg` keeps an agent that asks "does the schedule match now?" on every
check, and calls a minute again and again; `CronFiringMC.must-fail-forgetful.cfg` keeps one whose watermark
is in memory only, and calls a minute again after a restart within it.

A cron that runs a command (decision 0095) is due by the same check and watermark, so these claims hold for it as
written; that its command never runs twice at once on one server is one agent's lock, held by a test
(`bins/agent/src/cron_commands.rs`), not a race between processes.
