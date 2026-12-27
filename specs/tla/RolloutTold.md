# `RolloutTold.tla`

## What it models

A team told once that a release broke the apps of a server of its (decision 0069; `TellsOfRollout` in
`crates/ports/src/tells.rs`, both stores, `crates/application/src/agent_updates.rs`): control planes hearing the server
say so again and again, each working from what it last read of the rollout, while other claims save the record, the
server's hour ends, another release is named, a write fails or a control plane stops between any two steps

## What was checked

**Yes**, every CI run that touches a spec: every state of `RolloutToldMC` (29,553 of them: two control planes, two
rollouts one after another), deadlock checking on. Two naive versions must break: the rollout saved first and the word
written after it, and the word written whether or not the save took

## What `RolloutTold` claims

- `NeverTwice`: a team is never told twice of one server in one rollout. A release named again after another is a
  rollout of its own.
- `NeverUntrue`: it is never told of a server that the rollout does not hold as unhealthy for its apps.
- `HeldIsTold`: a server the rollout holds as unhealthy for its apps has been told of, in the end.
- `SaidIsHeard`: a server that keeps saying so within its hour does not stay healthy there for ever.

What it does not claim: when a server counts as unhealthy, and who goes back, which are `AgentUpdate`'s.

The store saves the rollout at the revision it was read at and writes the word in the same step, both or neither.
`RolloutToldMC.must-fail-split.cfg` saves first: a control plane that stops before the word leaves a server every later
claim finds unhealthy already, and nobody told (`changes_nothing_when_the_word_cannot_be_written` in the store's
contract). `RolloutToldMC.must-fail-blind.cfg` writes the word whether or not the save took: two control planes that read
the same rollout both tell (`of_two_saves_from_the_same_read_one_alone_tells` there, and the application's
`control_planes_that_hear_of_broken_apps_at_once_tell_the_team_once`).
