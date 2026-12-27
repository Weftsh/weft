# `FactoryMerge.tla`

## What it models

The merger looking at a pull request and merging it while others push to it and merge others (`tools/factory/merge.py`):
it reads the newest commit, then where `main` is, then what there is to know of it, some of which is about a newer one
after a push in between, then asks GitHub to merge the commit it read, which GitHub refuses once another is the newest;
commits that pass some time after their push or never; CI that ends either way, is cancelled by a push or run again; the
wait for it, which asks for nothing else and ends in a new look; the `main` that CI joined the commit with, and the
check on the two joined as they are now, which passes, fails or does not end; `stop-all` opened and closed

## What was checked

**Yes**, every CI run that touches a spec: every state of `FactoryMergeMC` (60,519 of them: one push, `stop-all` opened
twice, two merges of others) and of `FactoryMergePushesMC` (42,443: two pushes, `main` staying where it is), with
liveness. Five naive versions must break: a merge that does not name the commit, a merger that does not look again after
GitHub refused, one that merges after its wait on what the look before it said, one that never asks whether `main`
moved, and one that merges right after the check without a new look

## What `FactoryMerge` claims

- `OnlyWhatItLookedAt`: `main` gets no commit but the one the merger looked at and found allowed.
- `OnlyWhatPassedJoined`: what goes in passed, by CI or by the check, joined with the `main` that the merger's last look
  saw. `main` can still move between that look and the merge.
- `NeverPastAStop`: nor does it get one while a `stop-all`, or a label that gives the pull request to another agent, was
  there at the last question the merger asked before the merge. One that came while it waited for CI, or while the check
  ran, counts.
- `Merged`: a pull request that may merge, and whose join with `main` passes, is merged once both stop changing, while no
  `stop-all` is open.

`FactoryMergeMC.must-fail.cfg` merges the pull request without naming a commit, and a push after the look goes in unseen.
`FactoryMergeMC.must-fail-once.cfg` does not look again after GitHub refused, and the newer commit stays though it passed.
`FactoryMergeMC.must-fail-stale.cfg` merges as soon as the CI it waited for passed, and goes past a `stop-all` opened since.
`FactoryMergeMC.must-fail-blind.cfg` never asks whether `main` moved, and merges what nothing passed joined with it.
`FactoryMergeMC.must-fail-hasty.cfg` merges right after the check, and goes past a `stop-all` opened while it ran.

`tools/factory/merge_joined_test.py` holds the script to the last two, and `merge_test.py` to the others.

Taken from GitHub: it refuses a merge that names another commit than the newest. Not modelled: a label or a comment that
arrives after the look, which GitHub does not hold a merge to, and a force-push away and back within one look, which only
somebody who may write to the branch can make.
