# `ClaimPlaces.tla`

## What it models

Agents' claims that ask the database in a share of its connections (decision 1412): `in_places`
(`crates/adapters/postgres/src/places.rs`) and `next_for` (`bins/control-plane/src/http/agent.rs`). It stands beside
`HeldClaim.tla`, whose claim never waits for a connection. A claim arrives, has its key checked, subscribes and takes
its server's spot, then looks: it reads the store, and asks more under its team's lock, which stands for whatever else a
claim waits for on its way (GitHub, a bucket). For all it asks in a row up to the lock it waits in line for a place,
which it gives back with the last answer; what it asks under the lock it asks without one. Of the claims that have asked
nothing yet one alone is in line, and the others wait at the door. A look that finds nothing new waits for a change and
looks again, but for one whose spot a newer claim took. A hold may run out at any moment, agents claim again, and the
control plane may stop, which lets every claim past the share

What else a server repeats (decision 1416) is in the same share, as `Reports`: they do what a claim does at most, and have
a door of their own (`Places::for_another_kind`), so one new report is in line beside one new claim. A report also takes
one of the loops' places (1288) where one is free, `Lent` of them. When that is so is the loops' to say, so nothing is fair
to it: a report has a place in the end without

Of the claims at the door the next is the first whose team changed while it waited there, and after one that went past
others so the first of all (decision 1532, `crates/adapters/postgres/src/door.rs`). `Quiet` are the claims of teams where
nothing changes. With `Stirs` the others' team changes without end, in ways that no agent's table shows

## What was checked

**Yes**, every CI run that touches a spec: every state of `ClaimPlacesMC` (25,026 of them: the agents of two servers)
and of `ClaimPlacesCopyMC` (35,242: an agent and a copy of it with the same server's key), each with one place and two
changes, with liveness, and no fairness for a hold running out, an agent claiming or the control plane stopping. And of
`ClaimPlacesReportMC` (2,537: a claim beside two servers' reports, with one place of the loops' and no change to hear of).
Of `ClaimPlacesNewsMC` (4,529: two servers of a team that changes without end beside one of a team where nothing does) and
`ClaimPlacesQuietMC` (3,761: one beside two such), with one place. Seven naive designs must
break: keeping the place while something else is waited for, subscribing after the look, giving a free place to whichever
claim, getting in line for a place with the lock in hand, letting reports past the doors, letting claims leave the door as
they came, and always letting one with news go first

## What `ClaimPlaces` claims

- `ShareKept`, `RunsInAPlace`, `OneHasTheLock`: until the control plane stops, no more claims ask the database than
  there are places and one that has the lock, nor more reports beside them than the loops have places.
- `WhoHasTheLockIsInNoLine`: whoever waits for the lock waits for one that asks the database, and not for everybody in
  line for a place as well. `ClaimPlacesMC.must-fail-lines.cfg` gets in line with the lock in hand, as the code first
  did.
- `OnlyWhileItRuns`: no place is held while a claim waits for a lock, for GitHub or for a change.
- `OneInLineIsNew`: what is begun waits behind one claim that is not and one report, however many there are, and a new
  claim behind one new report. `ClaimPlacesReportMC.must-fail-past.cfg` has reports get in line past any door: all that
  servers send is then before the next claim, and before the one after it again.
- `NewsGoesFirst`: at the door a claim whose team changed waits for one of a team where nothing did, never for two in a row.
  It is counted in `run`, which no rule reads. `ClaimPlacesQuietMC.must-fail-turns.cfg` has claims leave as they came, as
  they did until 1532. The one that has left the door already, and waits for a place, goes before it too.
- `EachHasItsPlace`: each claim that asks for a place has one in the end, also beside a team that changes without end:
  `ClaimPlacesNewsMC.must-fail-news.cfg` always lets one with news go first, and the quiet team's then waits for good.
  `ClaimPlacesMC.must-fail-holds.cfg` keeps the place from the first statement to the answer: the other claim then waits
  for as long as the first is held. `ClaimPlacesMC.must-fail-any.cfg` serves nobody in line: one that asks again and again
  keeps the other out for good.
- `NeverSleepsOnNews`, `EveryChangeSeen`: however long a claim waited for its place, it is woken by every change made
  after it read, since it subscribes first. `ClaimPlacesMC.must-fail-after.cfg` does so once it has looked.
- `HeldForNews`: a claim that found nothing new is held, and looks again only once something changed.
- `TheNewestHasTheSpot`, `OnlyTheNewestLooksAgain`: a newer claim of a server takes the older one's spot, and the older
  one never looks again. They subscribe in the order they came, as they stand in one line; with more than one place, two
  that came within one trip of each other may do so in either order, as they could before there was a share.
- `AllAnswered`: a control plane that stops has answered every claim in the end, those that waited for a place too.

Taken as given: what is asked is answered or fails in the end, and Tokio's semaphore serves whoever asked first. Not
modelled: a transaction, whose place is kept until the claim asks or waits for something else
(`a_transaction_keeps_its_place_until_something_else_is_asked_or_waited_for`, `places_tests.rs`), what a claim asks once
it has given the lock up, which is in line again
(`who_has_a_teams_lock_asks_without_a_place_until_the_lock_is_given_up`, there too), and other control planes, which
`HeldClaim.tla` has. `a_build_whose_token_github_does_not_give_keeps_no_other_servers_claim_waiting` and the tests
beside it (`bins/control-plane/src/http/database_trips_claim_places_tests.rs`) hold the code to it
