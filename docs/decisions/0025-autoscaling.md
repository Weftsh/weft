# 0025: The autoscaler

Date: 2026-12-02. Status: accepted.

## Question

The PRD: "the platform adds and removes servers as load changes ... One admin setting: max servers ...
Every scaling action and its reason is in the activity log and audit trail; cooldowns prevent flapping; a
dry-run mode shows what autoscaling would do." The policy (`weft_domain::autoscale::decide`) and its model
(`specs/tla/Autoscaler.tla`) existed, and nothing ran them. What runs, where, on which signals, and what
keeps two runners from passing the limit?

## Decision

- **A loop in every control plane**, looking at the pool every half minute. Not a setting: the PRD keeps one,
  the limit. It does nothing while agents are off (a new server would have no token to call home with).
- **The pool** is built from what agents report and where apps are placed (decision 0024): every online
  server with its memory and what its apps set aside, and the servers Weft made in the account that have not
  called in yet, as provisioning. Builds waiting for an app no server has room for add to `waiting_mb`. Only
  servers Weft made count against the account's limit and may be removed; a server the team connected over
  SSH only ever adds capacity (`PoolServer::removable`).
- **One account acts**: the first connected one whose scaling is not `off`, the preferred provider.
- **Scaling out is safe however many control planes tick**: a server is created only after a reservation
  under the account's limit, a compare-and-set in the store (`CloudStore::reserve`: on Postgres a
  transaction-scoped advisory lock around the count and the insert), released if the provider refuses. This
  is the apply-time re-check `Autoscaler.tla` asks for: without it two runners both pass the limit. A person
  running `weft servers create` goes through the same reservation, which closes the same race between a
  person and the autoscaler.
- **A mode per account**: `on` (what connecting means), `dry-run` (the activity log says what it would do,
  nothing is done) or `off` (only people make and remove servers): `weft clouds scaling <provider> <mode>`.
  Connecting again keeps it.
- **The activity log** (`weft activity`, `GET /v1/activity`, the `list_activity` MCP tool) has every action
  with its reason and the figures that decided it ("apps set aside 512 of 600 MB on active servers (85%),
  above 80%"), every dry-run action, holding at the limit, and a provider's refusal. A hold or a dry-run line
  that says the same as the newest is not written again each half minute. The cooldown runs from the newest
  action actually done.

## What this leaves for later

- **Scaling in**: draining a server (no new placements, apps moved off by a rebuild on another server, a
  move modelled first), and destroying it once empty, each a compare-and-set as the model requires. Until
  then a decision to scale in is written to the activity log as not on yet.
- A forecast from the recent trend, warm spare capacity, and request rate, latency and CPU as signals: memory
  set aside and apps waiting are the signals today. Thresholds and cooldowns are tuned from load tests.
- An alert near the limit, the estimated monthly cost shown with it, and a one-click raise.
