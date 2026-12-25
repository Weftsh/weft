# 211. A referral whose payment no event told of

A referrer is credited also when Stripe's `invoice.paid` never arrives (decision 0198): every half minute the control plane
asks Stripe about the referrals that wait, each about once a day, which the database keeps. So the friend may have been
asked about just before they paid: below, that is made a day ago. Stripe is the stand-in, which keeps what was paid in
memory, so only the control plane is started again:

```sh
WEFT_E2E_STRIPE=1 WEFT_OPEN_SIGN_UP=1 tools/e2e/up.sh; E=${WEFT_E2E:-/tmp/weft-e2e}
curl -d '{"type": "invoice.paid", "sent": false}' http://127.0.0.1:4706/_stand-in/events
# One person signs in at http://127.0.0.1:4700/team/?tab=referrals and copies the code of their link. Another, in a
# browser of their own, signs in at http://127.0.0.1:4700/v1/auth/github?next=%2Fteam%2F&ref=<code> and pays on the Plan
# tab, until it says the plan is on. The first one's Referrals tab, read again: Signed up 1, Paid 0, $0.00.
pid=$(pgrep -f '^[^ ]*/weft-control-plane$'); (umask 077; cat /proc/$pid/environ > $E/cp.env); kill $pid
psql postgres://weft@127.0.0.1:55432/postgres -c 'UPDATE referrals SET taken_at = taken_at - 86400000'
CP=$PWD/target/debug/weft-control-plane; mapfile -d '' -t given < $E/cp.env
(cd $E && nohup env -i "${given[@]}" $CP > cp.log 2>&1 &)
# Within a minute: Paid 1, $5.00.
unset given; rm $E/cp.env
```

`tools/walk/areas/billing.mjs` walks the same on a control plane of its own.

Last run 25 December 2026: see below.

## Last run

- Date: 2026-12-25
- Flow: A referral whose payment no event told of (decision 0198): `tools/factory/stack.sh up --keep-data` with `WEFT_E2E_STRIPE=1 WEFT_OPEN_SIGN_UP=1`, on Postgres, whose database the release before had made, two people in Chromium. With `invoice.paid` held back at the stand-in and the friend's plan active, the referrer had Signed up 1, Paid 0, $0.00. The control plane was stopped, the time each referral was taken moved a day back, and it was started again with the settings it had: 31 s later the referral was credited, and the Referrals tab said Paid 1, Credit earned $5.00, at 1280 and at 375 pixels. Then ten older referrals and one newer were written to the database: the first pass took the ten, and the control plane, started again, took the newest one and none of the ten again.
- Result: Pass
