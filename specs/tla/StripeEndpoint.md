# `StripeEndpoint.tla`

## What it models

The list of events that Weft's webhook endpoint at Stripe sends (decision 0261;
`crates/application/src/stripe_endpoint.rs`), which Stripe only takes whole: an older and a newer control plane that
need different events, each reading the list, writing it back with what is missing, stopping or being refused between
the two, and checking again; and a person adding and removing events meanwhile, from any list to begin with

## What was checked

**Yes**, every CI run that touches a spec: every state of `StripeEndpointMC` (3,387 of them: two control planes, three
events, two changes by a person), with liveness. Three versions must break: writing only the events needed, checking
only at the start, and the claim that no event is ever taken away

## What `StripeEndpoint` claims

- `OnlyWhatCrossed`: a write never leaves out an event that was on the endpoint when that control plane read it. Only one
  that somebody added between that read and that write can be lost.
- `AllThereInTheEnd`: once a person stops changing the list, every event that a running Weft needs is there, and stays.

Stripe takes the whole list and has no write that holds only if the list is unchanged. A control plane that finds an event
missing writes back what it read and what is missing, and looks again at a later check, with no lock (decision 0261).

`StripeEndpointMC.must-fail-replaces.cfg` writes only the events it needs: one that it read and does not need is gone.
`StripeEndpointMC.must-fail-once.cfg` checks only as each control plane starts: the older one writes back what it read
before the newer one wrote, and the event only the newer one needs stays gone. `StripeEndpointMC.must-fail-none.cfg` is
the design as it is, held to `NoneTakenAway`, that no event is ever taken away: a person adds one between a read and a
write, and it goes.

Taken as given: a control plane that keeps checking is not stopped or refused before every write. A write whose answer is
lost counts as made. Not modelled: an endpoint set to send every event (`*`), where none is missing, and one that is
disabled or deleted. The tests beside `crates/application/src/stripe_endpoint.rs` hold the check to it, with a stand-in
that changes the list between the read and the write.
