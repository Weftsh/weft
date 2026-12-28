# `HeldRevision.tla`

## What it models

What a server serves of a routing table read while a pass over its apps is under way (issue #1815, decision 0043;
`bins/agent/src/table.rs`, `not_yet.rs`, `building.rs`): the control plane changing who may ask and which revision of an
app is served, the table read beside it all, the claim loop and the loop that keeps house making passes one at a time,
each writing the table before its own, a pass starting its apps one after another for as long as the slowest takes, and a
revision that runs ending by itself

## What was checked

**Yes**, every CI run that touches a spec: every state of `HeldRevisionMC` (20,793 of them: three revisions, three
changes of the table, one crash), with the revision the control plane names served in the end. Three other ways must
break: every read writing the table whole, nothing written while a pass is under way, and a pass that does not first
write what a read left out

## What `HeldRevision` claims

- `WhoMayAskAtOnce`: the router goes by who may ask as the last table read says it, whatever the apps are doing.
- `TakenFromNothingThatAnswers`: while a pass is under way, no read takes an app's visitors from a revision that answers
  to one that does not.
- `ServedInTheEnd`: the revision the control plane names is routed and answers, in the end.

`HeldRevisionMC.must-fail-whole.cfg` is the loop beside all else as it was first written: a rollback read while another
app was waited for was routed at once, to a revision that only the next pass would start, so visitors were held and then
refused while the revision before still answered. `HeldRevisionMC.must-fail-waits.cfg` writes nothing meanwhile, and a
member who was removed goes on being let in. `HeldRevisionMC.must-fail-forgets.cfg` leaves out what cannot be served yet
and never comes back to it.

A pass reads the table on disk after it has begun, so a read that is written between the whole write and the pass is
gone by too. That is why the two may be steps apart.

Not modelled: how a pass goes from one revision of an app to the next, which is as on any deploy; a revision that a job here is building (`specs/tla/AppsWhileBuilding.tla`); and an app
that leaves for another server, which is served here until a pass comes to it (`specs/tla/HeldClaim.tla` has the reads,
`bins/agent/src/not_yet_tests.rs` the leaving).
