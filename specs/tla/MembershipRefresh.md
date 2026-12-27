# `MembershipRefresh.tla`

## What it models

GitHub organisation membership read again on a refresh (decision 0072; `crates/domain/src/account.rs`): a person signing
in through GitHub, which says whether they are in the organisation; the control plane signing preview grants from what
their session read; the router letting requests in on a grant alone; GitHub dropping them from the organisation, and
taking them back, at any time and telling nobody; the clock running on

## What was checked

**Yes**, every CI run that touches a spec: every state of `MembershipRefreshMC` (4,410 of them: one person, a window of
two ticks, sessions of five, the clock to eight), deadlock checking on. Two naive versions must break: grants that run
out with the session, and grants that are short but signed from whatever the session read at sign-in

## What `MembershipRefresh` claims

- `LeftWithinWindow`: someone GitHub drops from the organisation is let into nothing the organisation opens once a
  refresh window has passed since, however their sign-ins, grants and requests interleave with the clock.

GitHub tells nobody when someone leaves, so the claim rests on two bounds the code keeps (decision 0072): a grant
runs out a window after GitHub was read (`SignedIn::refresh_by`), and the control plane signs none from a session
read longer ago than that (`SignedIn::fresh`), sending the browser through GitHub again first.
`MembershipRefreshMC.must-fail-session.cfg` keeps grants that last as long as the session, as before the decision:
someone who left keeps getting in for hours. `MembershipRefreshMC.must-fail-stale.cfg` keeps grants of a window's
length signed from whatever the session read: each new grant carries the organisation they left, so short grants
alone are not enough. Checked by hand while writing it, not kept: that people do get in, and that someone who leaves
and joins again gets back in once they sign in again.
