# 211. A referral whose payment no event told of

A referrer is credited also when Stripe's `invoice.paid` never arrives (decision 0198): each control plane asks Stripe
about the referrals that wait, half a minute after it starts and about once a day after. Stripe is the stand-in, which
keeps what was paid in memory, so only the control plane is started again:

```sh
WEFT_E2E_STRIPE=1 WEFT_OPEN_SIGN_UP=1 tools/e2e/up.sh; E=${WEFT_E2E:-/tmp/weft-e2e}
curl -d '{"type": "invoice.paid", "sent": false}' http://127.0.0.1:4706/_stand-in/events
# One person signs in at http://127.0.0.1:4700/team/?tab=referrals and copies the code of their link. Another, in a
# browser of their own, signs in at http://127.0.0.1:4700/v1/auth/github?next=%2Fteam%2F&ref=<code> and pays on the Plan
# tab, until it says the plan is on. The first one's Referrals tab, read again: Signed up 1, Paid 0, $0.00.
pid=$(pgrep -f '^[^ ]*/weft-control-plane$'); (umask 077; cat /proc/$pid/environ > $E/cp.env); kill $pid
CP=$PWD/target/debug/weft-control-plane; mapfile -d '' -t given < $E/cp.env
(cd $E && nohup env -i "${given[@]}" $CP > cp.log 2>&1 &)
# Within a minute: Paid 1, $5.00.
unset given; rm $E/cp.env
```

`tools/walk/areas/billing.mjs` walks the same on a control plane of its own.

Last run 25 December 2026: see below.

## Last run

- Date: 2026-12-25
- Flow: A referral whose payment no event told of (decision 0198): `tools/factory/stack.sh up` with `WEFT_E2E_STRIPE=1 WEFT_OPEN_SIGN_UP=1`, on Postgres, two people in Chromium. The stand-in logged "invoice.paid … not sent, as told"; the friend's Plan tab said "On: 1 server, $5.00 a month", and the referrer's Referrals tab Signed up 1, Paid 0, Credit earned $0.00. The control plane was stopped and started again with the settings it had: 31 s later the referral was credited, and the tab said Paid 1, Credit earned $5.00, at 1280 and at 375 pixels. A referral of an earlier run, whose customer the stand-in had forgotten since, did not hold it up: the log said, in one line, that it "could not see to 1 of the referrals that wait, and asks about them again in a day: Stripe refused, or answered what Weft does not know", and what a restricted key has to have.
- Result: Pass
