# 0087: Hosted billing: $5 a month with two servers, $3 for each after, prorated by Stripe

Date: 2026-12-06. Status: accepted.

## Question

The PRD: "Hosted control plane: $5/month including 2 servers, then $3/month per additional server", "Hosted:
subscription by connected server count through BillingProvider (Stripe first); no usage metering", "Card required
for the hosted plan", and on weft.sh, "No card until your first app is live" beside every call to action. It leaves
open "Do autoscaled servers bill at $3 each, prorated hourly, or inside a flat plan?", and puts billing, with managed
DNS, abuse controls and the update channel, in "ee/ crates ... wired in at the composition root", where "ee/ carries
a separate license". Self-host is free. How does a hosted team pay, what does it pay for, and what stops when it
does not?

## Decision

- **Off unless the operator turns it on.** Billing is on when the control plane is given `WEFT_STRIPE_SECRET_KEY`,
  `WEFT_STRIPE_WEBHOOK_SECRET` and `WEFT_STRIPE_PRICE`, all three or none (it refuses to start with some).
  `WEFT_STRIPE_API` points it at another Stripe-shaped API, the stand-in in `tools/e2e/stripe.mjs`; it defaults to
  `https://api.stripe.com`. A self-hosted control plane is given none, and then nothing is ever charged, asked for
  or refused for billing, and `weft billing` says so.
- **In the public crates, under FSL, until ee/ has its license.** The maintainer chose this on 6 December 2026: ee/
  needs a license of its own, and the license service the PRD names (license.weft.sh) does not exist yet. Managed
  DNS (decision 0050) and the update channel (decision 0069) were built the same way, in public crates and turned on
  by the operator's settings. Billing is a port (`BillingProvider`), a Stripe adapter crate, use cases and
  operations like any other feature; moving them to ee/ once it has its license moves crates and changes no port.
  This differs from the PRD's "Same codebase; hosted adds ee/ crates", and is recorded here for that reason.
- **One price, by connected servers.** The operator makes one monthly price in Stripe with graduated tiers: the first
  two units for a flat $5.00, each unit after for $3.00 (`tiers_mode=graduated`; `tiers[0]`: `up_to=2`,
  `flat_amount=500`, `unit_amount=0`; `tiers[1]`: `up_to=inf`, `unit_amount=300`), and names it in
  `WEFT_STRIPE_PRICE`. As it starts, the control plane reads the price and refuses to start if its tiers are not
  that plan, so what the dashboard shows is what Stripe charges (if Stripe cannot be reached it starts, and checks
  again before its first checkout). A team's subscription has one item of that price, and its quantity is the
  team's connected servers, at least one: the servers whose agents have called in and that have not been removed,
  wherever they came from (SSH, the install script, `weft servers create`, the autoscaler). An offline or draining
  server still counts: it is still the team's. A machine still booting does not, until it calls in.
- **Prorated, never metered.** The open question, answered by the maintainer on 6 December 2026: when the count
  changes the control plane sets the quantity and Stripe prorates the change to the second
  (`proration_behavior=create_prorations`), charged on the next invoice. An autoscaled server that runs for six
  hours costs about 2.5 cents ($3 × 6 / 730). No usage records, nothing per hour, nothing per app.
- **The quantity follows the count every half minute.** With the control plane's other passes, for each team whose
  plan is on and whose stored quantity is not its count, under the team's billing lock, it reads the count, sets the
  item's quantity in Stripe to it, and stores what Stripe answered. The quantity is an absolute number read under
  the lock, so two control planes never undo each other, and a set that was lost or failed is made again on the
  next pass.
- **No card until the first app is live.** A team with no plan may connect its two included servers and deploy until
  one of its deployments is live (built and served, production or a preview). From then on a new build (a deploy, a
  push from GitHub, a redeploy from the dashboard) needs the plan: it is refused with `402` and
  `billing_required` (the CLI exits with 8, a new code: needs a plan), saying "Your first app is live. Add a card to keep deploying: $5 a month with 2 servers
  (weft billing checkout)"; a dry run says the same. A push builds nothing, and its answer and the team's activity
  log say why. A third server (connected over SSH, whose install script is then for it, `weft servers create`) is
  refused the same way at any time, and the autoscaler holds back from adding one, saying so once in the activity
  log. Nothing a team already has stops: apps keep serving, previews keep their links, a rollback or a
  promote of a build that exists still works, servers can be drained and removed. This is the PRD's "card
  required", and its first abuse control: no unpaid team builds more than one live app or holds more than two
  servers.
