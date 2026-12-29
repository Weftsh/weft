# 2245: A run of warm.yml builds only with the copy of the workflow that main has in its turn

Date: 2026-12-29. Status: accepted. Changes 2201 on which waiting runs build.

## Question

Every run of `warm.yml` keeps its place (`queue: max`) and works with its own push's copy of the workflow. In its turn it
compared what it builds for, the name of `main`'s archive, and not what it builds with. When a build fails for a reason in the
workflow, no file gets there, and most pushes leave the manifests alone. So each run that waits builds again and fails
again, up to an hour each, and the run of the push that mended the workflow waits behind them all.

## Decision

In its turn, `ask` first compares `.github/workflows/warm.yml` and `tools/lib/warm-publish.sh` of the run's own commit with
`main`'s as they are now. When one differs, or `main` has none, the run builds nothing and its log says which file it was:
the run of a newer push has `main`'s copy. With both the same, it answers as decision 2201 says.

In `specs/tla/WarmDependencies.tla` each push has a copy, and no run starts to build with one that is not `main`'s in its turn.
`WarmDependenciesOrderMC.must-fail-any-copy.cfg` is the workflow without this, and breaks. The other claims hold as before.
`a_run_builds_only_for_the_manifests_main_has_in_its_turn` (`xtask/src/workflows_warm_tests.rs`) holds the workflow to it.

## What it costs

- An older run no longer stands in for a newest one that was cut off, when the copy changed between their pushes. `main`'s
  state then has no file until the next push, and sessions build without one until then. With the same copy it still does.
- A change to a comment in either file counts as another copy. The newest push's run builds in place of the older one.

## Not chosen

- **Ending a run because the one before it failed**: a build that fails for something outside, such as a download, is
  mended by the next run, which this would take away.
- **Building with `main`'s copy in place of its own**: GitHub reads the workflow at the run's push, and nothing in a run can
  change that.

## Consequences

While a failing build has no fix on `main` yet, the runs with that same copy still each try. A fix ends them: each takes the
seconds of its first job, and then the fix's own run has its turn.
