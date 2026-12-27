# `AuthSession.tla`

## What it models

Preview sessions at a router (`crates/domain/src/session.rs`): people signing in through the control plane, being
removed from the org, revocations reaching the router while the control plane goes up and down, requests decided by the
router alone

## What was checked

**Yes**, every CI run that touches a spec: every state of `AuthSessionMC` (72 of them, two people), with every
revocation arriving. Two naive routers must break: one that caches whom it let in, one that fails open during an outage

## What `AuthSession` claims

- `RevokedDenied`: a revoked person is denied on their next request once the revocation reaches the router.
- `NoBreach`: no request reaches an app without a policy decision, including while the control plane is
  unreachable: nobody gets in without a session the router has no revocation for.
- `RevocationsArrive`: every revocation reaches the router (the control plane sends it whenever it is up).

In the code (decision 0014) a revocation is a member leaving the team: the router reads the members from
each routing table the agent fetches and checks every request against them, never against a member flag in
the signed grant. `AuthSessionMC.must-fail.cfg` keeps a router that remembers whom it let in and stops
checking them (a revoked person keeps getting in), which is what trusting that flag would be. `AuthSessionMC.must-fail-open.cfg` keeps one that lets requests through
while the control plane is unreachable. The first draft of `RevokedDenied` looked at whether someone had
been let in at any time, and failed for a request allowed before the revocation arrived: the claim is about
the next request, so the model counts at the moment of each decision.
