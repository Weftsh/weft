# `HeldClaim.tla`

## What it models

The agent's held claim (decision 0043): control planes sharing one store, each holding the claims that reached it and
hearing of another's changes through the store later (Postgres `NOTIFY`); writes on any of them, each a change in the
store and an announcement owed; the change heard where it was made, and the other control planes told of it beside the
request's answer; a claim that records its control plane's counter, reads the store, and waits for the
counter to move or its hold to run out; an agent that claims again without reading its table after a hold that ran out;
an answer at once from a control plane that compared nothing; a job in its answer, which the agent works on for as
long as it takes, reading its routing table meanwhile; and the agent going over its apps between an answer and its next
claim, for as long as the slowest of them takes to start, to listen or to stop, reading its routing table meanwhile too

## What was checked

**Yes**, every CI run that touches a spec: every state of `HeldClaimMC` (10,466 of them: two control planes, two writes),
with liveness and no fairness for the hold running out, for a job ending or for the agent being done with its apps. Seven
naive designs must break: reading the store before subscribing, announcing to one's own control plane only, announcing
before writing, stopping with changes the others were not told of, reading no table while a job runs, reading none while
the agent goes over its apps, and claiming again without a read after any answer. `the_table_is_read_after_every_other_answer`
(`bins/agent/src/table_tests.rs`) holds the agent to the last. The tests of `bins/agent/src/following_tests.rs` hold it to
the one before, with an app that does not listen: `a_change_reaches_the_router_and_runs_while_an_app_started_by_the_claim_loop_does_not_listen`
and `a_change_reaches_the_router_while_an_app_started_by_the_house_keeping_does_not_listen`

The model has one `seen`, the table on disk, and has a claim carry it. The agent's claim carries the table it last went over
the apps with, which may be older: such a claim is answered `changed` at once, and until it is answered the agent does not
count it as held (`Seen::held`, `two_seconds_with_no_claim_held_are_the_longest_without_a_read`)

## What `HeldClaim` claims

- `NeverSleepsOnNews`: a held claim never waits while a change it has not read is in the store with nothing on its
  way to wake it. A write made after the claim's read always has an announcement owed, untold or in flight to the control
  plane holding it. Four designs break it: `HeldClaimMC.must-fail-unordered.cfg` reads the store before recording
  the counter (a write between the two is announced to nobody waiting, which is also what an agent that read its
  routing table and then claimed would do, so the claim carries the table's ETag and the control plane compares it
  after subscribing); `HeldClaimMC.must-fail-local.cfg` tells only its own control plane (a claim held by another
  sleeps through the write); `HeldClaimMC.must-fail-early.cfg` announces before the write lands (the woken claim
  reads nothing new and waits again); `HeldClaimMC.must-fail-leaves.cfg` stops before it has told the others (a claim
  held by another sleeps through its last changes), so a control plane that stops waits for `Changes::all_told`
  (`bins/control-plane/src/changes_tests.rs`). One that is killed tells nobody, and those claims wait for their hold to
  run out.
- `EveryChangeSeen`: every write reaches the agent, with no fairness given to the hold running out. The timeout is
  there for a lost connection or a notification Postgres dropped while it reconnected, and nothing relies on it. Nor
  is any given to a job ending: `HeldClaimMC.must-fail-busy.cfg` reads no routing table while a job runs, so a member
  removed during a long build could still open previews until it ended. Nor to the agent being done with its apps
  (`GoneOver`): `HeldClaimMC.must-fail-waits.cfg` reads none during that step, so a change waits for the slowest app to
  listen; `SyncWhileGoingOver` is the read beside it. An agent may claim again without reading its
  table after a hold that ran out, since the next claim's look compares it; `HeldClaimMC.must-fail-trusts-any.cfg` does so
  after any answer, and one told that its table changed is told so again and again and never reads it.
