# `Allowance.tla`

## What it models

How many projects, or servers, a team adds in a day on a hosted control plane (decision 0088;
`crates/ports/src/allowance.rs`, both stores): control planes taking a slot in the team's allowance and then adding the
thing, giving the slot back when it is refused after all, or stopping between the two; things removed; time passing

## What was checked

**Yes**, every CI run that touches a spec: every state of `AllowanceMC` (32,325 of them: two planes, three things, two a
window of two ticks, the clock to four). Two naive versions must break: a count and a write in two steps, and a count of
what is there now

## What `Allowance` claims

- `NeverPastAllowance`: no team adds more than its allowance in any window, however control planes interleave,
  however it removes what it added, and whether a plane gives a slot back or stops holding one.
- `MadeUnderASlot`: nothing is added without a slot taken for it.

The store counts the slots taken in the window and writes one more as one step under one lock (Postgres's advisory
lock for the team and the kind, the fake's mutex), and a slot stays taken when what it added is removed.
`AllowanceMC.must-fail-unlocked.cfg` counts and writes in two steps: two planes both see room for one.
`AllowanceMC.must-fail-existing.cfg` counts what is there now: removing a thing frees its slot, and the team adds
again. The race the first must-fail finds is a test in the Postgres adapter, which fails with the lock taken out.
