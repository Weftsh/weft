# `Snapshots.tla`

## What it models

A frozen app's snapshot on its server's disk, as the agent takes and restores it with CRIU (decision 0052;
`bins/agent/src/freezing.rs`, `snapshots.rs`): freezing checkpoints the app's process and then records the image as
whole, waking restores it or starts the app afresh, the reconcile loop stopping a frozen app's process and clearing what
nothing will restore, the app's memory moving on as it serves and the process exiting, a checkpoint or restore that
fails, and the agent crashing between any two of its steps (in a checkpoint, leaving it half written) while the
container outlives it

## What was checked

**Yes**, every CI run that touches a spec: every state of `SnapshotsMC` (987 of them: the app serving twice between
stops, the agent crashing twice), with every wake ending. Two naive orders must break: recording the snapshot before the
checkpoint is whole, and forgetting it only after restoring it

## What `Snapshots` claims

- `RestoresOnlyTheLatest`: a restore brings back the memory the app had when it last went down, never older. A
  wake removes the snapshot's record before it restores the image, so no snapshot is restored twice;
  `SnapshotsMC.must-fail.cfg` removes it after, and a crash between leaves a record of memory the app has since run
  on from, which comes back once the app is stopped and woken again.
- `RestoresOnlyWholeImages`: a restore is made only from an image its checkpoint finished. The record is written
  after the checkpoint; `-early` writes it before, and a crash in the middle of the checkpoint leaves a record of a
  half-written image.
- `WakesEnd`: a wake that has begun ends, with the app running and frozen.json cleared, whether it restored the
  snapshot or started the app afresh.
