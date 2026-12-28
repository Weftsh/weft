# `FactoryMerge.tla`

## What it models

The merger looking at a pull request and merging it while others push to it and merge others (`tools/factory/merge.py`):
it reads the newest commit, then where `main` is, then what there is to know of it, some of which is about a newer one
after a push in between, then asks GitHub to merge the commit it read, which GitHub refuses once another is the newest;
commits that pass some time after their push or never; CI that ends either way, is cancelled by a push or run again; the
wait for it, which asks for nothing else and ends in a new look; the `main` that CI joined the commit with, and the
check on the two joined as they are now, which passes, fails or does not end; `stop-all` opened and closed; a pull
request that stands on another one, in a stack with it: the stack read with the newest commit and taken apart, `main`
made its base once the lower one is merged, its merger that lets go before that and is started again after it, by its
label taken off and put on in two calls, somebody who puts it in a stack again or changes the base too, and a run of the
script, its own or the lower one's, that is ended at any step

## What was checked

**Yes**, every CI run that touches a spec: every state of `FactoryMergeMC` (60,519 of them: one push, `stop-all` opened
twice, two merges of others) and of `FactoryMergePushesMC` (42,443: two pushes, `main` staying where it is) and
of `FactoryMergeStackMC` (284,979: on another one, a push, `stop-all`, a second stack and an ended run, one of each), with
liveness. Ten naive versions must break: a merge that does not name the commit, a merger that does not look again after
GitHub refused, one that merges after its wait on what the look before it said, one that never asks whether `main`
moved, one that merges right after the check without a new look,
one that does not ask whether it is in a stack, one that merges a stack as one, one that takes a CI that saw another
branch for one that saw `main`, one that starts nobody once the lower one is merged, and one that leaves the label off when
a run was ended with it off

## What `FactoryMerge` claims

- `OnlyWhatItLookedAt`: `main` gets no commit but the one the merger looked at and found allowed.
- `OnlyWhatPassedJoined`: what goes in passed, by CI or by the check, joined with the `main` that the merger's last look
  saw. `main` can still move between that look and the merge.
- `NeverPastAStop`: nor does it get one while a `stop-all`, or a label that gives the pull request to another agent, was
  there at the last question the merger asked before the merge. One that came while it waited for CI, or while the check
  ran, counts.
- `OnlyItself`: nothing goes in with it. The one it stands on was merged before, by its own merger and its own verdicts.
- `Merged`: a pull request that may merge, and whose join with `main` passes, is merged once both stop changing, while no
  `stop-all` is open and the one it stands on, if any, is merged.

`FactoryMergeMC.must-fail.cfg` merges the pull request without naming a commit, and a push after the look goes in unseen.
`FactoryMergeMC.must-fail-once.cfg` does not look again after GitHub refused, and the newer commit stays though it passed.
`FactoryMergeMC.must-fail-stale.cfg` merges as soon as the CI it waited for passed, and goes past a `stop-all` opened since.
`FactoryMergeMC.must-fail-blind.cfg` never asks whether `main` moved, and merges what nothing passed joined with it.
`FactoryMergeMC.must-fail-hasty.cfg` merges right after the check, and goes past a `stop-all` opened while it ran.
`FactoryMergeStackMC.must-fail-unaware.cfg` does not read the stack: GitHub refuses each merge, and it never goes in (#1580).
`FactoryMergeStackMC.must-fail-whole.cfg` merges the stack as one, and the lower one goes in though nobody passed it.
`FactoryMergeStackMC.must-fail-trusting.cfg` believes the CI from before `main` was its base, which never saw `main`.
`FactoryMergeStackMC.must-fail-silent.cfg` starts nobody after the lower one's merge, and the upper one waits for ever.
`FactoryMergeStackMC.must-fail-forgetful.cfg` starts only one that has its label: a run ended between the two calls leaves it
off, and the upper one waits for ever.

`tools/factory/merge_stack_test.py` holds the script to these five, `merge_joined_test.py` to `blind` and `hasty`, and
`merge_test.py` to the others.

Taken from GitHub: it refuses a merge that names another commit than the newest, and any merge by that call of one in a
stack; taking a stack apart moves no base (#1584 kept its own on 2026-12-28). Taken as given: once a run of the lower
one's merger is ended before it started the one above, the script is run for the lower one again. Not modelled: how that run
tells the label it finds off from one that somebody else took off, and a branch that gets commits after it was merged, which
`merge_stack_test.py` tries both; a label or a comment that arrives after the look, which GitHub does not hold a merge to,
and a force-push away and back within one look, which only somebody who may write to the branch can make.
