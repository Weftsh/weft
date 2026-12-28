# `Replicas.tla`

## What it models

Replicas of one app on one server (decision 0035): the agent starting a new revision's replicas and checking their
health, publishing the healthy ones, scaling in, and stopping what it no longer wants; the router reading the routing
table, matching each request to a revision and sending it to a published replica of it; requests completing throughout;
production moving to the new revision; and, in `ReplicasStartingMC`, an app whose revision has yet to start on this
server, as one that just moved there, when its next deploy goes live

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReplicasMC` (1,226 of them: one replica serving, a deploy
that may start two, one request matched or in flight at a time) and of `ReplicasStartingMC` (3,235: the same, with nothing up
at first). Six naive agents must break: one that stops without
draining, one that publishes before the health check, one that moves production before a new replica is published, one
that may unpublish and stop the last healthy replica, one that unpublishes the old revision as soon as production moves,
and one that asks the router only what its table names. So must a router that never matches a request again

## What `Replicas` claims

- `NoneDropped`: no request reaches a replica that is not serving, finds no replica to go to, or is cut off by a
  stop. A replica leaves by being unpublished first, and is stopped once the router has read upstreams without
  it and nothing is in flight there; `ReplicasMC.must-fail-nodrain.cfg` stops it at once. The old revision stays
  published while the router may still send to it: its table names it, or a request matched to it has not been
  sent yet. `must-fail-unrouted` unpublishes it as soon as production moves, and `must-fail-tableonly` asks the
  router only about its table; in both, a request the router matched to the old revision before reading the new
  table finds nothing to go to.
- `RoutesOnlyHealthy`: the router only has replicas that passed their health check;
  `ReplicasMC.must-fail-unchecked.cfg` publishes them once started.
- `AlwaysServing`: the revision the router routes to always has a healthy replica published, through every
  rolling deploy and scale-in. Production moves only once a new replica is published (`must-fail-early`), and the
  agent never unpublishes the last healthy replica of the revision production serves (`must-fail-lastone`). The
  model's first check found an agent stopping the new revision's only replica right after the switch.
- `OldEndsWaiting`: no request waits for ever on a revision that production no longer serves. One that comes before the
  revision has started here waits for it, and the agent starts it no more once a deploy has taken its place. The router
  then matches the request again (`bins/router/src/replaced.rs`); `ReplicasStartingMC.must-fail-waits.cfg` leaves it
  waiting, and it is turned away while the new revision serves. `moves-for-memory.feature` found it: an app that moves
  for memory has its next deploy waiting for it at its new server. `ReplicasMC` checks a router that does not match
  again, so the agent may not count on one that does: the two are updated apart.

The model reads the router's state at the moment the agent acts. In the code, the agent acts on the router's
last report instead. That is sound because the report is one moment: the router reads its table and counts
matched requests under one lock, and its upstreams and in-flight counts under another, and the report holds
both.

Crons need no claim here: the agent fires each one once a minute through the router (`CronFiring.tla`), which
sends it to one replica, so replicas cannot run it twice.
