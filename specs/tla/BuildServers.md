# `BuildServers.tla`

## What it models

The deploys of one app, the older first, each built on another of the team's servers and run on the server the app is
placed on, which carries the label build or not (decision 0094; `crates/application/src/builds.rs`): the deploy's job
claimed by the app's server alone; a prebuild queued beside it, claimed by an online build server that is not at work
while the deploy's job waits, and kept in the team's bucket (an upload may fail); build servers going offline and coming
back and losing their lease; every server going to work on other jobs and coming back; a revision that builds or fails
wherever it is built; and any server of the team writing something of its own where the build is kept (decision 0227)

## What was checked

**Yes**, every CI run that touches a spec: every state of `BuildServersMC` (34,084 of them: one deploy, an app's server
with and without build, two build servers, two attempts, three times one goes offline or comes back, twice a server goes
to other work) of `BuildServersTwoMC` (68,876: two deploys, an app's server with and without build, one time each) and
of `BuildServersSlipsMC` (18,084: two deploys, one of them with a deployment and a job that disagree), with every deploy
that has a job ending. Fourteen naive versions must break: ready when the prebuild is done, the app's server not waiting
for the prebuild, building again after it failed, waiting for it with no build server online, taking the deploy's job
once every build server is away though one still holds the prebuild, claiming the prebuild after the deploy's job was
taken, running whatever the bucket holds, and, where the app's server carries build, building at once though another
holds the prebuild, waiting for one that is only queued, taking the newer deploy while the older one is with its
builder, and, whether it carries build or not, building the newer one ahead while the app's server builds the older,
counting one whose job was never queued, holding the job of one that has ended, and counting one kept ready no more
though a server is at work on it still

## What `BuildServers` claims

The model's build servers are those that may build for the app's server: labelled `build`, their agents building for
others, and not known to have another kind of processor (`may_build_for`, decision 0094). Queueing the prebuild, claiming
it and waiting for it all ask that function, so `EventuallyEnds` holds for a team with servers of both kinds. For an app's
server that carries `build` they are those known to have its kind (`may_build_for_busy`), and it waits for none of them.

- `ReadyMeansTaken`: a deployment is ready only once the server that runs it has its build; `must-fail-ready` makes it
  ready as the build server finishes, and production goes live on a server with no build.
- `RunsOnlyWhatWasBuilt`: the app's server runs a build a server made of the revision, whatever another server wrote
  where it is kept; `must-fail-unchecked` runs whatever is there.
- `CompilesOnlyWhenItMust`: the app's server builds from source only when no build server was online as it took its
  job, or the bucket did not get the build server's, or no longer holds it; `must-fail-eager` lets it take its job while a
  prebuild is still to come, and `must-fail-retry` has it build again a revision whose prebuild failed. One that carries
  `build` also does when nobody held a prebuild as it took its job.
- `PrebuildsOnlyWhileWaiting`: a build server never builds a revision whose server has already taken its job;
  `must-fail-stale` lets it claim the prebuild late.
- `NeverBoth`: the app's server never works a deploy while another server holds its prebuild. `must-fail-both` has one that
  carries `build` come back from other work and build at once, and `must-fail-away` has one without it build as soon as
  every build server is away, though one of them still has its lease. With `PrebuildsOnlyWhileWaiting` it is what the
  queue holds to in the step that hands a job out (`Job::may_be_handed_out`): the `JobQueue` contract has a case for each
  way the other job may stand, and `crates/adapters/postgres/src/tests_jobs_beside.rs` has two servers ask at once.
- `OneDeployAtATime`: two deploys of one app are never at work at once, on whichever servers and whichever labels the app's
  server carries; `must-fail-newer` has the app's server leave the older one to its builder and build the newer one
  meanwhile. A newer deploy waits until the older one has ended, not only until its job is taken: the app's server may be
  building it, which `must-fail-overlap` forgets. One whose deployment was kept ready still counts while a server is at
  work on it, which `must-fail-kept` forgets. `crates/application/src/helping_walk_tests.rs` walks this claim,
  `NeverBoth` and `EventuallyEnds` over the code, in every order of five steps, with both ways a deployment and its job
  may disagree.
- `EventuallyEnds`: every deploy that has a job ends, ready or failed, whatever its build servers do; `must-fail-waits` has an app's
  server without `build` wait for the prebuild while every build server is away, and `must-fail-queued` has one that
  carries it wait for a prebuild that is only queued while every other server is at work or away.

What `EventuallyEnds` rests on: the app's server is free again in the end. For one that carries `build` the others may stay
at work, or away, for good. One without it waits, as before, for a prebuild that is queued for servers at work, so there each
of them is taken to finish its other work in the end.

`BuildServersTwoMC` has the two deploys apart, with fewer comings and goings. In `BuildServersSlipsMC` the older one's
deployment and job disagree once (`Slips`): its job was never queued, or it is queued again and the deployment is kept
ready by a report that was only late. `must-fail-lost` has the first count for good, and `must-fail-over` has a server that
hands its builds over hold the job of the second for good: no newer deploy is built then. How far the models go: the app stays on its
server, and one that is not placed yet is left out (decision 0094).
