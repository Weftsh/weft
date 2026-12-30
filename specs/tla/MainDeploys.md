# `MainDeploys.tla`

## What it models

What happens between a push to `main` and weft.sh (decision 0215; `.github/workflows/{ci,deploy-build,deploy}.yml`,
`.github/deploy/{find-build,not-older}.sh`): pushes at any moment, for ever or until they stop; CI and the build of each
commit, which start and end in any order, take any time and may fail; a Deploy run after every CI run, whatever its verdict, that
waits for the build; and GitHub's queues, where one run goes, one waits, and one that comes takes the place of the one that
waits; and the job that asks for what the newest commit lost (`main-again.yml`, `tools/factory/main_again.py`)

## What was checked

**Yes**, every CI run that touches a spec: every state of `MainDeploysMC` (21,304 of them: two commits that matter at once)
and of `MainDeploysAgainMC` (139,812: a person runs CI again beside it, on any of them), both with liveness, and whether or
not GitHub starts a deploy after a run that a workflow asked for. Twelve broken versions must break. `MainDeploysMC` with
`Commits = 3` held too, by hand on 2026-12-29: 815,548 states, two and a half to five minutes, which is too long for every run.
Do that again after a change to the rules.

`MainDeploysAgainMC` with `Commits = 3` and `MaxAgain = 1` breaks `PassedGoesLive`, by hand on 2026-12-30. CI passes a commit
on a run the job asked for, and GitHub starts no deploy after it. Then pushes go on for ever, and each look finds a CI run that
is red or lost: the job asks for that one again, and never comes to the deploy it owes. In the model it is the owed commit's own
run: a person starts it once, and from then on the job does, because `tried` holds only the newest commit. So once a newer one
has had a run and is forgotten, the owed one's next red counts as a first attempt again. `main_again.py` asks for a red run at
its first attempt only and goes by `main`'s history, which forgets none, so for real a newer commit's run would have to be red
or lost at every look, half a minute apart. `NewestIsLive`, `NewestIsChecked` and every invariant hold at that size
(6,264,512 states)

## What `MainDeploys` claims

It has the queues as they are since decision 0264, which `xtask/src/workflows_queues.rs` holds the workflows to: CI on
`main` lets the run that is going end and keeps the one that comes last waiting, every commit's build is a queue of its own,
and a Deploy run with nothing to deploy takes no place in the deploys' queue. And it has the job as it is since decision 2195.

- `RunsWhatPassed`: weft.sh runs only a commit that CI passed and that was built.
- `NeverBack`: weft.sh never goes back to an older commit, also when a person runs an older commit's CI again.
- `StartedCiEnds`: on `main`, no push ends a CI run that has started.
- `WaitsToDeploy`: only a run that will deploy takes a place among the deploys.
- `NewerRunAnswers`: the job runs no commit's CI again when a newer one had a run as it looked.
- `PassedGoesLive`: once CI passed on a commit, that one or a newer one goes live, also while pushes go on for ever and
  when newer commits fail CI. With a person who runs CI again (`MainDeploysAgainMC`) that is claimed for two commits that
  matter at once, and three break it: see "What was checked".
- `NewestIsLive`: when pushes stop, the newest commit CI passed is live, and stays.
- `NewestIsChecked`: when pushes stop, the newest one's CI run has ended.

Broken queues, each a `must-fail` configuration: `cancels`, a push cancels the CI run that is going; `builds`, it cancels the
build of a commit CI passed; `queue`, the Deploy run of a CI run that failed takes the place of a deploy that waits, then deploys
nothing; `older`, a deploy without a look at what is live.

`supersede` lets a Deploy run end the one that is going. When pushes that CI passes come faster than a build ends, nothing ever
goes live, and only pushes that never stop show it: a commit that a newer one CI passed stands in for is forgotten, so a few
commits at once are enough for any number of pushes.

Broken jobs: `before`, the one until decision 2195, which only a failure woke; `ids`, one that takes the run that came last for
the newest commit's; `deploys`, one that asks for no deploy whose place was taken; `early`, one that leaves while the deploy it
asked for waits; `blind`, one that runs a failed run again without a look for a newer commit; `leaves`, one that does not look at
CI again after its request; `silent`, one that leaves the deploy to GitHub.

Not promised: a build that fails of itself, though CI passed. Its Deploy run is red, a deploy whose place it took while that
one waited is gone too, and both go live with the next commit that does.

Taken from GitHub: a CI run that ends starts a Deploy run in seconds, in the order CI runs end, also one that was cancelled
before it began, and a run of a push or of a person that ends as cancelled wakes the job. Taken as given: every run ends, and a
deploy that has its build goes live. Not modelled: a push of nothing but documents that neither CI nor the build runs for, a
deploy or a build started by hand, an open issue with `stop-all`, and what `install.sh` does on the server, with its rollback.
