# `WarmDependencies.tla`

## What it models

`main`'s compiled dependencies, kept as files of one GitHub release for cloud sessions, each archive with the bundle of
its attestation beside it (decisions 0253, 2201 and 2245; `tools/lib/warm-name.sh` names an archive): pushes that change
the toolchain and the manifests, go back to an earlier state of them or leave them, and the same of the workflow and its
script, each starting a run with its own copy of those; the runs beginning to wait, and getting their turns, in any
order; one run at a time ending if `main` has another copy or another archive's name by now, and else asking whether its
archive and bundle are there, building, clearing away what is left under its name, sending the bundle and then the
archive, and removing the old ones, cut off at any step; archives from before there were bundles; and a session looking
for an archive, downloading it and then its bundle while either may go, and unpacking it or building without it

## What was checked

**Yes**, every CI run that touches a spec: every state of `WarmDependenciesMC` (300,195 of them: four pushes, up to
three names, two archives kept, the runs in the order of their pushes), of `WarmDependenciesOrderMC` (111,107: three
pushes, up to two copies of the workflow, two archives kept, the runs in any order), and with liveness of
`WarmDependenciesEndsMC` (33,405: three pushes, one archive kept, in any order), deadlock checking on. Four pushes in
any order hold too, by hand on 29 December 2026: 806,480 states, a minute, so CI has the smaller one. The copy is the
same for all in the first and the last; with up to two they hold too, by hand on the same day: 2,103,684 and 116,032
states. Ten naive versions must break: runs that put up at the same time, a broken-off file that counts as there, a
session that unpacks what it got without looking, a run that asks before its turn, an archive sent before its bundle, a
bundle removed before its archive, a bundle that a cut-off run left and nobody clears away, a run that takes the place
of the one that waits, a run that does not look at what `main` is in its turn, and one that looks at the name of
`main`'s archive alone

## What `WarmDependencies` claims

- `OnlyWholeUnpacked`: a session never unpacks an archive that is not whole, or that its own whole bundle does not attest.
- `NeverWithoutBundle`: an archive that a run sent is never there without its whole bundle, wherever a run was cut off. So
  whoever finds one can check it. Only archives from before there were bundles have none.
- `NeverReplaced`: a whole archive with its bundle is never replaced by another under the same name. One goes only as old,
  removed by a run that put up an archive with another name. Only one without its bundle is replaced.
- `SendsUndisturbed`: no run removes a file that another is still sending.
- `KeepsItsOwn`: no run removes the files it has just put up.
- `NoBundleLeft`: a run that is done with tidying leaves no bundle without an archive.
- `BuildsWithMainsCopy`: no run starts to build with a copy of the workflow that is not `main`'s in its turn. A build that
  fails for what the copy says is not tried again by the runs that wait once `main` has another.
- `NewestIsThere`: once `main` rests and its last run is not cut off, a whole archive for `main`'s newest state is there
  with its bundle, and both stay, also when an earlier run was cut off while sending. `NewestAtRest` says the same of
  every state in which no run is going.
- `SessionGoesOn`: a session unpacks an archive or builds without one. It never waits for a run.

`WarmDependenciesEndsMC` checks `NewestIsThere` and `SessionGoesOn`, with fewer pushes, because that takes TLC five times as
long for the same states. `WarmDependenciesMC` and `WarmDependenciesOrderMC` check the others.

`WarmDependenciesOrderMC.must-fail-replaces.cfg` is the workflow as it was before #2201: an older push's run that comes last
takes the newest one's place, and `main` rests without a file. In `WarmDependenciesOrderMC.must-fail-any-state.cfg` every run
keeps its place and none looks at `main`: those of older pushes come after the newest one's, and their archives push its out.
`WarmDependenciesOrderMC.must-fail-any-copy.cfg` is the workflow as it was before #2245: a run that waited builds with its own
push's copy after `main` got another.

`WarmDependenciesMC.must-fail-together.cfg` lets runs put up at the same time: one takes the file another is still sending
for a broken-off one, and removes it. `WarmDependenciesMC.must-fail-halves.cfg` takes broken-off files for files that are
there, and the whole ones are never made. `WarmDependenciesMC.must-fail-unchecked.cfg` has the session unpack what it got
without looking. In `WarmDependenciesMC.must-fail-asks-early.cfg` a run asks before its turn: the archive a run found is
removed as old by the run before it, which had asked while `main` was still at its state.
`WarmDependenciesMC.must-fail-archive-first.cfg` sends the archive before its bundle, and
`WarmDependenciesMC.must-fail-bundle-goes-first.cfg` removes the bundle before its archive: cut off between the two, a whole
archive stays that nobody can check. `WarmDependenciesMC.must-fail-bundle-left.cfg` does not clear away the bundle that a
cut-off run left, and GitHub refuses every later one with that name. `tools/lib/warm-publish_test.sh` has a case for each of
these last three.

Taken from GitHub: with `queue: max` no run that waits in a `concurrency` group is replaced, `main` as a run reads it is no
older than the run's own push, and a release refuses a name it has. Not modelled: an old run started again by hand, more than
the 100 runs that GitHub lets wait, a build that fails other than by being cut off, and what is inside a file or differs in a
copy. A bundle attests one whole archive, so the two being whole and of
one run stands for the check.
