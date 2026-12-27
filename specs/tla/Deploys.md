# `Deploys.tla`

## What it models

Production deploys of one project (decision 0040; `crates/application/src/deployments.rs`): deploys made in order,
builds finishing ready, failed or skipped (decision 0068) in any order, the control plane that hears one finish deciding
whether it goes live and applying that with a compare-and-set, a person rolling back and promoting at the same time, a
control plane stopping once the queue has a build's end or before production has moved, its server reporting again or
gone for good, and the queue handing out what nobody was told

## What was checked

**Yes**, every CI run that touches a spec: every state of `DeploysMC` (218,526 of them: three deploys, two acts by a
person, two revisions kept) and of `DeploysReportsMC` (43,734: two deploys, two acts, one end lost on the way, one
server gone and one report repeated), with liveness. Eight naive designs must break: promoting every ready build as it
finishes, checking "newer" but letting a build override a rollback, judging "newer" against an earlier read, taking a
repeated report as done though production never moved, promoting on every repeated report, waiting for a report whose
server is gone, calling a build ready that the queue alone knows of, and letting a promotion made late pass a person's
own

## What `Deploys` claims

- `ServesReady`: production serves a ready revision that was built, or nothing before the first; `must-fail-guess`
  takes a build that succeeded for ready though its report was lost, and one the project's rules skipped goes live.
- `NeverOlderOnItsOwn`: a build finishing never takes production back to older code; `must-fail-naive`
  promotes every ready build, and a slow build of an earlier push replaces a newer one. `must-fail-stale`
  judges "newer" against production as it was when the build finished, not the alias its compare-and-set
  read, and the same happens.
- `RollbackHolds`: after a rollback, production stays where the person put it until a person promotes
  something; `must-fail-nopin` lets a build that was still running put the bad code back.
- `PromoteHolds`: a build that stood ready as a person promoted an older one never goes live by itself later;
  `must-fail-gives-way` judges a promotion made late by "newer" alone.
- `EndsOnNewest`: left alone, production ends on the newest deploy that built, whatever order builds finished in, and
  whether or not a control plane stopped between keeping a build ready and moving production; `must-fail-once` takes
  the server's repeated report as done, and production stays on the older build for good, as it does with
  `must-fail-reports`, which waits for a report from a server that is gone.
- `EveryEndIsTold`: the queue lets go of every build that succeeded in the end, whoever stopped on the way.
- `NeverReplays`: a report repeated once the job queue was told of its build's end moves nothing; `must-fail-again`
  promotes again, over a person who has put production elsewhere since.
