# `GoneProject.tla`

## What it models

What is written for a project as it is deleted (decision 0193; `crates/adapters/postgres/src/project_deletion.rs`,
`pool.rs`, `moves_booking.rs`, `spreads.rs`): the deletion's one transaction, statement by statement, beside requests
that read the project before it went and place its app, book its move, spread it or switch its move, each in a
transaction of its own under the pool's lock, any of which may stop part way

## What was checked

**Yes**, every CI run that touches a spec: every state of `GoneProjectMC` (42,598 of them: two claims, a booking and a
switch, each made twice) and of `GoneProjectSpreadMC` (5,690: a claim, a booking and a spread), with every request and
the deletion ending. Three naive versions must break: a write that asks nothing, one that asks whether the project was
deleted without holding its row, and one that holds the row and asks in the same statement

## What `GoneProject` claims

- `NothingOfTheGone`: once a project's deletion has committed, no placement, move or spread is there for it, at any moment
  after, whichever request read the project before it went.
- `OnePlacement`: an app has one placement, as before.
- `PlacedUnlessGone`: a project that is not deleted is placed: nothing else is refused.
- `DeletionEnds`, `RequestsEnd`: neither waits for the other for good, a move that switches included, which changes the
  placement's row under the pool's lock.

A write holds the project's row, shared, until it commits; the deletion takes the row for itself first, so one is wholly
before the other. Finding no row, the write asks in a second statement whether the project was deleted.
`GoneProjectMC.must-fail.cfg` asks nothing: a claim places a project deleted since it read it, as the walk of `main` met.
`GoneProjectMC.must-fail-unheld.cfg` asks and holds nothing: a deletion that has not committed is not seen.
`GoneProjectMC.must-fail-one-statement.cfg` holds the row and asks in one statement: it waits for the deletion, and
answers from what there was before it.

Taken as given: a statement of Postgres sees what had committed when it began (read committed). Left out: which server and
its room, and the pass that clears what was left behind, which only hid this.
