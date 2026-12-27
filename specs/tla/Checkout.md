# `Checkout.tla`

## What it models

A team asking for a Stripe Checkout link (decision 0087): two requests at once through two control planes, each reading
the session it kept from Stripe and giving it again, or making a new one, a promotion code ending the one still open
first; people paying at links they were given, links expiring, plans lapsing unpaid, paid again or ending, and the
webhook storing the standing late

## What was checked

**Yes**, every CI run that touches a spec: every state of `CheckoutMC` (413,596 of them: two requests, three sessions,
one stop). Three naive versions must break: asking without the lock, deciding by the store's standing instead of
Stripe's, and leaving the first link open when a promotion code makes a second

## What `Checkout` claims

- `OneLivePlan`: a team never pays for two plans at once, however many people, tabs and control planes ask for a
  Checkout link, and whatever Stripe does meanwhile.

A request takes the team's billing lock, reads the session it kept from Stripe, and gives that link again (still open),
says the plan is on (paid, live), or makes a new session, keeps it in the team's row and only then gives its link; a
plan lapsed unpaid, which paying would bring back, is cancelled before a new session is made. A session made but never
kept was never given to anyone, so nobody can pay at it. `CheckoutMC.must-fail-unlocked.cfg` asks without the lock:
two requests both find no session, each makes one, and both are paid. `CheckoutMC.must-fail-trusting.cfg` decides by
the standing its own store holds: a session paid before its webhook was stored looks like no plan, a second session is
made, and it is paid too.

A promotion code goes on a session as it is made, so an ask that names one ends the session still open at Stripe before
it makes another; one paid meanwhile is not ended, and is the team's plan. `CheckoutMC.must-fail-promo.cfg` makes the
new session beside the open one: both links are paid at.
