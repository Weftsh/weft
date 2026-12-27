# `ReleaseFinish.tla`

## What it models

The comment that a release is out, on each issue it closed, written by several calls at once (`finish` in
`tools/factory/release.py`): each reading which issues miss it, then for one after another looking again, writing,
reading what is there and deleting its own when it came second, and gone after any of these, while anybody calls again

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReleaseFinishMC` (48,501 of them: three calls for two issues,
one of them gone midway), with every issue told in the end. Four naive versions must break: no second look before
writing, no look after it, a call that deletes its own whichever was first, and one that goes on after it deleted its
own

## What `ReleaseFinish` claims

- `DoneIsTold`: a call that ends with "all are there" is right: every issue has the comment.
- `StaysTold`: an issue that got the comment keeps one. Two calls never delete both.
- `OnlyAtOnce`: a call writes on no issue that had the comment when it looked again. So calls one after another, also after
  one that broke off, write none twice. A second one takes two calls within the round trip between the look and the writing.
- `OneAtMost`: a call writes a second comment on one issue at most, and stops there.
- `NoneSpare`: a second comment stays only when its call was gone before it could delete it.
- `AllTold`: in the end every issue has the comment, whichever calls were gone midway, if somebody calls again.

`ReleaseFinishMC.must-fail-blind.cfg` does not look again before it writes, and `ReleaseFinishMC.must-fail-trusting.cfg` not
after it wrote: two calls that keep step, a second for each issue, then write two on every one.
`ReleaseFinishMC.must-fail-any.cfg` deletes its own when there is another, whichever was first.
`ReleaseFinishMC.must-fail-stays.cfg` goes on after it deleted its own.

Taken from GitHub: a list of an issue's comments has every one that was written before it was asked for, and a later comment
has a higher number. Not modelled: somebody who deletes a comment or opens an issue again meanwhile, and a deletion GitHub
refuses: the call then names the comment to delete.
