# `ClaimPlaces.tla`

## What it models

Agents' claims that ask the database in a share of its connections (decision 1412): `in_places`
(`crates/adapters/postgres/src/places.rs`) and `next_for` (`bins/control-plane/src/http/agent.rs`). It stands beside
`HeldClaim.tla`, whose claim never waits for a connection. A claim arrives, has its key checked, subscribes and takes
its server's spot, then looks: it reads the store, and asks more under its team's lock, which stands for whatever else
a claim waits for on its way (GitHub, a bucket). For all it asks in a row, up to the lock and under it, it waits in
line for a place, which it gives back with the last answer; of the claims that have asked nothing yet one alone is in
line, and the others wait at the door. A look that finds nothing new waits for a change and looks again, but for one
whose spot a newer claim took. A hold may run out at any moment, agents claim again, and the control plane may stop,
which lets every claim past the share

## What was checked

**Yes**, every CI run that touches a spec: every state of `ClaimPlacesMC` (32,160 of them: the agents of two servers) and of
`ClaimPlacesCopyMC` (43,424: an agent and a copy of it with the same server's key), each with one place and two changes,
with liveness, and no fairness for a hold running out, an agent claiming or the control plane stopping. Three naive designs
must break: keeping the place while something else is waited for, subscribing after the look, and giving a free place to
whichever claim

## What `ClaimPlaces` claims

- `ShareKept`, `RunsInAPlace`: no more claims ask the database than there are places, until the control plane stops.
- `OnlyWhileItRuns`: no place is held while a claim waits for a lock, for GitHub or for a change.
- `OneInLineIsNew`: what is begun waits behind one claim that is not, however many there are.
- `EachHasItsPlace`: each claim that asks for a place has one in the end. `ClaimPlacesMC.must-fail-holds.cfg` keeps the
  place from the first statement to the answer: whoever has the lock then waits for the place of one that waits for the
  lock. `ClaimPlacesMC.must-fail-any.cfg` serves nobody in line: one that asks again and again keeps the other out for good.
- `NeverSleepsOnNews`, `EveryChangeSeen`: however long a claim waited for its place, it is woken by every change made after
  it read, since it subscribes first. `ClaimPlacesMC.must-fail-after.cfg` does so once it has looked.
- `HeldForNews`: a claim that found nothing new is held, and looks again only once something changed.
- `TheNewestHasTheSpot`, `OnlyTheNewestLooksAgain`: a newer claim of a server takes the older one's spot, and the older one
  never looks again. They subscribe in the order they came, as they stand in one line; with more than one place, two that
  came within one trip of each other may do so in either order, as they could before there was a share.
- `AllAnswered`: a control plane that stops has answered every claim in the end, those that waited for a place too.

Taken as given: what is asked is answered or fails in the end, and Tokio's semaphore serves whoever asked first. Not
modelled: a transaction, whose place is kept until the claim asks or waits for something else
(`a_transaction_keeps_its_place_until_something_else_is_asked_or_waited_for`, `places_tests.rs`), and other control planes, which
`HeldClaim.tla` has. `a_build_whose_token_github_does_not_give_keeps_no_other_servers_claim_waiting` and the tests beside it
(`bins/control-plane/src/http/database_trips_claim_places_tests.rs`) hold the code to it
