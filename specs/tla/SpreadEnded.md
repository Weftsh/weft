# `SpreadEnded.tla`

## What it models

A team that reads in its activity log that a deploy's memory ended a spread of its production (decisions 1028 and 0029;
`hand_memory` in `crates/ports/src/figures.rs`, both stores, `claim_for` in `crates/application/src/builds.rs`): control
planes handing out one deploy after another, each with more memory, to a spread that has room for it or not, while a
claim fails after the hand-out, a control plane stops there, and the autoscaler spreads the production again

## What was checked

**Yes**, every CI run that touches a spec: every state of `SpreadEndedMC` (238 of them: two control planes, two deploys
after the first), deadlock checking on, with liveness. Three naive versions must break: the entry written once the claim
is done, written also when the claim fails, and written at every hand-out of the deploy that ended the spread

## What `SpreadEnded` claims

- `EndedIsTold`: every spread that a deploy's memory ended is in the team's log, in the end.
- `NeverMore`: no entry tells of a spread that did not end, or tells of one twice.

What it does not claim: when a spread has no room, and what it has, which are `SpreadMemory`'s.

The store writes the entry in the step that ends the spread, both or neither, since the next hand-out finds no spread to
end. `SpreadEndedMC.must-fail-claimed.cfg` writes it once the claim is done, and one that fails before that leaves nobody
told. `SpreadEndedMC.must-fail-returned.cfg` writes it when the claim fails too: a control plane that stops in between
still loses it. `SpreadEndedMC.must-fail-asked.cfg` writes it at every hand-out of that deploy, so the claim after a
failed one tells it again. The store's contract is held to it (`weft_testkit::tells_of_spreads_contract`), and the
application's `a_claim_says_which_spreads_the_deploys_memory_changed_and_the_log_why_one_ended_also_if_it_fails_after`.
