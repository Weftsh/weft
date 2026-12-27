# `FreeGate.tla`

## What it models

A team with no card has one app live at a time (decision 0087; `crates/application/src/free_gate.rs`): deploys asked for
together before any is live, taken, built and ended by its servers at once, their project deleted, the plan started and
lapsed and the control plane stopped between any two steps

## What was checked

**Yes**, every CI run that touches a spec: every state of `FreeGateMC` (33,019 of them: three apps, one of them deployed
twice), with liveness. Three naive versions must break: judging a deploy only as it is asked for, not judging it as it
ends, and judging it then with no turn

## What `FreeGate` claims

- `OneFreeApp`: however deploys are asked for, built and deleted, one app at a time is live that went live with no plan
  on.
- `HeldForAnother`: a deploy is held back only while another app is live, never for its own, so the place comes back as
  soon as the app that held it is deleted.
- `StaysLive`: nothing live is taken down by a plan that lapsed or by another app going live; only its deletion does.
  A preview that is removed (decision 0258) is the same to it as a project that is deleted: its place comes back, and
  deployed again it is asked for anew.
- `Ends`: every deploy accepted comes to an end the team is told of; none waits for a card unseen.

A deploy is judged as it is asked for, again as a server takes it, and again as it ends built, in its team's turn, which
it holds until it is live. `FreeGateMC.must-fail.cfg` judges it only as it is asked for, by what is live then.
`FreeGateMC.must-fail-taken.cfg` does not judge it as it ends. `FreeGateMC.must-fail-unlocked.cfg` does, with no turn.
