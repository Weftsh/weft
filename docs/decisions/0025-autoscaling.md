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
  called in yet, as provisioning. Builds waiting for an app no server has room for add to `waiting_mb` (together, see
  the change of 23 December 2026 below). Only
  servers Weft made count against the account's limit and may be removed; a server the team connected over
  SSH only ever adds capacity (`PoolServer::removable`).
- **One account acts**: the first connected one whose scaling is not `off`, the preferred provider. Changed 21
  December 2026: it adds and drains servers in that account alone, but every look first tends every account the team
  connected, whatever its mode (decision 0038). Before, a machine in any other account whose create lost its answer,
  or that was retired and not yet destroyed, was billed for ever with nobody told.
- **Scaling out is safe however many control planes tick**: a server is created only after a reservation
  under the account's limit, a compare-and-set in the store (`CloudStore::reserve`: on Postgres a
  transaction-scoped advisory lock around the count and the insert), released if the provider refuses. This
  is the apply-time re-check `Autoscaler.tla` asks for: without it two runners both pass the limit. A person
  running `weft servers create` goes through the same reservation, which closes the same race between a
  person and the autoscaler.
- **A mode per account**: `on` (what connecting means), `dry-run` (the activity log says what it would do,
  nothing is done) or `off` (only people make and remove servers): `weft clouds scaling <provider> <mode>`.
  Connecting again keeps it. In every mode Weft still settles a create whose answer was lost, which changes nothing at
  the provider, and destroys a server already retired, which a person or the autoscaler decided. It gives up on a
  server whose agent never called in only where the mode is `on`; in a dry run that used to be done as well. Elsewhere
  it says once, in the log and by mail, that the server is billed and how to remove it (21 December 2026).
- **Scaling in, through the same kind of re-checks.** A server stands active, draining or retired, and an
  agent's calls never change that. Draining is a compare-and-set from active (only while another server stays
  active), undraining one back, and placing an app is refused on a server that does not stand active, all in
  the store under one lock (on Postgres, a transaction-scoped advisory lock). A server is destroyed only after
  retiring it, a compare-and-set from draining that holds only while no app is placed there; a destroy the
  provider refuses is asked again on the next ticks. These are `Autoscaler.tla`'s `Valid` re-checks for
  drain, undrain, place and destroy. A server that runs apps is drained by moving them to the team's other
  servers, one at a time (decision 0071), and retired once the last has moved and its forwarding window is
  over; one whose app fits nowhere, or whose production a custom domain reaches by its address, is kept, and
  the activity log says why. A server with a marketplace service on it is neither drained nor destroyed by the
  autoscaler, since a service never moves; it counts against the limit, and apps come and go there as anywhere
  (29 December 2026, #2098). It destroys, or puts back to work under load, only a draining server it made: one the
  team connected that a person drained stays as they left it.
- **A person removing a server goes the same way**: `weft servers destroy` drains and retires it first, and
  is refused (exit code 6) while an app is placed on it, so a person can no longer destroy a server an app
  runs on; `weft servers drain` moves its apps off first (decision 0071). The server list shows `draining` and `removed` servers.
- **The activity log** (`weft activity`, `GET /v1/activity`, the `list_activity` MCP tool) has every action
  with its reason and the figures that decided it ("apps set aside 512 of 600 MB on active servers (85%),
  above 80%"), every dry-run action, holding at the limit, and a provider's refusal. A hold or a dry-run line
  that says the same as the newest is not written again each half minute, nor is a provider's refusal to destroy a
  server while it is the last word on that server. A refusal keeps nothing else waiting: it used to end every look, so
  one server that could not be destroyed stopped the team's autoscaling with no word after the first (21 December
  2026). One that only a person can put right (a token without the right to delete, a machine protected from deletion)
  is mailed as well (decision 0100). The cooldown runs from the newest
  action actually done.

## What this leaves for later

- **Moving apps between servers**, so a busy server can be drained: a rebuild (or a restore from the bucket)
  on another server, the placement and routes switched, the old copy stopped. It changes a placement, which
  `Placement.tla` says agents never do, so it gets its own model first. Built in decision 0071.
- A forecast from the recent trend, warm spare capacity, and request rate, latency and CPU as signals: memory
  set aside and apps waiting are the signals today. Thresholds and cooldowns are tuned from load tests. Built in
  decision 0093.
- An alert near the limit, the estimated monthly cost shown with it, and a one-click raise. Built in decision 0073.

## Changed 23 December 2026: the autoscaler also evens servers out

Where it would hold, because the pool is steady or the account is at its limit, it may move one app from a full server to an
almost empty one (decision 0246). When memory is short below the limit, a server is still added first.

## Changed 23 December 2026: waiting apps are counted together

Each waiting app was asked about alone, so three new apps that each fit into the same last gap counted as none waiting. They
are now fitted one after the other into the room there is, each on the server placement names for it: first the apps failed
servers hold (decision 0177), whose visitors are waiting, then new apps, the oldest deploy first. `waiting_mb` is what is left
over. Only memory counts: that every server is at work (decision 0247) is no reason to add one.
