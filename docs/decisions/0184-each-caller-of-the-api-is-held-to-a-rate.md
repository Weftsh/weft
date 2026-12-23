# 0184: Each caller of the API is held to a rate

Date: 2026-12-11. Status: accepted. Adds to decisions 0030 (agent tokens), 0031 (idempotency keys, kept apart by
caller), 0056 (the router's rate limit, whose count this reuses), 0057 (apps' own keys and background jobs) and 0088
(the daily allowances of projects and servers).

## Question

Nothing held a caller of the control plane's API to a rate (the threat model's gap 20). On a control plane many teams
share, one member's script in a loop, one leaked token, one runaway agent or one app gone wrong could take every
request the control plane and its Postgres can answer, and every other team's dashboard, CLI and agents would wait
behind it. The daily allowances (0088) count projects and servers made, not requests.

## Decision

Each caller is held to a rate the moment the control plane knows who it is, before anything it asked for runs: after
its token, session or app key is checked (`auth::require_token`, ahead of idempotency, analytics and scopes), and for
a server's agent after its key and its call's signature are (`agent_caller::require_agent`).

- **A person or an agent token**: a member (all their sessions and personal tokens together) or one agent token, by
  `Caller::identity`, as idempotency keys are kept apart (0031). `WEFT_API_LIMIT`, by default 1,200 requests a minute.
- **A team**: its members and agent tokens together, so a team that makes a hundred agent tokens does not get a
  hundred rates. `WEFT_TEAM_API_LIMIT`, by default 6,000 a minute. A caller is counted before its team, so one that has
  used up its own share never spends its team's.
- **An app's own key**: one environment of one project (0057), which queues jobs and signs blob URLs at its visitors'
  pace, not a person's. `WEFT_APP_API_LIMIT`, by default 6,000 a minute. It is not counted with its team's people: a
  busy app does not hold back the people who run it, nor they it.
- **A server's agent**, by the server its key names. `WEFT_SERVER_API_LIMIT`, by default 6,000 a minute.

Each is a number of requests in a number of seconds (`1200/60`), or `off`; a value that is neither stops the control
plane as it starts, naming the setting. It says what it takes as it starts. Each is counted as the router counts a
project's visitors (0056): GCRA, one due time a key, the whole count at once and then one more each `seconds /
requests`. The domain's `RateCounts` holds those due times for both, at most 100,000 keys, forgetting those that owe
least past that.

A request past its rate is answered 429 `rate_limited`, with `Retry-After` in whole seconds, rounded up, and a message
that says whose rate it was, what that rate is and how long to wait; the CLI exits 9. Nothing it asked for runs, and it
is not kept as an idempotent answer (the count is outside that layer). An MCP tool call goes through the same API in
the control plane, so it is counted as its token is; MCP's own messages (`initialize`, `tools/list`) are not.

A server's agent that is answered 429 waits as long as `Retry-After` says and sends the call again, signed afresh, until
it would have waited a minute in all (`bins/agent/src/client_again.rs`): nothing a refused call asked for ran, so
sending it again is safe, and a delivery's report held back this way is not lost, which would have had its job
delivered twice once its lease ran out.

The operator's token is never counted: whoever holds it holds the control plane. Nor is the operator's agent token.

Nothing is counted for a request the control plane cannot tie to a caller (a token it does not know, a sign-in page,
an OAuth step, a signed webhook): counting those by address would count everyone behind one proxy as one, and the
control plane does not know which proxy to believe. Such a request costs one lookup by digest; a flood of them is for
what sits in front of the control plane.

### Why these numbers

The busiest callers Weft has are the dashboard, the agent and an app's jobs. A dashboard tab reloads what it shows every
2 to 3 seconds (`deployments.tsx`, `projects-page.tsx`), a few requests each time. An agent's loops call once a second
or less (`held.rs`, `EVERY`), and it claims builds in bursts of four and then once each 250 ms (`LEAST_BETWEEN_CLAIMS`)
while work is waiting. Each background job it delivers costs one report and at most one claim (a claim that finds
nothing is held, or waits a second), so a server delivers about 45 quick jobs a second before its calls wait their turn,
and they wait rather than fail. A person or agent token at 20 requests a second, and a team, an app and a server at 100,
are many times what any of them does in use, and each bounds what one caller can take from a shared control plane. A
self-hosted control plane's operator raises or lowers any of them, or turns it off.

### Why no model

Each control plane counts its own callers, under one lock: no two processes act on the same count. Within one, every
take reads and writes its key's due time in one step under that lock. Two tests send a caller's whole burst and more
at once, from threads and through the HTTP router, and count exactly its burst let through; both fail with the read and
the write taken apart (checked by doing so).

## What this leaves

- **Several control planes count apart.** A caller whose requests are spread across N control planes is held to N
  times its rate. A shared count would cost a write to Postgres for every request.
- **Requests with no caller are not counted** (above).
- **The limits are per control plane, not per team's plan.** A team that needs more is given more by the operator for
  everyone, not alone.
- **The CLI, the MCP server and `@weftsh/app` do not wait and send again**: they say how long to wait (the CLI exits 9),
  for the script, agent or app to decide.
- **An agent's calls held back together wake together.** Each waits the whole seconds it was told, so a burst's
  waiting calls ask again at once and all but the first are held back again: in a hand run (flow 185) an agent held to
  30 a minute while delivering 30 jobs was refused 189 times for 57 calls answered, each refusal costing the control plane
  a read of the server's key and a signature check, nothing after them. Every call was answered within its minute; waits
  spread at random would cost fewer refusals.

Changed 21 December 2026: a rate does not bound what is left behind. A deploy or a command waits in the job queue until
a server takes it, and a team with no server had no end to them: every claim of every other team's servers read them
all. A project now has at most 100 deploys and commands waiting or running (`MOST_WAITING_JOBS`), counted as each is
queued, under a lock of the project's; one more is refused, 409 `conflict`, before it is a deployment, and a push is
answered as one that builds nothing, with why in the team's activity. Rebuilds and prebuilds are Weft's own, one for
what needs it, and are not counted. A claim reads the jobs of its own team's projects alone, and passes over one it
cannot read rather than stop there.
