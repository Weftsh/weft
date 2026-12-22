# 0003: Agents talk to the control plane over HTTPS calls first; WebSocket later

Date: 2026-12-02. Status: accepted for Phase 0, to be revisited.

## Question

The PRD's agent gateway "holds outbound agent connections, pushes jobs, receives logs and metrics" over
"mTLS over WebSocket". What should the first agent use?

## Decision

Phase 0 agents make ordinary outbound HTTPS calls to `/v1/agent/*`: claim a job (the control plane may hold
the call open while it waits for one), renew its lease, report its outcome. Each call carries the agent's
token. The messages are typed in `weft_contracts::agent`, so the WebSocket gateway, when it lands, carries
the same types and the agent's job loop does not change.

## Why

- The safety of the protocol lives in the leases (`specs/tla/JobLease.tla`), not in the transport: a job is
  accepted only from the agent holding a live lease, so a dropped call or connection costs time, never
  correctness. HTTPS calls are enough to prove the deploy loop end to end now.
- A report may come twice, its first answer lost, and the second is taken from the server the job ended under, which
  the job keeps (`Lease.ended_by`, since 21 December 2026; before, any server that had worked on it was believed). A job
  finished under the release before names no server, so its report coming again after the control plane was upgraded is
  refused with a conflict. That does no harm: the control plane that took the first one applied it, as it answers the
  requests it has before it stops, and the server goes on to its next job. It leaves out only what it does once a report
  is taken, sending that build to the team's bucket; another server that needs it builds it from its commit.
- Outbound-only and firewall-friendly, like the WebSocket will be, with no extra dependencies on either side.

## What this leaves for later (tracked here until done)

- Streaming build logs to `cli logs --tail` needs a push channel: the WebSocket gateway. Until then the agent
  sends what its apps print every second (decision 0043).
- The control plane holding the claim open landed in decision 0043: a deploy, a promote or a domain reaches a
  waiting server in milliseconds, over these same calls. A WebSocket would now save the requests, not the wait.
- Per-server identity: each server's agent has a key of its own since decision 0041, signed by the control plane
  and carried by the install script; `WEFT_AGENT_TOKEN` stays as the operator's. mTLS is still to come.