- **What Stripe's standing means.** `active` and `trialing`: the plan is on. `past_due`: still on; the team is told
  its card was declined and that Stripe is trying again (how long is the operator's Stripe setting). `unpaid`,
  `canceled`, `incomplete_expired` and `paused`: lapsed, which refuses new builds and servers as no plan does after
  the first app is live, and nothing else. `incomplete`: not on yet. A plan set to cancel at the period's end is on
  until then, and `weft billing` says when it ends.
- **The standing comes from Stripe, never from a webhook's body.** Stripe sends `checkout.session.completed` and
  `customer.subscription.created`, `.updated` and `.deleted` to `POST /v1/webhooks/stripe`, a webhook route like
  GitHub's (and `invoice.paid`, for whoever referred the team: decision 0198). The control plane checks the `Stripe-Signature` header (HMAC-SHA256 of `<t>.<body>` with the webhook
  secret, compared in constant time, `t` within five minutes, any of its `v1` signatures may match) and refuses a
  bad one with `400`. Then it takes the event as a prompt only: under the team's billing lock (a Postgres advisory
  lock on the team) it reads the subscription from Stripe as it is now and stores that. The `200` came once that was
  stored; since 23 December 2026 it comes once the event is (the last section below). Stripe delivers each event at least once and in no set order, so storing the event's own copy would let a
  late `past_due` overwrite the `active` that followed it; reading without the lock lets an older read be stored
  after a newer one; and answering before storing loses a change when the control plane stops between the two
  (`specs/tla/PlanStanding.tla`, which checks all three). The team is read from Stripe too: a checkout session's
  `client_reference_id`, and the `weft_team` metadata the subscription was made with. An event about a subscription
  this control plane did not make is answered `200` and ignored.
- **One subscription per team: checkout under the lock.** `weft billing checkout` (`billing.checkout`, the MCP tool
  `start_checkout`, the dashboard's Plan tab) answers a Stripe Checkout link. Under the team's billing lock: a plan
  that is on is refused (`409`, "Already on a plan: weft billing portal"); a session the team was given before that is
  still open is given again; one that was completed has its subscription read and stored, and the answer is that the
  plan is on; otherwise (a plan lapsed `unpaid` or `paused`, which paying would bring back, is cancelled first) a new
  session is made (subscription mode, the price at the team's count, `client_reference_id` the team, `weft_team`
  metadata on the subscription, the team's Stripe customer when an earlier plan made one, and the dashboard's Plan tab
  to come back to, told when the person paid) and kept. Two tabs, two people or two control planes therefore never
  make two subscriptions for one team (`specs/tla/Checkout.tla`). A Checkout Session is completed once at most, which
  Stripe holds.
- **Cards, invoices and cancelling are Stripe's.** `weft billing portal` (`billing.portal`, `open_billing_portal`)
  answers a link to Stripe's customer portal for the team's customer, where a person changes the card, reads
  invoices and cancels; refused (`409`, "No plan yet: weft billing checkout") before a team has one. Weft keeps no
  card, address or invoice: its store holds the team's customer and subscription ids, the standing, the quantity,
  the period's end, and the checkout session it gave last.
- **A person's, never an agent's.** `weft billing` (`billing.show`, `show_billing`) says whether the control plane
  bills, the standing, the servers counted, what a month costs at that count, when the period ends, and whether the
  team may deploy now and why not. All three operations are `Guard::Team`: a person's session or personal token, or
  the operator's; an agent token is refused (decision 0030's billing class: none of its classes reaches billing).
  Each standing a plan moves to is in the activity log, by Stripe, and is an analytics event (`plan_started`,
  `plan_lapsed`).
