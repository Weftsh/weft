# `PreviewRemovalQueue.tla`

## What it models

A build that waits when the deployment it is of is removed (decision 0258; `crates/application/src/builds_unbuilt.rs`,
`settle` in `crates/application/src/prebuilds.rs`), a deploy's own or one made again on a server that lacks it: two
control planes, each asked for work, reading what was removed and then what production keeps, claiming or ending the job
and then ending the deployment; the removal, production pointed at it or letting go of it, a prebuild that fails, a
lease that runs out, a report lost and a control plane stopped between any two steps

## What was checked

**Yes**, every CI run that touches a spec: every state of `PreviewRemovalQueueMC` (766 of them), with liveness. Three
naive versions must break: a job handed out on what was read before it was claimed, one ended as failed, and what
production keeps read before what was removed

## What `PreviewRemovalQueue` claims

- `RemovedIsNotBuilt`: no server begins to build a deployment that was removed.
- `RunsToItsEnd`: the deployment of a build that is under way waits for what its server reports.
- `EndsAsItIs`: a deployment that ends with nothing built is never said to have failed, and one that is ready stays ready.
- `KeptIsBuilt`: what production serves or can be rolled back to is built again where it is missing, removed or not.
- `RemovedEnds`, `GoneLeavesTheQueue`: what waits for a removed deployment leaves the queue, and the deployment does not
  stay building.

This is what `PreviewRemoval` leaves out of the queue. That a push and a changed variable do as `PreviewRemoval` says is held
by `builds_unbuilt_tests.rs` and `redeploys_tests.rs`.

`must-fail-trusting` does not look at the deployment again once its job is claimed. `must-fail-as-failed` ends the job as
failed: a control plane that stops there has the next one tell the team of a deploy that failed. `must-fail-alias-first`
reads what production keeps before what was removed, and drops a build that production was pointed at in between.
