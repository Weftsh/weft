# `PlanStanding.tla`

## What it models

A team's plan as Stripe's webhooks report it (decision 0087): Stripe changing the subscription and sending an event for
each change, again until it is answered and now and then after, so events arrive twice, late or out of order, or never;
control planes keeping each event before they answer and handling it after, two at once and perhaps both the same one,
or looking with none, each stopping or failing part way; and a referral's reward storing the same row

## What was checked

**Yes**, every CI run that touches a spec: every state of `PlanStandingMC` (49,248 of them: two control planes, two
changes, one event lost, one stop, one reward), with liveness. Six naive versions must break: storing the event's own
copy, reading Stripe without the lock, answering before the event is kept, taking a kept event out before it is handled,
never looking without an event, and a reward without the lock

## What `PlanStanding` claims

- `NeverGoesBack`: the plan the control plane stores never goes back to a state older than one it already stored: a
  lapsed plan is never shown as on again by a late event, nor an active one as past due.
- `SaidOnce`: the activity log tells of no change twice, however often its event is delivered and whoever handles it.
- `CatchesUp`: once Stripe stops changing the subscription, the stored plan is what Stripe holds, and stays so.
- `AcceptedIsHandled`: every event Stripe had a 2xx for is handled in the end, as Stripe sends it no more.

An event is kept, and only then answered 2xx. It is a prompt only: a control plane takes it, reads the subscription from
Stripe as it is now under the team's billing lock, stores it, and only then notes the event as handled. A control plane
that stops, or that could not go on, leaves the event as it was kept. `PlanStandingMC.must-fail-payload.cfg` stores the state the event carried:
an older event delivered after a newer one overwrites it, lock or no lock. `PlanStandingMC.must-fail-unlocked.cfg`
reads from Stripe without the lock: a read made before a change is stored after the read made after it.
`PlanStandingMC.must-fail-early.cfg` answers 2xx as the delivery arrives: a control plane that stops before keeping the
event has told Stripe that it was delivered, and nobody ever handles it. `PlanStandingMC.must-fail-dropped.cfg` takes a
kept event out of the store as it begins: one that stops then loses it as well.

An event may also never arrive, so a control plane looks without one: when a person opens the plan or asks to pay for
one, when Stripe refuses the plan a quantity, and once the period stored is over. `PlanStandingMC.must-fail-lost.cfg`
waits for events alone: a plan that ended with its event lost stays on for good.

A referral's reward writes the same row (decision 0198): it reads the team's billing, has Stripe make the customer the
credit goes to, and stores the row with it, under the same lock. `PlanStandingMC.must-fail-award.cfg` does so without
it: a plan stored between the two is written over.
