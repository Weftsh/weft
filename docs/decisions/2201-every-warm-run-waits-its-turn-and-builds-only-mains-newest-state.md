# 2201: Every run of warm.yml keeps its place, and builds only what main's manifests are in its turn

Date: 2026-12-29. Status: accepted. Changes 0253 on which runs wait.

## Question

Of the runs of `warm.yml` one went and one waited, and a run that came took the waiting one's place. GitHub does not promise
that runs come in the order of their pushes (#2179). When an older push's run comes last, the newest one's is gone, and
`main`'s manifests have no file until the next push. How do they get it in whichever order the runs come?

## Decision

- **`queue: max` in the group.** A run that comes replaces none that waits; GitHub keeps up to 100. Still one runs at a time.
- **In its turn, `ask` looks at `main` as it is now.** When `main`'s manifests have another name than the run's own, the run
  ends and builds nothing: a newer push's run sees to those. Main's own `warm-name.sh` names main's, since a push may change
  that script too.
- **What a run builds and attests is its own push's commit**, as before.

`specs/tla/WarmDependencies.tla` has the runs come, and get their turns, in any order. It breaks without the first
(`WarmDependenciesOrderMC.must-fail-replaces.cfg`) and without the second (`must-fail-any-state.cfg` beside it: the runs of
older pushes that come late put up their files, and the newest three no longer hold `main`'s).
`xtask/src/workflows_warm_tests.rs` holds the workflow to both.

## Seen on GitHub

No workflow here used `queue: max` before. On 29 December 2026 a throwaway one, with this group's three lines, got four
pushes within 20 seconds, each run 45 seconds long. One ran and three waited at the same time, and all four ran to their end, one
after another. With one waiting place, two of them would have been cancelled.

## What it costs

A run that was replaced now has its turn: a job of seconds, which ends there unless `main` still has its manifests. A state that
`main` has left by then is no longer built.

## Not chosen

- **A last job that starts a run of `main` when its file is missing**: a token that may start runs, for what the queue gives
  without one.
- **A run that builds `main`'s newest commit in place of its own**: the attestation names the commit of the run's push, and
  would be wrong.

## Consequences

If the newest push's run is cut off, its state may have no file until the next push, as before. An older run started again by
hand ends in its first job when `main`'s manifests are others by now.
