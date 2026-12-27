# `Rebuild.tla`

## What it models

A server building again a routed revision it has no build of (decisions 0036 and 0039;
`crates/application/src/rebuilds.rs`): its data folder lost and made anew, the agent saying what it lacks, two control
planes reading the clock's round and queueing a rebuild late, the queue's insert-if-absent and its one-pending rule,
attempts that fail outright or lose their lease, rounds passing; and a revision deployed from a folder, with no commit
to build from (decision 0096), whose copy comes to the team's bucket late, again or never, and which another server may
write over

## What was checked

**Yes**, every CI run that touches a spec: every state of `RebuildMC` (51,805 of them: two folders, three rounds, two
control planes, two failures) and of `RebuildFolderMC` (20,061, with no commit: two folders, two rounds, two control
planes, one failure), with liveness. Three naive designs must break: keying by folder alone, keying by round with
nothing holding a folder to one job at a time, and building the branch where the bucket has no copy

## What `Rebuild` claims

- `BuiltWhereItLanded`: a build counts only in the folder it was made in; one finished after its folder was lost
  is not there.
- `WorksOnlyForItsFolder`: the agent never builds for a folder it does not have.
- `OneAtATime`: a folder's rebuild is never queued or running twice at once, even when one control plane read
  the clock a round before another; `must-fail-twice` keys by round with no pending key, and both queue one.
- `EventuallyBuilt`: the server ends up with its build, whatever failed and however often its folder was lost;
  `must-fail-noretry` keys by folder alone, as decision 0036 first did, and a rebuild that gave up is never asked
  for again. One deployed from a folder has it once its sealed copy is in the bucket to stay, however late that is.
- `RunsWhatWasDeployed`: the server never runs what was not built from the revision; `must-fail-branch` builds the tip
  of the branch where the bucket has no copy of a folder's build.
