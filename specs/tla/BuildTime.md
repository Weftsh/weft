# `BuildTime.tla`

## What it models

The clean builds of one pull request (`.github/workflows/build-time.yml`) while it is pushed to and labels go on and off
it, and what is read of them (`ci()` in `tools/factory/merge.py`, `checked()` in `tools/factory/brief.py`): GitHub
starting a run for each event, some time after it and in any order, and first ending the one that is going in the same group;
a run that asks for the label as it is now and may get no answer; builds that end well or, too slow and not signed off,
badly; and the sweep that ends an older commit's runs (`older-runs.yml`, `tools/factory/older_runs.py`, decision 2184), one
going and one waiting, with pushes between its two questions. With other constants it is the walk (`walk.yml`), which goes in
and out of draft, and GitHub sends an event only for out

## What was checked

**Yes**, every CI run that touches a spec: every state of `BuildTimeMC` (79,174 of them: one push, the sign-off on and
off), `BuildTimeLabelsMC` (28,308: one push, the sign-off, another label) and `BuildTimeWalkMC` (84,139: one push, out of
draft, back, and out again), with liveness. Nine naive versions must break, below

## What `BuildTime` claims

- `OnlyAFailureFails`: the merger takes a commit's builds for failed only when one of them failed, or while the run that
  replaces a cancelled one is still to show.
- `NoBuildForNothing`: only a push and the sign-off's label start builds.
- `NothingHidden`: no run that built nothing is read in place of one that did.
- `OlderEnds`: a run of an older commit goes on only until the newest commit's shows and the sweep it asks for is over.
- `Answered`: in the end the newest build is of the newest commit with the labels it has, and has ended. When GitHub did not
  answer its question, with those of its event.

As the workflows were until #2184, with one group for the pull request and by the event alone:
`BuildTimeMC.must-fail-order.cfg`, and `BuildTimeWalkMC.must-fail.cfg` for the walk. The groups and the sweep are right, and
the run that starts last goes by an older event: `BuildTimeMC.must-fail-event.cfg` and `BuildTimeWalkMC.must-fail-event.cfg`.
`BuildTimeMC.must-fail-first.cfg` asks for the newest commit before it lists the runs, and ends those of a push between.

`BuildTimeMC.must-fail.cfg` is all as it was before #758: every label cancels a run, which counts as failed.
`BuildTimeMC.must-fail-counts.cfg` keeps the labels apart, but a run that the sign-off's label cancelled counts for good.
`BuildTimeMC.must-fail-skip.cfg` leaves the job out by an `if`, in the group of the run that is going, which ends for
nothing. `BuildTimeMC.must-fail-hides.cfg` gives the left out run the builds' name, and it hides one that failed.

Taken from GitHub: when a run is listed, the pull request's newest commit is that run's or a later one. Not modelled: a run
somebody cancels by hand, which counts as failed until it is run again, nor a branch that is set back to an older commit,
whose new runs are in the group of its old ones. When the sweep gets no answer, an older run goes on to its end.
