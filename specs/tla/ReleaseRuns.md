# `ReleaseRuns.tla`

## What it models

Runs of the Release workflow (`.github/workflows/release.yml`) started at any time, for one version or two, as releases
or rehearsals: GitHub running one of a concurrency group at a time, a newer waiting run taking the place of an older
one, each run asking whether its version is out, building, publishing and adding the Mac's CLI, failing at any of them,
and one run's failed jobs run again without asking

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReleaseRunsMC` (26,533 of them: three runs, two versions),
with liveness. Four naive versions must break: no group, a group that ends the run that is going, one group for every
version, and rehearsals in their version's group

## What `ReleaseRuns` claims

- `OneAtATime`: two runs never make one version at once.
- `BuildsNothingThatIsOut`: a run whose version is out refuses before it builds, unless it is a run's failed jobs run again.
- `NoneIsEnded`: no run ends one that is going.
- `WaitsForItsOwnVersion`: a run waits only for one of its own version, and no rehearsal waits or is waited for.
- `Ends`: a run that waits goes on, or a newer one takes its place.
- `OutUnlessAllFailed`: a version somebody released is out in the end, unless each run for it failed or was replaced by one
  that failed. So a run that waited for one that failed goes on and may publish.

`ReleaseRunsMC.must-fail.cfg` has no group, as `release.yml` had none. In `ReleaseRunsMC.must-fail-cancels.cfg` a second run
ends the first. `ReleaseRunsMC.must-fail-wide.cfg` has one group for every version, and
`ReleaseRunsMC.must-fail-rehearsals.cfg` puts a version's rehearsals in its group. `cargo xtask check` refuses each of the
four in `release.yml`.

Taken from GitHub: what it does with a concurrency group, and that `gh release create` refuses a version that is out. That
is all that stops the failed jobs of an older run, run again after another run published: they build, and publish nothing.
