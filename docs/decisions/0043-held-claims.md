# 0043: The agent's claim is held until something changes

Date: 2026-12-03. Status: accepted; being built, the model first (`specs/tla/HeldClaim.tla`).

## Question

An agent asked for work every five seconds (`WEFT_POLL_SECONDS`), and read its routing table on the same turn. So
a deploy waited up to five seconds before any server started it, and a promote, a rollback or a domain added took
up to five seconds to reach the router: measured on the e2e stack with release builds, a static site took 4.9 s
from `weft deploy` to being served, almost all of it the wait, and a promote 5.0 s. Decision 0003 left room for
the control plane to hold the claim open; how should it, with control planes sharing one Postgres?

## Decision

- **The claim is held.** An agent's claim says how long it may be held (`wait_seconds`, at most 20) and which
  routing table it has (`routes`, the `ETag` its last `GET /v1/agent/routes` was answered with). The control plane
  subscribes to its team's changes first, then claims and compares the table, as it always did. A job, or a table
  that is not the agent's, is answered at once. Otherwise it waits until a change of the team is heard, checks
  again (a change elsewhere in the team that leaves this server's table and queue as they were keeps it waiting),
  and answers with the job, or with `changed`, or with nothing when the hold runs out. A claim without
  `wait_seconds`, from an older agent or a test, is answered at once, as before.
- **Every change through the API is announced, after it is made.** A request with a team that changed something
  (any method but GET and HEAD answered with success, the agent's log lines, lease renewals and claims aside)
  announces that team once its handler has returned, so the store has the change before anyone is woken. GitHub's
  webhook, which has no team, and the autoscaler, which acts on its own, announce for everyone.
- **Other control planes hear through the store.** With Postgres, an announcement is also `NOTIFY weft_changes`
  with the team as payload, and each control plane `LISTEN`s. When its listening connection drops and comes back
  (what it missed is unknown), it wakes every held claim. In memory there is one control plane and nothing to tell.
  This is the `ChangeFeed` port, with an in-memory fake, the Postgres adapter, and one contract.
- **The agent's loop.** It reads the routing table, runs what it says, and claims with a hold, again and again;
  an answer at once with nothing changed comes from a control plane that does not hold claims, and the agent
  waits its poll interval before asking again. Its apps are reconciled and its log lines sent every second on a
  thread of their own, so a held claim delays neither.

## Why

- `specs/tla/HeldClaim.tla` holds the order: subscribe, then read; announce after the write; tell every control
  plane. Each of the three naive orders loses a wake-up (`must-fail` configs), and a lost wake-up is a deploy that
  waits for the hold to run out. The hold running out is given no fairness in the model: it is for lost
  connections, never how news arrives.
- Comparing the table's `ETag` after subscribing closes the gap between the agent reading its table and its claim
  arriving: a promote in that gap is otherwise announced to nobody (the `unordered` design, at the protocol's
  level). The `ETag` is the control plane's own digest of the bytes it sent, so agents and control planes of
  different versions never compare their serialisations.
- Fewer requests, not more: an idle agent asked twice every five seconds (routes, claim); held, it asks twice
  every twenty, and at once when something of its team changes.

## Consequences

- Expected, and to be measured once built: from `weft deploy` to served, a static site in well under a second on
  the e2e stack (was 4.9 s); a promote at the router in milliseconds (was up to 5 s); logs at the control plane
  within a second (was up to five).
- A job whose lease ran out is handed to another server on the next claim that checks, as before; with claims
  held, that can be up to twenty seconds after the lease ran out (it was up to five). Leases are thirty seconds.
- A server counts as offline after sixty seconds without a claim (`OFFLINE_AFTER`); a held claim arrives at
  least every twenty.
