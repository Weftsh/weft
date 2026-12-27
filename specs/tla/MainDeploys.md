# `MainDeploys.tla`

## What it models

What happens between a push to `main` and weft.sh (decision 0215; `.github/workflows/{ci,deploy-build,deploy}.yml`,
`.github/deploy/{find-build,not-older}.sh`): pushes at any moment, for ever or until they stop; CI and the build of each
commit, which take any time, end in any order and may fail; a Deploy run after every CI run, whatever its verdict, that
waits for the build; and GitHub's queues, where one run goes, one waits, and a newer one takes the place of the one that
waits

## What was checked

**Yes**, every CI run that touches a spec: every state of `MainDeploysMC` (7,554 of them: three commits that matter at
once), with liveness, and of `MainDeploysAgainMC` (173,416: a person runs CI again twice, on any of them). Five broken
versions must break: a push that ends the CI run that is going, one that ends the build of a commit CI passed, a Deploy
run with nothing to deploy that takes the place of one that waits, one that ends the Deploy run that is going, and a
deploy that does not look at what is live. `MainDeploysJobMC` (284,698 states) has the job that runs a red CI run again
(decision 0267, `tools/factory/main_again.py`) with liveness, whether or not GitHub starts a deploy after such a run,
and `MainDeploysJobAgainMC` (51,882) a person beside it. Three broken jobs must break: one that does not look for a
newer run, one that leaves a newer run it cancelled, and one that leaves the deploy to GitHub

## What `MainDeploys` claims

It has the queues as they are since decision 0264, which `xtask/src/workflows_queues.rs` holds the workflows to: CI on
`main` lets the run that is going end and keeps the newest push waiting, every commit's build is a queue of its own, and a
Deploy run with nothing to deploy takes no place in the deploys' queue.

- `RunsWhatPassed`: weft.sh runs only a commit that CI passed and that was built.
- `NeverBack`: weft.sh never goes back to an older commit, also when a person runs an older commit's CI again.
- `StartedCiEnds`: on `main`, no push ends a CI run that has started.
- `PassedGoesLive`: once CI passed on a commit, that one or a newer one goes live, also while pushes go on for ever and
  when newer commits fail CI.
- `NewestIsLive`: when pushes stop, the newest commit CI passed is live, and stays.

`MainDeploysMC.must-fail-cancels.cfg`, `MainDeploysMC.must-fail-builds.cfg` and `MainDeploysMC.must-fail-queue.cfg` are the
three workflows as they were before it: a push cancels the CI run that is going; it cancels the build of a
commit CI passed; and the Deploy run of a CI run that failed takes the place of a deploy that waits, then deploys nothing.
`MainDeploysAgainMC.must-fail-older.cfg` deploys without a look at what is live.

`MainDeploysMC.must-fail-supersede.cfg` lets a Deploy run end the one that is going. When pushes that CI passes come faster
than a build ends, nothing ever goes live, and only pushes that never stop show it: a commit that a newer one CI passed
stands in for is forgotten, so three commits at once are enough for any number of pushes.

Two things the last two claims do not promise. A build that fails of itself, though CI passed: its Deploy run is red, a
deploy whose place it took while that one waited is gone too, and both go live with the next commit that does. And a person
who runs an older commit's CI again: that run or its deploy may take the place of a newer one that waits, so
`MainDeploysAgainMC` holds only what must never happen.

Taken from GitHub: a CI run that ends starts a Deploy run in seconds, in the order CI runs end, also one that was cancelled
before it began. Taken as given: every run ends, and a deploy that has its build goes live. Not modelled: a push of nothing
but documents that neither CI nor the build runs for, a deploy or a build started by hand, and what `install.sh` does on the
server, with its rollback.
