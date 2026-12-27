# `GoingLive.tla`

## What it models

What a page, or an agent that waits for its deploy, shows of a deploy of production, and when it may stop asking
(`going_live` in `crates/domain/src/revision.rs`, `untilNext` in `web/dashboard/src/deployments.tsx`): the control plane
keeps that the build is ready and moves production to it after, a person may put production elsewhere meanwhile, and a
read lands at any moment

## What was checked

**Yes**, every CI run that touches a spec: every state of `GoingLiveMC` (14 of them), with liveness. Two broken versions
must break: one that asks only while the deployment is building, and one that asks until it is live

## What `GoingLive` claims

- `StopsOnTheTruth`: a page that asks no more shows the deployment as it stays; `must-fail-building` asks only while it
  builds, reads it between "ready" and production moving, and never says that production serves it (#1277).
- `SaysItIsLive`: once production serves it, the page says so without being loaded again.
- `StopsAsking`: no page asks for ever; `must-fail-for-ever` asks until it is live, which one that a person passed over
  never is.

Not modelled: what a person does to production after it went live, which an open page reads as it is next loaded.
