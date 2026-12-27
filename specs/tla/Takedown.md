# `Takedown.tla`

## What it models

Taking an app down and putting it back (decision 0089; `crates/ports/src/abuse.rs`, both stores,
`crates/application/src/names.rs`): the operator taking a project down and restoring it, the reputation check on every
control plane taking down what Web Risk lists, control planes' DNS passes reading where apps run and publishing part way
through each other's, a deploy let through before the takedown going live after it, the listing coming and going, and
what the project's team was last told

## What was checked

**Yes**, every CI run that touches a spec: every state of `TakedownMC` (330 of them: two planes making passes, two
running the check), with passes fair. Three naive versions must break: a check that reads and writes in two steps, a
takedown that removes the name once while the zone ignores takedowns, and a change told to the team in a step after it

## What `Takedown` claims

- `OperatorHasTheLastWord`: the reputation check never takes down a project the operator restored; only the operator
  takes it down again.
- `LeavesDNS`: a project taken down leaves Weft's DNS, however other control planes' passes and a deploy that finishes
  interleave with the takedown.
- `ComesBack`: a project put back, with something live, has its name in DNS again.
- `SaysWho`: who took it down is known while it is down, and only then.
- `TeamIsTold`: a team whose app the check took down was told so, and one whose app was put back was told that.

The zone is worked out leaving out what is taken down, so a pass that read before the takedown may publish the name
once more and the next takes it out; the check's takedown is one write the store makes only while the project is
neither down nor restored. `TakedownMC.must-fail-stale.cfg` reads, then writes later: a restore in between is undone.
`TakedownMC.must-fail-imperative.cfg` removes the name once at the takedown while passes ignore takedowns: the next
pass publishes it again, for ever. The race the first finds is a test in the Postgres adapter
(`the_check_never_undoes_a_restore_made_while_it_runs`), which fails against a check that reads and then writes; the
contract every store passes holds the same, one step after another. `TakedownMC.must-fail-split.cfg` tells the team in
a step after the change, which a failing store loses: the next pass finds the app down already and says nothing. The
operator's own takedown is told after it, since asking again takes it down, and tells of it, again.
