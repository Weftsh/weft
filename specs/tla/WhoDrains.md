# `WhoDrains.tla`

## What it models

Whose drain of a server it is (decision 1459; `stand` in `crates/adapters/postgres/src/stand.rs`, `drain_for`, `next`,
`cancel` and `cause_of` in `crates/application/src/moving_drain.rs` and `moving.rs`), beside `Moves`, which has one kind of drain: a person
and the autoscaler each looking and then draining, a person taking over or stopping one, and turns of the loop that read
whose drain it is and then book or stop, while apps leave for more memory or to relieve the server, and moves are cancelled

## What was checked

**Yes**, every CI run that touches a spec: every state of `WhoDrainsMC` (2,970 of them: two control planes, one server,
an app that a domain pins and one that none does), with a person's drain ending once no app leaves for memory. Eight naive
versions must break: guessing whose drain it is from the last move, looking for a move for memory before the drain
begins, taking the drain back after, a person's drain of a draining server that writes nothing, a turn or a
cancelled move of the autoscaler's that stops whatever drain there is, a person's drain that goes on though the one it
would take over has stopped, and a turn that books whoever drains the server by then

## What `WhoDrains` claims

- `SaysWhose`: the server's row says whose drain it is, a person's or the autoscaler's. The contract cases in
  `crates/testkit/src/move_store_who_drains.rs` hold Postgres and the fake to it.
- `NeverAnothers`: no drain goes on as another's, and nothing of the autoscaler's ends a person's.
  `WhoDrainsMC.must-fail-guesses.cfg` asks the newest move off the server, which may be a relief of long ago;
  `WhoDrainsMC.must-fail-unsaid.cfg` writes nothing when a person drains a server that drains already;
  `WhoDrainsMC.must-fail-stops-any.cfg` and `WhoDrainsMC.must-fail-cancels-any.cfg` stop the drain without asking whose
  it is by then; and `WhoDrainsMC.must-fail-takes-back.cfg` undoes a drain that began beside a move for memory, which
  may be a person's by then. Tests in `crates/application/src/moving_for_memory_tests.rs` hold the code to each.
- `NoneAdrift`: what was read of a drain is no promise. `WhoDrainsMC.must-fail-takes-on-trust.cfg` tells a person that the
  server drains when the autoscaler gave the drain they saw up before they took it over: `drain_for` looks again.
  `WhoDrainsMC.must-fail-books-on-trust.cfg` books a move for a drain that was stopped or taken over since the turn read
  it: `MoveStore::book_drain` judges that in the step that books. Tests there and contract cases hold both.
- `BeginsNoneBeside`: the autoscaler begins no drain while an app leaves the server for memory.
  `WhoDrainsMC.must-fail-looks-first.cfg` looks before it stands the server draining, and a move is booked in between.
- `DrainEnds`: a person's drain empties the server or is stopped, once no app leaves it for memory any more. How often a
  deploy may book such a move and have it cancelled is not bounded here.
