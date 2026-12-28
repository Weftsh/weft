# `UnroutedMoves.tla`

## What it models

A move no agent reports on (decision 0071; `crates/application/src/unrouted_moves.rs`), beside `Moves`, which takes each
report for granted: a drain of a server that holds an app with no deployment that worked, one taken down and put back at
any point, one its team stops and starts at any point, or that a deploy starts as it goes live, one whose first build is
under way, one from a folder whose only build is on that server, with no bucket or with one that comes to hold the build
later or never, one deployed again while nothing moves it, or one that never starts on the target

## What was checked

**Yes**, every CI run that touches a spec: every state of `UnroutedMovesMC` (2,358 of them: one app, taken down, put
back, stopped, started or deployed again at most twice), with every move ending and the drain with it. Eight naive
versions must break: booking a move without asking whether the app has its only build here, booking one as soon as the
team has a bucket, carrying one on what the look at every move remembered, waiting for the agents alone, waiting for
them where the team stopped the app, waiting for a start that never comes, carrying an app whose first build is under
way, and carrying one whose only build stays behind

## What `UnroutedMoves` claims

- `MoveEnds`: a move that is booked ends, whatever the agents never say, so neither server waits on it for good.
  `UnroutedMovesMC.must-fail-silent.cfg` puts no limit on how long the target may take to run the app.
- `DrainEmpties`: a drain empties its server, unless what is left there can run nowhere else.
  `UnroutedMovesMC.must-fail-unseen.cfg` leaves every step to the agents' reports: the drain stops at an app no routing
  table names. `UnroutedMovesMC.must-fail-stopped.cfg` does so for an app its team stopped alone: the drain stops there.
- `DrainEnds`: a drain that cannot empty its server ends with the server taking apps again, unless the team has a
  bucket: then it waits for the bucket to hold what is left there, and goes on once it does (`DrainEmpties`).
- `BooksWhatCanGo`: no move is booked for an app whose only build is on the server it would leave.
  `UnroutedMovesMC.must-fail-unasked.cfg` books by room alone, and `UnroutedMovesMC.must-fail-connected.cfg` as soon as
  the team has a bucket, which does not hold a build made before it was connected until an agent has sent it. A test in
  `crates/application/src/only_builds_tests.rs` holds every booking to it.
- `CarriesOnlyTheUnrouted`: the loop takes no move to its end while a table names its app, though it looks at every move
  at once and takes each one's turn later. `UnroutedMovesMC.must-fail-again.cfg` acts on what the look remembered: an
  app put back or started since is taken from under the agents. Tests in
  `crates/application/src/unrouted_moves_tests.rs` and `unrouted_moves_stopped_tests.rs` hold the loop to it.
- `KeepsItsOnlyBuild`: an app whose only build is on the server it leaves stays there.
  `UnroutedMovesMC.must-fail-only.cfg` never looks, and `UnroutedMovesMC.must-fail-building.cfg` moves an app while its
  first build is under way.
