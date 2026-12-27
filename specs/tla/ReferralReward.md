# `ReferralReward.tla`

## What it models

The credit a referrer gets once the team they referred has paid (decision 0198; `ReferralRewards` follows it, and
`referral_pass.rs` of the control plane runs the pass): a control plane handling Stripe's event, which may never arrive,
and a pass that looks without one, each writing on the referral which customer the credit is for, looking whether that
customer has it, sending it and marking the referral, and stopping at any step, so that what it sent lands after it is
gone; Stripe forgetting an idempotency key, the referrer getting another customer, and a customer deleted at Stripe

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReferralRewardMC` (18,948 of them: one control plane with the
event, one pass, three customers, and one each of stops, changes of customer and deletions), with liveness. Five naive
versions must break: trusting the key and never looking, crediting whoever the referrer's customer is now, not writing
the customer that takes a deleted one's place, a try that may take longer than Stripe keeps a key, and nobody looking
without an event

## What `ReferralReward` claims

- `OneCredit`: a referral never has two credits on customers that Stripe still has. A credit on a deleted customer went
  with it, and is made again on the one that takes its place.
- `MarkedIsCredited`: a referral marked as credited had its credit made.
- `CreditedInTheEnd`: the referral is marked as credited in the end, also when Stripe's event never arrives.

A try writes on the referral which customer the credit is for, unless one is written already, looks whether that
customer has the credit, sends it if not, and marks the referral. `ReferralRewardMC.must-fail-key.cfg` does not look:
Stripe forgets a key after a day, and a try after that credits again what an earlier one credited and did not mark.
`ReferralRewardMC.must-fail-now.cfg` credits the customer the referrer has now: once they have another one, the look is
at a customer without the credit. `ReferralRewardMC.must-fail-unwritten.cfg` credits another customer in place of a
deleted one and does not write which: after the referrer's customer changes once more, the next try credits a third.

Between a try's look and the landing of what it sent, only the key stops a second credit, so none may be forgotten in
that time (`Bounded`): each try has minutes, and what a stopped one sent is taken to land, or not, well within the day.
`ReferralRewardMC.must-fail-slow.cfg` lets a try take longer. `ReferralRewardMC.must-fail-lost.cfg` has no pass: an
event that never arrives leaves the referrer without the credit for good.

No lock is in the model, as none would help: a try that stops lets go of it while what it sent is still on its way.

`crates/application/src/referrals_once_tests.rs` holds the code to `key`, `now` and `unwritten`, and runs two tries at
once in every order of their steps.
