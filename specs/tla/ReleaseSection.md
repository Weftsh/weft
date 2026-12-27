# `ReleaseSection.tla`

## What it models

One pull request that brings a release's section back to `main`, opened by several calls at once (`by_pull_request` in
`tools/factory/release.py`): each reading the pull requests and the branch, pushing, opening the pull request, reading
which labels it had and putting on `needs-qa`, and gone after any of these, while somebody makes a branch of that name
and an agent moves the pull request on

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReleaseSectionMC` (1,716 of them: three calls, two of them
gone midway), with the pull request handed over in the end. Three naive versions must break: a forced push, no look at
what the branch changes, and no look at the labels there were

## What `ReleaseSection` claims

- `NothingLost`: a branch somebody else made under that name is never pushed over.
- `OnlyTheSection`: no pull request is opened from a branch that changes anything but the section.
- `StartedOnce`: `needs-qa` never goes on after an agent moved the pull request on.
- `HandedOver`: in the end the factory has the pull request, whichever calls were gone midway, unless the branch is
  somebody's own.

`ReleaseSectionMC.must-fail-forces.cfg` forces its push. `ReleaseSectionMC.must-fail-trusting.cfg` does not look at what the
branch changes. `ReleaseSectionMC.must-fail-again.cfg` does not read which labels the pull request had.

Taken from GitHub: it opens no second pull request from one branch while one is open. Taken for given: a call puts its label
on within the minutes an agent needs to move a pull request on. Not modelled: somebody who pushes to the branch after it was
looked at, and a pull request closed while a call is under way.
