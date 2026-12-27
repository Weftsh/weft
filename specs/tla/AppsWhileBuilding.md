# `AppsWhileBuilding.tla`

## What it models

A server's apps while a build job runs there (decisions 0043 and 0036; `bins/agent/src/building.rs`, `unbuilt.rs`): the
job building a revision, starting its processes before any routing table names them, reporting, and reading the table
again; production rolled back at any moment to a revision whose build is not here, which another job builds again; the
table read for the router meanwhile, and written with a revision it can serve; and the house-keeping, reading which
revision is being built and then the table, starting what crashed and stopping what no table routes

## What was checked

**Yes**, every CI run that touches a spec: every state of `AppsWhileBuildingMC` (1,400 of them: the revision that
serves, one being deployed and one rolled back to), with liveness and no fairness for the job. Six naive versions must
break: keeping no house while a job runs, sparing nothing, reading the table before what is being built, saying the job
is done before the table is read again, writing whatever is routed, and taking a build for here while its job runs

## What `AppsWhileBuilding` claims

- `ServedIsHere`: the table the router serves by names a revision whose build is on this server. Production rolled back
  to one that is not keeps the revision it had until a job has built the other again.
  `AppsWhileBuildingMC.must-fail-as-told.cfg` writes whatever the control plane routes, and visitors are answered
  nothing for as long as the job that runs and the build after it take.
- `ServedIsUp`: nor a revision whose processes never started, or were stopped for want of a table that names them. The
  house-keeping spares the revision being built, reading what is being built before it reads the table:
  `AppsWhileBuildingMC.must-fail-unspared.cfg` spares nothing; `AppsWhileBuildingMC.must-fail-table-first.cfg` reads
  the table first, and a job that reports, reads the new table and says it is done between the two leaves it an old
  table and nothing to spare; `AppsWhileBuildingMC.must-fail-early.cfg` says the job is done before the table is read
  again; `AppsWhileBuildingMC.must-fail-too-soon.cfg` serves a revision as soon as its build is on the disk, before its
  job has started it.
- `CrashedComesBack`: what serves is started again when it crashes, however long a build takes, with no fairness given
  to the job. `AppsWhileBuildingMC.must-fail-busy.cfg` keeps no house while a job runs, as the agent did before.
- `RoutedIsServed`: a revision whose build is here reaches the router once it is routed, whatever job runs.
