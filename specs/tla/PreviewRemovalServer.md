# `PreviewRemovalServer.tla`

## What it models

How a server deletes the builds that are gone (decision 1000; `bins/agent/src/gone_builds.rs` and `builds_here.rs`),
held to it by `gone_builds_tests.rs` and `one_off_tests.rs`: one address with two deployments, the control plane routing
it to either and each going for good; the server fetching that table and writing down what it serves, the one before
standing in for one not built yet; a job handed over before the server knows of it, whose build succeeds or fails;
processes started and stopped; and beside all that the question which builds are gone, a second look as a deletion
begins, files deleted one after another, commands that run in a copy of a build, and an agent that stops between any two
steps

## What was checked

**Yes**, every CI run that touches a spec: every state of `PreviewRemovalServerMC` (16,114 of them), with liveness.
Seven flawed versions must break: a build counted as used by what the control plane routes and not by what the server
serves, no second look, a deletion begun while a table is fetched, a job that begins while a build is deleted, a command
that does, a command begun on what is left of a build, and only whole builds asked about

## What `PreviewRemovalServer` claims

- `TakesNothingInUse`: nothing is deleted of a build the server serves, in place of another too, of one a process runs
  from, nor of one a job makes, and none of these comes to use one whose deletion has begun.
- `CopiesOnlyWhole`: a command, a person's or a cron's, runs in a copy of a build that is whole and stays so until it has
  ended, or is refused.
- `TakesOnlyWhatIsGone`: nor of one the control plane did not say is gone.
- `GoneIsDeleted`: what is gone leaves the server whole once the server does not serve it in place of another any more,
  also when the agent stopped half way.

This is what `PreviewRemoval` leaves out of the server, whose deletion is two steps there (`ServerAsks`, `ServerDeletes`).

`must-fail-as-routed` deletes the build that stands in for one not built yet, under its visitors. `must-fail-trusting` does
not look again after the answer, and deletes what a job handed over before the removal makes. `must-fail-beside-a-table`
begins while a table fetched before the removal is not written down: the server then serves what it deletes.
`must-fail-beside-a-job` lets a job begin to make a build while the rest of it is deleted. `must-fail-whole-only` never
finds what an agent that stopped half way left. `must-fail-beside-a-command` lets a command begin as its build is deleted,
and `must-fail-half` on what an agent that stopped half way left: it runs in a copy of part of the build.

Taken as given: what is gone stays so (`GoneForGood`), so the question and its answer are one step; and that commands on a
build that is gone do not follow one another for ever with no moment between two.
