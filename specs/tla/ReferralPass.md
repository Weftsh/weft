# `ReferralPass.tla`

## What it models

Whom that pass asks Stripe about next (decision 0198; `take_waiting` of `ReferralStore`, which
`bins/control-plane/src/referral_pass.rs` calls every half minute): control planes that stop and start again at any
time, each taking a few of the referrals that wait and asking about them one after another; people signing up, paying at
any time and perhaps with no event; Stripe refusing or not answering

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReferralPassMC` (709 of them: two control planes, one
referral at a time, of two) and of `ReferralPassManyMC` (7,168: one control plane, two at a time, of three), with
liveness. Three naive versions must break: the place in the round kept in memory, reading whom to take and marking them
in a second step, and the oldest made going first whenever they were taken

## What `ReferralPass` claims

- `OnceADay`: no referral is taken twice within a day, whichever control planes run and however often they start again.
- `OnlyWaiting`: one that is credited is never taken.
- `PaidIsCredited`: whoever has paid is credited in the end, with no event of Stripe's.

When a referral was last taken is on its row, and taking and marking are one statement. Those never taken go first, the
oldest made first, then the one taken longest ago. `ReferralPassMC.must-fail-memory.cfg` keeps the place in memory, as the
code did: each start begins at the oldest, and where starts come sooner than the end of the round the newest is never
asked about. `ReferralPassMC.must-fail-split.cfg` marks in a second step: two control planes take the same referral.
`ReferralPassMC.must-fail-oldest.cfg` has the oldest made go first always: with more of them than a day has room for, they
are taken again before the newest was once.

What a control plane took and did not ask about before it stopped waits a day. Taken for given: a referral taken time and
again is some time asked about, as not every pass is cut short just before it.

`ReferralStore`'s contract (`crates/testkit/src/referral_store.rs`) holds Postgres and the fake to the order, the day and
two takes at once, and `one_that_starts_again_goes_on_with_those_not_yet_asked_about` holds the loop to `memory`.
