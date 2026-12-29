# `BuildTime.tla`

## What it models

The clean builds of one pull request (`.github/workflows/build-time.yml`) while it is pushed to and labels go on and off
it, and what is read of them (`ci()` in `tools/factory/merge.py`, `checked()` in `tools/factory/brief.py`): GitHub
starting a run for each event, some time after it, and first ending the one that is going in the same group; builds that
end well or, too slow and not signed off, badly; the sign-off's label going on and off, and others that change nothing

## What was checked

**Yes**, every CI run that touches a spec: every state of `BuildTimeMC` (6,532 of them: one push, the sign-off on and
off, two other labels), with liveness. Four naive versions must break: the workflow and the script as they were, a
cancelled run that still counts after a newer one, a job left out in the group of the run that is going, and one left
out under the builds' own name

## What `BuildTime` claims

- `OnlyAFailureFails`: the merger takes a commit's builds for failed only when one of them failed, or while the run that
  replaces a cancelled one is still to show.
- `NoBuildForNothing`: only a push and the sign-off's label start builds.
- `NothingHidden`: no run that built nothing is read in place of one that did.
- `Answered`: in the end the newest build is of the newest commit with the labels it has, and has ended.

`BuildTimeMC.must-fail.cfg` is the workflow and the script as they were: every label cancels a run, which counts as failed.
`BuildTimeMC.must-fail-counts.cfg` keeps the labels apart, but a run that the sign-off's label cancelled counts for good.
`BuildTimeMC.must-fail-skip.cfg` leaves the job out by an `if`, in the group of the run that is going, which ends for
nothing. `BuildTimeMC.must-fail-hides.cfg` gives the left out run the builds' name, and it hides one that failed.

Not modelled: that GitHub can start the runs of two events the other way round, as it did on #2153
(`FactoryCheck.md`). `OnlyAFailureFails` and `Answered` break then: the older event's run ends the newer one's. Nor a run
somebody cancels by hand, which counts as failed until it is run again.