- **The dashboard's Plan tab.** On a control plane that bills, `auth.whoami` says so (`bills`), and the Team page has
  a Plan tab: the line `weft billing` prints, the servers counted and when the plan renews or ends, and one button to
  Stripe: "Add a card" (Checkout) while the plan is off, "Manage at Stripe" (the portal) while it is on. A control
  plane that does not bill has no tab. Stripe sends a person who paid back to the tab with `paid`, and the tab then
  asks for a checkout once: the session, paid before its event arrived, is read from Stripe under the team's lock as
  the webhook's prompt would be, so the plan reads as on at once rather than when Stripe's event comes. A deploy or a
  server refused for the plan says so where it was asked for, with a link to the tab in place of the CLI's
  `(weft billing checkout)`.

## Why

- Reading the subscription afresh under a lock makes every delivery, repeated or late or out of order, store what is
  true now, without keeping an event log or comparing timestamps Stripe does not order. One read per event is far
  inside Stripe's rate limits.
- One graduated price makes the plan one subscription item with one number to keep right. Two items (a base and
  extra servers) would need a quantity of zero, which Checkout does not take.
- Gating only what is new (builds, servers) keeps the PRD's promise that apps keep serving whatever happens to the
  control plane: a lapsed card is the control plane saying no to more work, never turning a customer's site off.
- "No card until your first app is live" is the funnel the site sells: sign in, connect, deploy, see it live, then
  pay. Counting any live deployment, a preview too, stops a team from building forever on previews alone.

## Consequences

- `crates/domain` gains the plan (included servers, base and per-server prices, the month's cost at a count), the
  standing and its mapping from Stripe's statuses, and the rule for when a team may build or add a server.
- `crates/ports` gains `BillingProvider` (read a price, make and read a checkout session, read a subscription, set
  its quantity, make a portal session) with a fake and a contract suite in `crates/testkit`, and `BillingStore`
  (each team's billing, and its billing lock) with a Postgres adapter (migration 0051).
- `weft-adapter-stripe` alone speaks Stripe's REST API (form-encoded requests over `ureq`, no SDK; `async-stripe`
  stays in `architecture.json`'s `vendors`, so an SDK could only ever come in there); `tools/e2e/stripe.mjs` stands
  in for it in hand runs and the dashboard's tests.
- The secret key and the webhook secret are read from the environment only, never printed or logged.
- Abuse controls beyond the card (GitHub account age, limits on servers and apps per team, the report link and
  takedown) are the next decision.

## Changed 21 December 2026: a promotion code ends the link given before it

A code goes on a Checkout Session as it is made, so asking with one while a link was still open made a second session
and left the first. Two people of one team, or one with two tabs, could pay at both: two subscriptions every month,
of which Weft followed, showed and could cancel one.

- The session open is ended at Stripe first (`POST /v1/checkout/sessions/<id>/expire`,
  `BillingProvider::expire_checkout`), under the team's billing lock. Stripe ends none that was paid; that one is taken
  as the team's plan, as at any other checkout. `specs/tla/Checkout.tla` holds it, with what it did before as
  `must-fail-promo`.
- Stripe is asked of the code before the session open is ended (`BillingProvider::takes_code`): a mistyped one is refused
  and leaves the team the link it had.
- A subscription of a team's that is paid for beside the plan it is on is said in the team's activity log each time
  Stripe speaks of it. Weft ends none by itself: money was taken for it, and a person decides on the refund.
- `BillingStore::save_billing` takes the team's billing lock, so nothing writes a plan without holding it.

## Changed 21 December 2026: nothing Stripe left out is made up

What Weft read of a price, a checkout session or a subscription had a default for each field that was missing, and some
of those defaults decide money.

- **The price** is the plan only when it is charged every month (`recurring.interval_count` 1, not every 3) for the
  quantity Weft sets (`usage_type=licensed`, not `metered`), in whole cents. An amount in fractions of a cent is refused
  by name. Each used to pass as the plan as the control plane started.
- **The item whose quantity follows the servers** is the only one a subscription has, whatever its price, as an operator
  who moves `WEFT_STRIPE_PRICE` leaves teams on the price before. Beside others the operator added in Stripe, it is the
  one at `WEFT_STRIPE_PRICE`. It was whichever came first.
- **A team's subscription or session that comes without what Weft acts on** (its status, customer, item, quantity or
  whether it ends) is refused by the field's name, and so is a status Weft does not know. What was stored stands, the
  control plane's log says why, and the event is tried again (the last section below). A status Stripe adds later was
  read as lapsed, which stopped a team that pays and let it pay for a second plan.
- **Whose it is comes first.** What the operator sells besides Weft in the same account has no `weft_team`, and is still
  answered `200` whatever it looks like: Stripe turns off an endpoint that keeps failing.
- **Before another checkout**, whatever has not ended for good (`canceled`, `incomplete_expired`) is cancelled first; only
  `unpaid` and `paused` were.
- **An answer that did not arrive whole** is Stripe not reached, so the control plane still starts, as it does when Stripe
  is down. It read as a price that is not the plan, which it refuses to start with.

## Changed 21 December 2026: two servers without a card, however many are added at once

The two servers a team may hold without a card were counted in one step and the new one kept in a later one, so what was
added at the same moment, by two people or by a person and the autoscaler, was not counted together.

The store that keeps a new server now counts the team's servers in the same step (`ServerCap`, handed to
`ServerStore::connect` and `CloudStore::reserve`): in one transaction under a lock of the team's own, across the servers
connected over SSH, reserved or made in a cloud, and called in, each counted once and a retired one not at all
(`specs/tla/Allowance.tla` is the model: a count and a write in two steps, `must-fail-unlocked`, breaks). A team on a plan
has no cap and takes no lock. The check before stays, so that a refusal spends nothing of the daily allowance, and both
say the same words with the same code. A team that already holds more than two keeps them all, as it does when a plan
lapses.

