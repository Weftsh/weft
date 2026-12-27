# `ReleaseBranch.tla`

## What it models

A release's branch, opened by several calls at once (`branch` in `tools/factory/release.py`): each reading the branch,
pushing its own commit and hearing of it, and gone between any two of these, while somebody opens the branch by hand,
first at the commit to release and then with a section on top

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReleaseBranchMC` (762 of them: three calls, two of them gone
midway), with the branch opened in the end. Three naive versions must break: a push as git does it by itself, a forced
push, and an answer that does not look for the section

## What `ReleaseBranch` claims

- `LeftAlone`: a branch that is there is never changed by a call, whoever made it and whenever.
- `WhatItNamed`: the branch a call answered 0 with has a section, and is still the one it named.
- `Opened`: in the end every call has named the one section, whichever calls were gone midway, unless somebody's own
  branch has none.

`ReleaseBranchMC.must-fail-follows.cfg` pushes as git does by itself: a branch somebody opened at the commit to release, a
moment after the call looked, moves under them. So the script's push may only make the branch (`--force-with-lease` that
names no commit). `ReleaseBranchMC.must-fail-forces.cfg` forces its push. `ReleaseBranchMC.must-fail-trusting.cfg` answers
with any branch of that name.

Tried with git 2.43: that push is refused when the branch is there, also at the pushed commit's own parent. Not modelled:
what is pushed to the branch once it has its section, as the recordings of a walk.
