# `HeldClaim.tla`

## What it models

The agent's held claim (decision 0043): control planes sharing one store, each holding the claims that reached it and
hearing of another's changes through the store later (Postgres `NOTIFY`); writes on any of them, each a change in the
store and an announcement owed; a claim that records its control plane's counter, reads the store, and waits for the
counter to move or its hold to run out; an agent that claims again without reading its table after a hold that ran out;
an answer at once from a control plane that compared nothing; and a job in its answer, which the agent works on for as
long as it takes, reading its routing table meanwhile

## What was checked

**Yes**, every CI run that touches a spec: every state of `HeldClaimMC` (4,552 of them: two control planes, two writes),
with liveness and no fairness for the hold running out or for a job ending. Five naive designs must break: reading the
store before subscribing, announcing to one's own control plane only, announcing before writing, reading no table while
a job runs, and claiming again without a read after any answer. `the_table_is_read_after_every_other_answer`
(`bins/agent/src/table_tests.rs`) holds the agent to the last

## What `HeldClaim` claims

- `NeverSleepsOnNews`: a held claim never waits while a change it has not read is in the store with nothing on its
  way to wake it. A write made after the claim's read always has an announcement owed or in flight to the control
  plane holding it. Three orders break it: `HeldClaimMC.must-fail-unordered.cfg` reads the store before recording
  the counter (a write between the two is announced to nobody waiting, which is also what an agent that read its
  routing table and then claimed would do, so the claim carries the table's ETag and the control plane compares it
  after subscribing); `HeldClaimMC.must-fail-local.cfg` tells only its own control plane (a claim held by another
  sleeps through the write); `HeldClaimMC.must-fail-early.cfg` announces before the write lands (the woken claim
  reads nothing new and waits again).
- `EveryChangeSeen`: every write reaches the agent, with no fairness given to the hold running out. The timeout is
  there for a lost connection or a notification Postgres dropped while it reconnected, and nothing relies on it. Nor
  is any given to a job ending: `HeldClaimMC.must-fail-busy.cfg` reads no routing table while a job runs, so a member
  removed during a long build could still open previews until it ended. An agent may claim again without reading its
  table after a hold that ran out, since the next claim's look compares it; `HeldClaimMC.must-fail-trusts-any.cfg` does so
  after any answer, and one told that its table changed is told so again and again and never reads it.
