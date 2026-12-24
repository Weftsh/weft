# 0261: Weft adds the events it needs to its endpoint at Stripe, without a lock

Date: 2026-12-23. Status: accepted. It adds to 0087 and 0198.

## Question

Weft is to add an event it needs to its own webhook endpoint when it is missing there, as `invoice.paid` was (0198).
Stripe's update takes the endpoint's whole list of events: no call adds one, and none writes only if the list is
unchanged. A second control plane, or a person in Stripe's Dashboard, may change the list between Weft's read and its
write. What does Weft promise then?

## Decision

- **Weft reads the list, and writes back what it read and what is missing.** When nothing is missing it writes nothing.
  So a write never leaves out an event that was there when that control plane read the list.
- **It reads again at a later check**, and not only as it starts. In a deploy the older release can write back a list it
  read before the newer one added its event. The newer one's next check puts that event back.
- **There is no lock.** One in our database would keep two control planes apart, and only while a deploy changes which
  events Weft needs. It would not keep out a person in the Dashboard. It would also need a port, an adapter and a
  connection held while Stripe answers.

## What can still be lost, and why that is accepted

An event that somebody adds between a control plane's read and its write is taken off again. Nothing tells them.

- **One that Weft needs** is back after a later check. Until then Stripe does not send it, and what happened meanwhile is
  not sent afterwards. A team's plan does not hang on it: Weft also reads the plan from Stripe without an event (0087).
- **One that Weft does not need** stays off until somebody adds it again. The endpoint is at Weft's own address, and Weft
  ignores such an event, so nothing in Weft changes.

The other way round, an event that a person removes in that moment comes back. One that Weft needs comes back whenever it
is removed: whoever wants Stripe to stop sending to Weft disables the endpoint.

"No event is ever taken away" cannot be promised with Stripe's API, with or without a lock, so nothing may say it.

## How often Weft looks

As a control plane starts, and a day after each check. After one that wrote, or asked to and got no answer, it is ten
minutes: whatever crossed that write in a deploy has happened by then, and what Weft needs is back soon. After a refused
write it is a day, as only a person can change what the key may do.

The model is `specs/tla/StripeEndpoint.tla`, and `crates/application/src/stripe_endpoint.rs` is held to it.
