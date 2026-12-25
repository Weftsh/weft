# 0198: Referral / affiliate program

Date: 2026-12-21. Status: accepted.

## Question

How does a Weft user share a personal referral link, how is a signup attributed to them, and how are they rewarded when the referred team first pays — without waiving the card requirement, and without double-crediting on Stripe webhook retries?

## Decision

- **One stable code per GitHub login.** Each person who can act on a team gets a personal `ref_code` (lowercase letters and digits, 8–12 characters), made once and kept. The shareable links are `https://weft.sh/?ref=<code>` and `https://weft.sh/r/<code>` (the latter redirects to `/` with the same query). The marketing site keeps the code in first-touch session storage and a `weft_ref` cookie, and carries it on every sign-in link as the existing attribution key `ref` (decision 0028).
- **Attribute on open sign-up only.** When open sign-up makes a team of the person's own (`Accounts::team_of`), and the sign-in's attribution carries a `ref` that names another person's code, the control plane records one referral row: referrer login, referred team, referred login, standing `pending`. Self-referral (same login), an unknown code, or a team that already has a referral are ignored; attribution is idempotent.
- **Reward on the first paid invoice.** Stripe's `invoice.paid` webhook is a prompt. When `amount_paid > 0` for a customer whose team has a `pending` referral, under ordinary retries: credit the referrer's Stripe customer balance by the plan's base month (`BASE_CENTS`, $5.00) via `POST /v1/customers/{id}/balance_transactions` with a negative amount and an idempotency key tied to the referral id; then mark the row `credited` with the Stripe balance transaction id. A `$0` invoice never awards. A referrer with no Stripe customer yet gets one created (metadata `weft_team`) so the credit can sit until their next invoice. Checkout's `payment_method_collection` rule is unchanged: a card is still required unless a genuine 100% off forever promotion code is applied (decision 0087).
- **No double credit.** The referral row's standing is unique per referred team; moving `pending` → `credited` is a conditional update; Stripe sees one idempotency key per referral. Webhook retries that find `credited` answer `200` and do nothing further.
- **Dashboard.** Where the control plane bills, the Team page has a Referrals tab: the person's copyable `https://weft.sh/r/<code>` link, signups attributed, paid conversions, and free months earned. PostHog events: `referral_link_copied` (from the dashboard), `referred_signup_attributed`, and `referral_credit_awarded` (control plane).

## Consequences

- Migration `0082_referrals.sql` adds `referral_codes` and `referrals`; `BillingProvider` gains customer creation and balance credits; `BillingStore` can find a team by Stripe customer id.
- Self-hosted control planes that do not bill still issue codes and attribute signups, but never award Stripe credits (no webhook, no customer).
- The `/r/<code>` → `/?ref=<code>` redirect lives in `.github/deploy/Caddyfile` (`redir * /?ref={re.ref.1} 302` inside `@referral`; a bare `redir /?ref=…` is a path matcher and returns empty 200). weft.sh is served by Caddy, not Netlify, so `web/site/public/_redirects` must not exist; the local site serve parses the Caddyfile rule, and deploy's live check asserts HTTP 302 with `Location: /?ref=…`.

## Changed 21 December 2026: the reward takes the billing lock

The reward read the referrer's billing, asked Stripe for a customer, and stored the whole row again, with no lock. A
plan the referrer paid for in between was written over: they paid, and were refused new builds. It holds the
referrer's billing lock from the read to the store now, as everything else that writes a plan does
(`specs/tla/PlanStanding.tla`, `must-fail-award`), and Stripe is asked for a team's customer with an idempotency key of
the team's, so two rewards at once never put one on a customer nobody bills.

## Changed 21 December 2026: the first payment's events, in any order

The reward looked for the team by the invoice's customer, which Weft stores only as it handles another event of the
same payment. Stripe sends them together and in no set order, and the invoice, being the quickest to handle, was often
first: no team had its customer, the answer was `200`, and Stripe never sent it again. The referrer was credited by
the next month's invoice, or never. The team is now the one the invoice's subscription was made for, asked of Stripe
(the `weft_team` its checkout put there), which is so from the first moment; an invoice for no subscription still goes
by its customer, and one for a subscription Weft did not make is ignored. The subscription's id is read from
`parent.subscription_details.subscription`, where Stripe has put it since version 2025-03-31, and from `subscription`,
where an endpoint made with an older version still puts it.

