# 75. The hosted plan

The stack with Stripe's stand-in (`tools/e2e/stripe.mjs`): `WEFT_E2E_STRIPE=1 tools/e2e/up.sh`. It makes a webhook
secret in `$WEFT_E2E/stripe-webhook-secret`, starts the stand-in on :4706 sending its events to the control plane,
and starts the control plane with Stripe's settings, which logs "teams are billed through Stripe at
price_weft_plan". The dashboard was built from this tree.

```sh
$W members add hubot
$W billing                                  # no plan yet: free until your first app is live
$W projects create site --repo acme/site && $W deploy site && ready site
$W billing                                  # no plan yet: your first app is live, so new deploys wait for a card
$W deploy site --branch feature-x           # exit 8, naming `weft billing checkout`
```

Then the dashboard at `http://127.0.0.1:4700/`, signed in as hubot:

- The Team page's tabs were Members, Tokens, Activity and Plan. On a control plane given no Stripe settings there is
  no Plan tab.
- The Plan tab said "No plan yet: your first app is live, so new deploys wait for a card" with the price: "$5 a month
  with 2 servers, $3 for each after, prorated by Stripe."
- Deploying feature-x from site's page was refused with "Your first app is live. Add a card to keep deploying: $5 a
  month with 2 servers. Add a card", the last three words a link to the Plan tab.
- "Add a card" opened the stand-in's checkout. Paying came back to the Plan tab, which asked for the plan at once
  rather than wait for Stripe's webhook, and said "On: 1 server, $5.00 a month", "1 server connected · renews" a
  month on, and "Manage at Stripe". `$W deploy site --branch feature-x` then built.
- In the stand-in's portal, "Make the card fail" left "On, but the last payment failed: Stripe is trying again" with
  Manage at Stripe as the main button. "Cancel plan" left "Lapsed: new deploys and servers wait for a card". A deploy
  from the CLI was refused, saying so, and production still served "site v1".
- The Activity tab had Stripe's "plan on", "the last payment failed" and "plan lapsed", each once.
- Paying again from the lapsed plan put it back on.

Every screen was looked at at 1280 and 390 px, in light and dark; nothing scrolled sideways. The only failed
responses were the 401 of `/v1/me` before signing in and the 402 of the refused deploy. Last run 6 December 2026.

Stripe's webhook while the team's plan is being changed: the billing lock held from `psql`
(`SELECT pg_advisory_lock(hashtextextended('billing:<team>', 0))`), and the plan cancelled at the stand-in
(`curl -d status=canceled 127.0.0.1:4706/_stand-in/subscriptions/<id>`). The stand-in's log had its `200` at once and
`stripe_events` the event, not handled. The control plane's log said "was not handled and is tried again" with
`seconds=5 error=the team's plan is being changed`, and the plan lapsed within ten seconds of the lock being let go.
The control plane killed
(`kill -9`) with the event in hand and started again: handled once the three minutes it was taken for were over. An event
sent by hand twice was kept once, one signed with another secret got `400`, and one sent while the stand-in was stopped
(`kill -STOP`) was answered in 5 ms and handled once it went on. The activity log had each change once. Last run 23
December 2026.

What the control plane finds at Stripe's webhook endpoint as it starts, in `$WEFT_E2E/cp.log`. The stand-in begins with one
that sends everything: "sends every event Weft acts on". Each change below, then the control plane started again:

```sh
S=127.0.0.1:4706/_stand-in/webhook_endpoints; U=http://127.0.0.1:4700/v1/webhooks/stripe
curl -d "[{\"url\": \"$U\", \"status\": \"disabled\"}]" $S     # "is disabled, so Stripe tells Weft nothing: enable it ..."
curl -d "[{\"url\": \"$U\", \"enabled_events\": [\"checkout.session.completed\", \"customer.subscription.created\",
  \"customer.subscription.updated\", \"customer.subscription.deleted\", \"charge.failed\"]}]" $S
                                                               # "did not send invoice.paid, ...: Weft added what was missing"
curl -H 'authorization: Bearer sk_test_stand_in' -H 'stripe-version: 2025-03-31.basil' \
  127.0.0.1:4706/v1/webhook_endpoints                          # invoice.paid is among its events, and charge.failed still
curl -d '{"may": "read"}' $S/key     # the event taken off once more: "... the key in WEFT_STRIPE_SECRET_KEY may not add ..."
curl -d '{"may": "none"}' $S/key                               # "could not check ...: the key ... may not read webhook endpoints"
```

Started once more after the event was added, it said "sends every event Weft acts on". `/healthz` answered each time, and
after the last two `$W billing checkout` still gave a link. Last run 24 December 2026.

## Last run

- Date: 2026-12-06
- Flow: The hosted plan: `weft billing` free until the first app is live, then deploys waiting for a card (exit 8) from the CLI and the dashboard's Deploy, whose refusal links to the Plan tab; paying at the Stripe stand-in's checkout and back on the Plan tab with the plan on before Stripe's webhook arrived; a deploy then built; a payment failing and the plan cancelled in Stripe's portal, each once in the activity, the lapsed plan refusing new deploys while production kept serving; the Plan tab at 1280 and 390 px, light and dark
- Result: Pass
