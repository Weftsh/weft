# `WarmCheckout.tla`

## What it models

Runs of `tools/warm.sh` in one checkout, which share `target` and the folder `target.warm` beside it: each taking the
lock or ending, looking for a `target`, clearing away what lies beside it, downloading, checking, unpacking and
renaming; each program that breaks off; a run stopped at any step, with what it started, without it, or by a signal at
which it clears away first; and a build that makes a `target` of its own meanwhile

## What was checked

**Yes**, every CI run that touches a spec: every state of `WarmCheckoutMC` (25,293 of them: three runs), with liveness,
deadlock checking on. Five naive versions must break: no lock, a lock that what a run starts does not hold, unpacking as
`target` itself, looking for a `target` only before the lock (in two ways), and heeding a signal during the rename

## What `WarmCheckout` claims

- `NeverHalf`: `target` never holds only a part of the dependencies.
- `OnlyCheckedUnpacked`: the archive never changes between its check and the end of its unpacking.
- `NotTwice`: no run downloads or unpacks what another has put in place.
- `LeftAlone`: a `target` with something in it is never changed, whether a run or a build made it.
- `NothingBeside`, `ClearedAway`: a run that goes through leaves nothing beside `target`, nor what a stopped one left there.
- `AllEnd`: every run ends, and so does all it started.

`WarmCheckoutMC.must-fail-no-lock.cfg` has no lock, and one run renames what another still unpacks. In
`WarmCheckoutMC.must-fail-own-lock.cfg` what a run starts does not hold its lock, and its `mv` does the same after the run
was stopped. `WarmCheckoutMC.must-fail-in-place.cfg` unpacks as `target` itself. `WarmCheckoutMC.must-fail-asks-first.cfg`
looks for a `target` before the lock and not after, and downloads what another run has just put there;
`WarmCheckoutMC.must-fail-left-beside.cfg` is the same version, which leaves what a stopped run left. In
`WarmCheckoutMC.must-fail-heeds.cfg` a signal comes during the rename: the run clears away one half while `mv` renames the
other. These last three were so in `warm.sh` itself, and `tools/lib/warm_test.sh` has a case for each.

Not modelled: whoever removes `target`, and a run whose `rm` fails. The release is in `WarmDependencies`.
