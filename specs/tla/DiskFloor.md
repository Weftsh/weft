# `DiskFloor.tla`

## What it models

The floor of free disk an agent keeps (decision 0185; `bins/agent/src/disk_floor.rs`): the floor's thread stopping an
app that writes while the disk is under the floor, the agent's turn starting what the routing table routes and
forgetting revisions gone from it, the router freezing an idle app and waking it at the next visit, either of an app's
two replicas crashing, the agent restarting with only what it wrote down, and a deploy moving the route to a new
revision. Beside it one service, a database (decision 2078; `bins/agent/src/services/filling.rs`): the disk filling and
emptying at any point between under the floor, under twice the floor and above that, the floor writing the service down
as stopped, it stopping after that, it ending by itself, and its own thread, once the agent was told what to run,
starting it

## What was checked

**Yes**, every CI run that touches a spec: every state of `DiskFloorMC` (1,785 of them), with liveness: a stopped app never
runs again while its revision is routed, a deploy after it runs, and a stopped service starts once there is room and not
before. Five shortcuts must break: stopping the processes
before writing the app down (the turn between the two starts it again), a turn that reads what is written down and
starts what it read was not a step later (the floor between the two is undone), a freeze and a wake that take no notice
of it (the router freezes it as idle and the next visit starts it), a floor that keeps what it stopped in memory
alone (the agent restarts and its turn starts it again), and a service started at its thread's next look, as any that
ended is

## What `DiskFloor` claims

- `NeverRunsAgain`: an app the floor stopped runs no process again while its revision is routed: not after the agent's
  turn, a freeze and a wake, a crash of a replica, or the agent restarting.
- `DeployRuns`: once a deploy routes a new revision, it runs (or is frozen, or the floor stopped it in its turn).
- `StartsWithRoom`: no service is started while the disk is under the floor, nor one the floor stopped before the disk was
  above twice the floor, also by an agent that has started since.
- `ServiceIsStopped`: a service that was written down as stopped does stop.
- `ServiceRunsAgain`: once the disk stays above twice the floor, the service runs again, however often it ends.

The floor writes the app down as stopped, in memory and in `filled-disk.json`, and stops its processes in one step,
in the app's own turn (`AppTurns.tla`), which its start, a freeze and a wake take. The turn starts nothing written down and forgets what it wrote of a
revision no longer routed; a freeze of a stopped app does nothing and a wake of one fails.
`DiskFloorMC.must-fail-late.cfg` stops the processes, then writes the app down: a turn between the two starts it
again. `DiskFloorMC.must-fail-unlocked.cfg` has the turn read what is written down, then start a step later what it
read was not: the floor between the two is undone. `DiskFloorMC.must-fail-wakeful.cfg` freezes and wakes with no
notice of it: the router freezes it as idle and the next visit starts it. `DiskFloorMC.must-fail-forgetful.cfg` keeps
it in memory alone: the agent restarts, and its turn starts it again.

The floor writes a service down in its own folder (`filled-disk`), in the service's turn, and only then has it stopped,
on a thread of its own, as that may take a minute. The service's thread stops what it finds written down and still
running, forgets it once that is gone and the disk is above twice the floor, and starts one in the same turn, where it
looks once more that nothing is written down (`a_start_under_way_as_the_floor_writes_the_stop_down_starts_nothing`). In
the model each of these is one step. `DiskFloorMC.must-fail-eager.cfg` starts it at the next look: the disk is still full.
`one_the_floor_stopped_starts_again_once_the_disk_is_above_twice_the_floor_and_not_before` holds the agent to it
(`bins/agent/src/services/filling_tests.rs`). A look at the disk a moment before a start counts as one at the start.

Not modelled: how full the disk is by the byte, which app or service writes most and that an app goes first (the domain's
`grew_most`, and `disk_floor.rs`, tested there), the backup that is stopped before either, the builds the floor removes,
and builds, one-off commands and crons, which the floor refuses to start.
