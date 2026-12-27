# `WebhookLease.tla`

## What it models

One webhook's delivery sent by control planes that each claim it under a lease (decisions 0209 and 1288; `claim`,
`read`, `post` and `keep` in `crates/application/src/webhooks_deliver.rs`, `deliver` in
`bins/control-plane/src/hooks.rs`, `claim` and `end` of both stores): each waiting for a place at the database before it
reads the webhook, and again before it keeps how the POST ended, either wait longer than the lease; endpoints that take
it, refuse it or never answer; and control planes that stop at any step

## What was checked

**Yes**, every CI run that touches a spec: every state of `WebhookLeaseMC` (1,934 of them: two control planes, a lease
twice as long as a POST may take, three troubles), with liveness, deadlock checking on. Four naive versions must break:
POSTing however little of the lease is left, POSTing with exactly a POST's time left, a store that takes an end from
whoever brings it, and one that never hands out a claim whose lease ran out

## What `WebhookLease` claims

- `OnePostAtOnce`: no two control planes POST one delivery at the same time.
- `OnlyTheHolderKeeps`: how a POST ended is kept only by whoever holds the claim.
- `EveryDeliveryEnds`: a delivery whose endpoint takes it in the end is kept as sent, whatever stopped or waited before.

The wait for a place has no limit, so the lease may run out in it. `WebhookLeaseMC.must-fail-late.cfg` POSTs all the same,
beside whoever claimed the delivery since. `WebhookLeaseMC.must-fail-to-the-last.cfg` POSTs with exactly a POST's time left:
the lease and the POST end together, and another POST can begin in that moment. `WebhookLeaseMC.must-fail-anyones.cfg` keeps
an end whoever brings it, and one that came late undoes the end of a newer claim. `WebhookLeaseMC.must-fail-once.cfg` hands
nobody a claim whose lease ran out, and what a stopped control plane had is never sent.

Not claimed: that an endpoint gets a delivery once. A control plane that stops after the POST, or waits out its lease before
the end is kept, leaves it to be sent again under the same `webhook-id`. Not modelled: clocks that differ between control
planes, a process that stands still between its look at the clock and the POST, the time between two tries, the day after
which a delivery is given up, and a webhook removed or turned off.
