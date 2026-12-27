# `LiveLook.tla`

## What it models

Looks at the site after each deploy (`.github/workflows/live.yml`, `.github/deploy/live-look.sh`) while others push and
their deploys go out: CI passing or failing each commit, Deploy runs one at a time that let go to a newer push, succeed,
or fail and put the site back, and looks that start any time later, take a while, and ask for the newer Deploy runs only
once they failed

## What was checked

**Yes**, every CI run that touches a spec: every state of `LiveLookMC` (7,240 of them: three commits, each broken or
not), with liveness. Five naive versions must break: a look with the newest `main`, one after a run that put nothing
live, one whose every failure counts, one that takes a newer deploy that put the site back for one that was never there,
and looks that end one another

## What `LiveLook` claims

- `RedMeansBroken`: a look is red only over pages that are not as their own commit says.
- `BrokenIsTold`: broken pages that stay live turn a run on `main` red in the end: their look, or CI or the deploy of a
  commit after them, which is fixed first and whose own deploy is looked at.

`LiveLookMC.must-fail.cfg` looks with the newest `main`, as run 51214482691 did over a site that was fine.
`LiveLookMC.must-fail-always.cfg` also looks after a Deploy run that let its build go. `LiveLookMC.must-fail-fails.cfg`
counts a look under which a newer deploy switched the site, and `LiveLookMC.must-fail-succeeded.cfg` one that saw the pages
of a deploy that failed and was put back. In `LiveLookMC.must-fail-cancels.cfg` each look ends the one that runs, as the
workflow's concurrency group did: an older deploy's look that starts late ends the one at what is live, then leaves its own
answer to it.

Taken from GitHub: Deploy runs go one at a time, and a run's number grows with its start. Taken as given: an older commit
never goes out after a newer one (`not-older.sh`). Not modelled: a person who runs a workflow again.
