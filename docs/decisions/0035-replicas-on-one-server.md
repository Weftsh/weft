# 0035: Replicas of an app on its server

Date: 2026-12-02. Status: accepted.

## Question

The PRD's autoscaling now works at two levels (PRD, "Two-level scaling and self-hosted load balancing"). Level 1
is replicas: "The agent adds and removes replicas of each app from request concurrency and latency, and the
server's router balances across them", and in v1 an app's replicas share one server. Its acceptance list asks
that a traffic spike add replicas on the same server before any server is added, that a rolling deploy across
replicas drop no requests, and that a cron with several replicas run once. How many replicas does an app run,
who decides, and how does one come and go without dropping a request?

## Decision

- **The router balances and measures.** The agent publishes each app's healthy replicas in
  `<data>/upstreams.json`, with a generation that only grows. The router sends each request to the replica with
  the fewest requests in flight, taking turns between replicas tied for fewest. Every second it writes
  `<data>/load.json`, which holds three things:
  - each app's busiest moment over the last ten seconds;
  - what is in flight at each replica;
  - the generation of the upstreams it is using, and the apps it may still send to.
- **The agent scales from the router's report** (`weft_domain::replicas_for`).
  - It wants enough replicas that none has more than eight requests in flight at the busiest moment.
  - It adds them at once, all on this server, before any server is added.
  - It removes one at a time, once load has stayed low for a minute.
  - It never runs fewer than one or more than eight replicas, and never more than the server's free memory
    fits. Load that wants more than fits marks the app short of room, which is what level 2 (adding a server)
    will act on.
  - A report older than fifteen seconds is not believed, and nothing is scaled on it.
- **Workers run one replica; crons run once.** Only the web process is replicated. A cron is one request the
  agent sends through the router, so it reaches one replica however many there are.
- **A deploy starts as many replicas as production runs.** All of them are started and health-checked before
  production moves, so a deploy never has fewer healthy replicas than before.
- **A replica leaves in three steps**, as `specs/tla/Replicas.tla` holds them:
  1. The agent unpublishes it, but only once the router has let go of its revision: the router's table no longer
     names that revision, and no request matched to it is still waiting to be sent.
  2. The router reports a generation of the upstreams without it, and nothing in flight there.
  3. The agent stops it. After thirty seconds it is stopped regardless.
- **Reports are a single moment.** The router matches a request to its route under the routing table's lock,
  and chooses a replica and counts it in flight under the upstreams' lock. The report reads both under both
  locks. So any request the router may still send is visible in the report, either as matched or as in
  flight.
- **Never the last.** The agent unpublishes a replica of a routed revision only while another healthy replica
  of it is in what the router has loaded.

## Why

- Replicas on one server need no mesh, no load balancer and no new server. They are the cheapest answer to a
  spike, and on the last end-to-end run they arrived about 1.5 seconds after 30 requests were held open at once.
- Requests in flight are what a replica runs out of first, and the router already counts them. Latency
  depends on the app; concurrency does not.
- The first model check found the agent stopping the last healthy replica, and the first review of this design
  found a request that had read the old routing table reaching a revision just unpublished. Each is now a
  `must-fail` configuration that TLC breaks, and the second is a unit test in the agent that fails without
  the fix.

## What this leaves for later

- Latency as a second signal, once the router measures it per app.
- Level 2. The agent reports when its apps are short of room, and the server autoscaler adds a server. Whole
  apps move to it. Their builds get there as a new server's do (decision 0036), but their address has to move
  with them, and that waits on managed DNS or routing between servers.
- Sticky routing for WebSockets, and the dashboard's warning when an app writes to local disk.
- Tuning the eight requests in flight, the minute of calm and the eight replicas at most from load tests
  (PRD, Phase 3).
