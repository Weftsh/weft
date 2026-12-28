# `AppTurns.tla`

## What it models

What the agent does to two apps of one server at once (issue #1600, decision 0017; `bins/agent/src/turns.rs`,
`claims.rs`, `upstreams.rs`, `reconciling.rs`): a launch, a wake, a freeze, a restart after a crash and the disk floor's
stop, each in the turn of its own app; the house-keeping, which looks at every app in one step and then stops and starts
them one after another, each in that app's turn; a removed preview's build being deleted; and apps that crash, or never
listen. What the turns of two apps share is modelled step by step: the ports, the table the router reads, and the
snapshots the house-keeping cleans up.

`FreezeWake.tla`, `Snapshots.tla`, `DiskFloor.tla` and `AppsWhileBuilding.tla` are each of one app, whose turns are taken
one after another as they were, so they stand as they are.

## What was checked

**Yes**, every CI run that touches a spec: every state of `AppTurnsMC` (104,299 of them: two apps, each new or frozen,
three ports, one crash, either branch deleted, a revision deployed again; apps and ports taken for alike), and of
`AppTurnsWaitMC` (45,960 of them), with liveness: one app of the two may never listen, and nothing is promised of how
long its start takes. Thirteen versions must break.

## What `AppTurns` claims

- `WokenInTheEnd`, `StoppedInTheEnd`: a visitor of a frozen app is answered, and the disk floor stops an app that fills
  the disk, though another app's start never ends. `AppTurnsWaitMC.must-fail-one.cfg` and
  `AppTurnsWaitMC.must-fail-one-floor.cfg` are the agent as it was, with one turn for every app: both wait for ever.
- `NoPortTwice`: no port is two apps', counting where a frozen app will wake and the port a start or a wake has in its
  hands. `AppTurnsMC.must-fail-unclaimed.cfg`, `-restores` and `-freezes` each leave one of these unsaid: the port a
  start picked, the one a wake took from the record it removed, and the one a freeze is yet to write in its record.
- `SentToItsOwn`: the table never sends one app's visitors to another's process. `-letsgo` gives a port again while the
  table still names it.
- `TableIsNewest`, `ListeningIsTold`: once no turn is taken, the table is what the agent knows, and every app that listens
  is in it. `-copies` copies the table and writes it a step later, over a newer one. `-follows` has the house-keeping take
  an app for down that began to listen after it had looked at what runs.
- `StoppedStays`: an app the disk floor stopped runs no process, also when its own start or wake was under way. `-floor`
  stops it without its turn, and `-blind` has the house-keeping start what it planned to without looking again.
- `RecordsAreWhole`, `NothingWrong`: a snapshot is recorded and restored whole, a frozen app is not started by the
  house-keeping, and no app is started from a build that is gone. `-cleans` has the house-keeping remove the image of an
  app that is being frozen or woken, `-begins` lets a turn begin while it looks, and `-deletes` deletes a build while
  somebody has a turn.

- `SnapshotsStay`, `CrashesAreSeen`: a look takes no frozen app's snapshot from it, and leaves no crashed app in the table.

Reading every port in use and claiming one is one step here. In the code it is several reads under the claims' lock: a
port that moves from one of them to another is claimed before it leaves the first, so a reader finds it in one or the
other.

Not claimed: that a crashed app starts again while the house-keeping waits for another crashed one to listen. It starts
one after another, as before. Not modelled: an app's replicas and workers, which its turn starts and stops together; a
port another program takes (`AppPorts.tla`); the router reading the table a moment after it is written, and what it lets
go of (`Replicas.tla`); the agent restarting, which ends every turn at once and leaves what `FreezeWake.tla`,
`Snapshots.tla` and `DiskFloor.tla` hold of each app alone; and the revision being built (`AppsWhileBuilding.tla`).
