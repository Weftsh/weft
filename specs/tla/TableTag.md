# `TableTag.tla`

## What it models

What the agent's claim loop goes by when it looks whether the routing table was read since it went over the apps (issue
#2373, decision 0043; `go_over_what_moved`, `fetch` and `table_for_a_turn` in `bins/agent/src/table.rs`): the control
plane's table changing, one read at a time by the claim loop or beside it, each writing the table to disk and noting its
tag in two steps, the claim loop going over the apps with what is on disk, looking once whether the tag moved, going over
them again if so, and claiming with the tag it went over them with, and the agent stopping at any step and starting again

## What was checked

**Yes**, every CI run that touches a spec: every state of `TableTagMC` (4,620 of them: three changes, two restarts), with
what the control plane routes running in the end. Two other ways must break: a look that does not take the lock a read
writes and notes under, and a read that lets go of it between the two

## What `TableTag` claims

- `NoTablePassedBy`: no look goes on to the claim past a table that is on disk and that the apps were not gone over with.
- `OnlyWhatMoved`: nor does one have the apps gone over again for nothing.
- `NotesWhatIsThere`: what is noted as gone over is what is on disk as the pass begins.
- `ClaimsWhatRuns`: a claim never carries a newer table than the one whose apps run. It may carry an older one, which
  the control plane answers at once.
- `RunsInTheEnd`: what the control plane routes runs in the end, with nothing owed by the read beside or by a hold that
  runs out.

`TableTagMC.must-fail-looks.cfg` is the look as it was: between a read's two steps it finds the new table under the old
tag, takes nothing for moved and claims. That claim is answered at once and the next turn goes over the apps, so what the
table names started one claim late. `TableTagMC.must-fail-apart.cfg` takes the lock in the look, and has the read let go of
it between the two, where a pass or a look comes in as before.
`a_table_that_is_being_written_is_gone_over_before_the_claim` (`bins/agent/src/following_tests.rs`) holds the code to it.

Not modelled: the passes of the loop that keeps house, which note no tag; what a read leaves out while a pass is under way
(`specs/tla/HeldRevision.tla`); a read that fails, which changes neither the disk nor the tag; and how a held claim hears
of a change (`specs/tla/HeldClaim.tla`).