## Changed 21 December 2026: a plan that ended with its event lost is found

Stripe's event was the only thing that moved a plan. One that never arrived (an endpoint not sent
`customer.subscription.deleted`, a webhook secret changed on one side, an outage longer than Stripe's retries) left a
cancelled plan on for good, and answered "Already on a plan" to a team that wanted to pay again. Opening the plan read
the subscription from Stripe and kept only its discounts.

- **Whatever reads a team's subscription keeps all of it**, under the team's billing lock, and logs what moved as the event
  would have (`subscription-read-and-not-kept` in the rule pack). An event that arrives later finds nothing to say.
- **It is read** when a person opens the plan (`weft billing`, the Plan tab), when a team Weft holds to be on asks for a
  checkout, when Stripe refuses the plan a quantity, and by the half-minute pass once the period stored has ended with no
  word of the next, at most once a day for a team and ten plans a pass. Until then nothing asks Stripe: a renewal's event
  moves the period on, and the plan is not due.
- **What Stripe cannot say changes nothing**: out of reach, a key of another account, which knows no such subscription, or
  a status Weft does not know. What was stored stands.
- `specs/tla/PlanStanding.tla` loses an event and still catches up; without these readings it does not
  (`must-fail-lost`).

## Changed 21 December 2026: a customer or a subscription Stripe no longer has

A team whose plan had ended could never pay again once the operator deleted its customer in Stripe's dashboard, or
moved from test keys to live ones: the checkout read the subscription it kept, was told Stripe has none, and stopped
there, or sent the customer it kept and was refused. The checkout now goes on without either. That is done with the
plan off alone, where nothing is forgotten that anyone pays for; a plan that is on, and that Stripe says it does not
have, stands as it was, because a wrong key would otherwise lapse every team.

That Stripe has no such thing is read from its error's code (`resource_missing`) and no longer from a bare 404, which
a proxy between answers too, and a missing customer is an answer of its own (`BillingError::NoCustomer`). A referral's
credit to a customer that is gone makes the team another and credits that one, once. A plan that has ended no longer
says who the team's customer is, so a late event of it brings no deleted one back.

## Changed 22 December 2026: a deploy is judged as it is built and as it goes live

The gate asked one thing at one moment: whether an app was live as a deploy was asked for. Several deploys may be
accepted before the first is live, so what a team with no card has live is now judged again:

- **As a server asks for work**, before a deploy's app has a place or anything of it is built, and **as it ends built**.
  There the team's deploys take turns, by the lock its billing is written under: each is judged by what is live, and goes
  live, before the next is judged, so of two that end at once on two servers one goes live. A team on the plan takes no
  turns, and neither does a report of a deploy that has ended: there is nothing left to judge.
