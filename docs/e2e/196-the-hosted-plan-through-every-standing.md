# 196. The hosted plan through every standing, by Stripe's webhook

The billing port's contract had met only the stand-in, and nothing had shown that the control plane follows Stripe's
own webhooks as a plan changes. The vendors workflow's `stripe` job runs the contract and then this flow against
Stripe's test mode, its webhook forwarded by Stripe's CLI (decision 0125):

```sh
gh api -X POST repos/Weftsh/weft/actions/workflows/vendors.yml/dispatches -f ref=main -f 'inputs[vendors]=stripe'
# or, with Stripe's CLI, Node and Playwright (WEFT_PLAYWRIGHT) and Chrome (CHROME_PATH) on this machine:
WEFT_STRIPE_TEST_KEY=sk_test_... tools/stripe-test.sh   # each step of specs/features/stripe.feature, said as it holds
```

Last run 14 December 2026, against the stand-in only: see below.

## Last run

- Date: 2026-12-14
- Flow: The hosted plan through every standing, by Stripe's webhook (decision 0125): `tools/stripe-test.sh` with its Stripe calls pointed at the stand-in (`tools/e2e/stripe.mjs` on 127.0.0.1:4782, its webhook signed with a secret of the run's own; this sandbox cannot reach Stripe), this build's control plane on Postgres (127.0.0.1:4781, a database of its own), the router on :8181 and agents srv_one (2048 MB), then srv_two and srv_three (64 MB each), apps as plain processes. Every step of `specs/features/stripe.feature` held: no plan and free to deploy; the site live, then a deploy refused with exit 8 naming `weft billing checkout` while the site served; paid at the checkout link, "on: 1 server, $5.00 a month" within a second and a deploy built; two more servers called in and the quantity at Stripe followed in 28 s, with one proration of 300 cents, and "on: 3 servers, $8.00 a month"; past_due read as "on, but the last payment failed: Stripe is trying again" and a deploy still built; paid again, active; cancelled, "lapsed: new deploys and servers wait for a card (weft billing checkout)", a deploy refused, the site serving; paid at a new link for the same customer and a deploy built; the cancelled subscription's late `customer.subscription.deleted`, signed with the run's secret, answered 200 `ignored` with the plan still on, and one signed with another secret answered 400; the activity log held "plan on: 1 server, $5.00 a month", "the last payment failed: Stripe is trying again", "plan lapsed: new deploys and servers wait for a card" and "plan on: 3 servers, $8.00 a month", once each; the portal link was the stand-in's. Against Stripe itself (the vendors workflow's `stripe` job): not yet run, as the repository has no `WEFT_STRIPE_TEST_KEY` (run 49412371067 stopped there, naming it)
- Result: Pass against the stand-in
