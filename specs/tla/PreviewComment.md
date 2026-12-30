# `PreviewComment.tla`

## What it models

The comment on a pull request that says how its preview stands (decisions 0032 and 0084; `update_comment` in
`bins/control-plane/src/pull_requests.rs`): a build and both smoke reports each telling of a change at once, in any
control plane, reading the newest deployment, writing the comment for as long as GitHub takes, and looking again. With the
newest it reads whether an earlier one answers for the branch, whose address the comment keeps when the newest push was
skipped. Meanwhile a person may remove that one, or it starts to answer: nothing orders the jobs of two deployments, so
an older build may end after a newer push was skipped

## What was checked

**Yes**, every CI run that touches a spec: every state of `PreviewCommentMC` (32,796 of them), with liveness. Three
naive versions must break: each writes once, each writes twice at most, and each looks again at the newest alone

## What `PreviewComment` claims

- `SaysTheNewest`: once nobody is writing, the comment says the deployment as it is, with its picture once that has come, and
  the address of an earlier one only while that one answers.
- `EachEnds`: everyone who writes comes to an end. Each further write needs a change of the deployment to go with it, so
  the loop has no number of times at which it stops, and needs none.

`PreviewCommentMC.must-fail.cfg` writes once: who read the deployment before its picture came is held up at GitHub and
writes last. `PreviewCommentMC.must-fail-twice.cfg` looks again but writes twice at most: the second write is overtaken in
turn. `PreviewCommentMC.must-fail-earlier.cfg` compares the newest deployment alone when it looks again: an earlier one
removed while GitHub took the comment keeps its address there.

The code reads the earlier one only where the newest was skipped, which is the only comment that speaks of it.

Taken as given: GitHub takes a write before it answers it, and answers. One that times out and is taken later, or a writer
that is stopped or refused before it looks again, leaves the comment as it was until the branch is next told of. Not
modelled: two first comments added at the same moment, which decision 0032 accepts.