- **Eight wait for a team's turn at once, and none longer than ten seconds** (`MOST_WAIT_FOR_BILLING`), for a deploy's
  end, a checkout and everything else done under that lock. The lock is held by a transaction, which keeps one of the
  database's connections, and what is done under it takes another. So about half of a control plane's connections hold
  such a lock at once at most, whoever's, and the rest who want one wait in its memory (`Shares`, decision 0244): one
  team cannot use up what every other needs. One past the eight is told `429` with `Retry-After`, and nothing of what it
  asked for has run.
- **A deploy's end that is told to wait is reported again, and never lost.** Its turn is asked for before anything of
  the report is written, so the job is still its server's, with a whole lease again from that moment. The server's agent
  sends the report again by itself for up to a minute (decision 0184). One that never does lets the lease run out, and
  the deploy is built again (`specs/tla/JobLease.tla`). Held by `free_gate_turns_tests.rs`, `billing_gates_tests.rs`
  and the agent's `client_tests.rs`.
- **A deploy held back ends as failed**, saying what `weft deploy` says ("Your first app is live. Add a card to keep
  deploying: ..."), and the activity log says it was held back. It does not wait for the card: what waits unseen would go
  live on the day someone pays, whatever was meant by then.
- **A deploy of an app that is live already goes on**, so two pushes a minute apart both go live, the later one last. So
  does every deploy while a plan is on.
- **One app at a time is free, not one for good**: the place comes back when the app that held it is deleted, as it
  always did, and a deploy that fails never takes it.
- **Nothing live is touched**: a team that has more live than the one keeps all of it, and rebuilds, moves, promotes,
  rollbacks and commands are never asked about.

`specs/tla/FreeGate.tla` holds it, with the gate as it was, one that is not asked as a build ends, and one that is asked
then with no turn as the versions that must break. In code `Builds` holds a `PlanGate`, so handing out a deploy without
one does not compile.

## Changed 23 December 2026: Stripe is answered once its event is kept

On 22 December one `customer.subscription.updated` failed three times: Stripe heard nothing for about twenty seconds and
hung up. The webhook asked Stripe whose subscription it was, waited for the team's billing lock, asked Stripe again,
stored the plan, and answered then. Each call to Stripe may take thirty seconds, and the lock is waited for up to ten.

- **The `200` says that the event is kept**, and nothing else. It is kept in `stripe_events` by Stripe's own id, so one
  delivered twice, or to two control planes, is kept once. Nothing is asked of Stripe and no billing lock is waited for
  before the answer. An event that cannot be kept is answered `503`, and Stripe sends it again. What is refused (`400`, and
  `404` with billing off) and what Weft ignores (`200`) is as it was, and none of it is kept.
- **What an event is for is done after**, by a loop that the webhook wakes (`bins/control-plane/src/stripe_events.rs`), and
  as before: read from Stripe as it is now and stored under the team's lock, or a referral credited. This holds for every
  event Weft acts on, `invoice.paid` too.
- **Stripe sends an event no more once it had its `200`, so Weft tries it again until it is handled**: after 5, 10, 20 …
  seconds, and at least every hour. That is so for a lock that is busy, for Stripe out of reach, and for a status Weft does
  not know, which was answered `503` before. What was stored stands meanwhile.
- **A control plane has an event for three minutes**, and gives up on it itself after two and a half. One that stops leaves
  it to the next, which finds it when those are over. Handling one twice does no more than once: the plan is compared
  with what is stored, and a referral has one key at Stripe.
- **Four events are handled at once, and one at a time about the same subscription, session or invoice**, so what hangs for
  one team keeps no other team's waiting. Four, because each may hold one of the locks' connections (decision 0244).
- **The log names an event that was not handled by its type and Stripe's id of it**, with why in Weft's words. Stripe's own
  words are left out, as they can name a customer: the operator finds the event in Stripe's dashboard by its id.
- **An event is kept for thirty days after it was handled**, as long as the operator may have Stripe send it again: its
  type, the ids of what it is about, and an invoice's amount. No name, card or address.

Handling it in the request and answering early when that took long was the other way. A control plane that stops then
loses the event for good, since Stripe has been told that it arrived (`must-fail-early`), and so does one that takes it
out of the store before it is handled (`must-fail-dropped`). `specs/tla/PlanStanding.tla` holds that every event answered
is handled in the end, and that the activity log tells of a change once.

A request that is dropped while it holds the billing lock, or waits for it, gave the lock back already. A test of every
billing store holds it now.
