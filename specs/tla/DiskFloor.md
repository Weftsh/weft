# `DiskFloor.tla`

## What it models

The floor of free disk an agent keeps (decision 0185; `bins/agent/src/disk_floor.rs`): the floor's thread stopping an
app that writes while the disk is under the floor, the agent's turn starting what the routing table routes and
forgetting revisions gone from it, the router freezing an idle app and waking it at the next visit, either of an app's
two replicas crashing, the agent restarting with only what it wrote down, and a deploy moving the route to a new
revision

## What was checked

**Yes**, every CI run that touches a spec: every state of `DiskFloorMC` (70 of them), with liveness: a stopped app never
runs again while its revision is routed, and a deploy after it runs. Four shortcuts must break: stopping the processes
before writing the app down (the turn between the two starts it again), a turn that reads what is written down and
starts what it read was not a step later (the floor between the two is undone), a freeze and a wake that take no notice
of it (the router freezes it as idle and the next visit starts it), and a floor that keeps what it stopped in memory
alone (the agent restarts and its turn starts it again)

## What `DiskFloor` claims

- `NeverRunsAgain`: an app the floor stopped runs no process again while its revision is routed: not after the agent's
  turn, a freeze and a wake, a crash of a replica, or the agent restarting.
- `DeployRuns`: once a deploy routes a new revision, it runs (or is frozen, or the floor stopped it in its turn).

The floor writes the app down as stopped, in memory and in `filled-disk.json`, and stops its processes in one step,
in the app's own turn (`AppTurns.tla`), which its start, a freeze and a wake take. The turn starts nothing written down and forgets what it wrote of a
revision no longer routed; a freeze of a stopped app does nothing and a wake of one fails.
`DiskFloorMC.must-fail-late.cfg` stops the processes, then writes the app down: a turn between the two starts it
again. `DiskFloorMC.must-fail-unlocked.cfg` has the turn read what is written down, then start a step later what it
read was not: the floor between the two is undone. `DiskFloorMC.must-fail-wakeful.cfg` freezes and wakes with no
notice of it: the router freezes it as idle and the next visit starts it. `DiskFloorMC.must-fail-forgetful.cfg` keeps
it in memory alone: the agent restarts, and its turn starts it again. Not modelled: how full the disk is or which app
writes most (the domain's `grew_most`, tested there), the builds the floor removes, and builds, one-off commands and
crons, which the floor refuses to start.