And `invoice.paid` was in no list of the events an operator's endpoint must send, so one set up by the docs never
credited anyone. The control plane has one list (`STRIPE_EVENTS`), prints it as it starts, and `cargo xtask check`
holds `docs/self-hosting.md` and `tools/stripe-test.sh` to it. Referrals missed so far are still pending, and the next
invoice each team pays credits them.

## Changed 21 December 2026: a credit is never more than was paid

The reward was the plan's base month whatever the invoice came to, so where a code took part of it off, the credit was
more than Weft was paid. It is now what the invoice collected, up to the plan's base month (`credit_for`, which a property
test holds). A friend who pays in full still earns their referrer a whole month; one who used a code for part
of it earns what they paid.

The amount is written on the referral before Stripe is asked, once (`settle_award`), because Stripe takes the
referral's idempotency key again only with the amount it was first sent: a second try for another invoice would
otherwise be refused for good. The Referrals tab shows the credit earned in dollars where it counted free months, and
`weft referrals` says it beside the months (`earned_cents` in the API).

Not decided here, as they change the promise again: a most that one person may earn, and taking a credit back when the
invoice is refunded or disputed.

The key is the referral's id, as every release has sent it: a credit made and not marked, by this release or the one
before, is asked for again under the same key and found made. Stripe takes a key again only for the customer it first came
with, so that customer is written on the referral beside the amount. A referrer whose customer was deleted at Stripe is
given another, which is credited in its place (decision 0087) under a key that names it after the referral.

## Changed 23 December 2026: one credit, also after Stripe forgot the key

Only the idempotency key stopped a second credit, and Stripe may forget a key after 24 hours: a credit made and not
marked would be made again by a try a day later. And only Stripe's event gave the credit, so one that never arrived left
the referrer without it. These rules hold instead (`specs/tla/ReferralReward.tla`; the first four in the code since
#540, the pass with #542):

1. The customer the credit is for is written on the referral before Stripe is asked. The first one written stands
   (`must-fail-now`).
2. Every try first looks whether that customer already has the credit. If so, it only marks the referral
   (`must-fail-key`).
3. The credit goes to the written customer, even when the referrer has another one by now. Only when Stripe no longer
   has that customer is another written in its place, once, and credited (`must-fail-unwritten`).
4. A try has a time limit far below the 24 hours after which Stripe may forget a key. So the key stops a second credit
   while one is on its way, and the look stops it after that (`must-fail-slow`).
5. A pass looks for paid invoices without waiting for an event (`must-fail-lost`). It may run beside the event's
   handling, and follows the same rules.

**No lock is held from the look to the mark**, while Stripe is asked for the credit. It would not help: a try that stops
drops its lock while its request is still on the way. With a lock, looking at both customers and crediting the current
one, two credits are still made: a try sends its credit and stops, the referrer's customer changes, the next try takes
the lock, finds no credit on either customer and sends one to the new one, and both land. The billing lock is held as
before, only while the referrer's customer is read or made.

A credit is told by its description, `Weft referral: <login> signed up`, which every release has sent word for word; the
amount is not compared. The release before credited the referrer's current customer whoever was written, so a try looks
at that one as well before it sends, marks a credit it finds there, and never sends one there.

What this costs, and is accepted: if a first try fails and the referrer gets another customer before the next one, the
credit sits on the earlier customer, where no invoice may use it. The other way round could credit twice.

## Changed 25 December 2026: when each was last asked about is on the referral

The pass kept its place among the waiting referrals in the memory of the control plane, so each start began at the oldest
again. With more of them than a control plane gets through between two starts, the newest was never asked about, and a
payment of theirs whose event was lost was never made up for. Now `referrals.taken_at` holds when each was last taken to
be asked about, written in the statement that takes it (`specs/tla/ReferralPass.tla`). Those never taken go first, the
oldest made first, then the one taken longest ago, and none within a day of the last time, whichever control plane asks
and however often one starts again (`must-fail-memory`, `must-fail-split`, `must-fail-oldest`).

It is written before Stripe is asked, whatever comes of it: a referral Stripe refuses, and one a control plane took and
did not get to before it stopped, is asked about a day later.
