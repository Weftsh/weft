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
