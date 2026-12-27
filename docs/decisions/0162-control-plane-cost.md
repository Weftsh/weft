# 0162: The control plane's cost for each server is measured on real binaries and held under $0.25 a month

Date: 2026-12-09. Status: accepted.

## Question

The PRD's success metrics: "Our control-plane cost per connected server < $0.25/month", and its risks: "$3–5 per
server is thin revenue … Control-plane cost target under $0.25 per server per month". Nothing measured it. What does
a connected server cost the control plane, how is it measured, and what holds it?

## Decision

- **One script, `tools/cost-test.sh`, run as the load test is** (decision 0118): this tree built as a release and run
  as the hosted control plane runs it, on Postgres (a throwaway server, with `pg_stat_statements` where the server has
  it), with forty servers connected, each a real agent and a real router serving an app of its own that prints a line
  for each request. Once every app answers, a visitor asks each one once a second; after 90 seconds to settle, for ten
  minutes, it measures what the control plane and Postgres used. It carries out `specs/features/cost.feature`
  (`@cost`), says each step as it holds, and fails on the first that does not; the features runner leaves `@cost` to
  it, and a test holds the scenario's steps to what the script says, word for word.
  - **What is measured**: processor time from `/proc`, the control plane's own and the postmaster's with every child's
    (ended ones included); the control plane's peak resident memory (`VmHWM`), whatever the run did, its deploys
    included; Postgres's proportional share of memory (PSS) at the end; the database's size and its transactions.
  - **How it is priced, pessimistically**: as if the control plane ran alone on a DigitalOcean Basic droplet ($24 a
    month for 2 vCPUs and 4 GB) and Postgres on a high-availability pair of DigitalOcean's managed Postgres ($60 a
    month for 1 vCPU and 2 GiB with its standby, storage $0.21 a GiB a month). Each machine is charged in full for the
    share of its processors used and again, in full, for the share of its memory used, and divided among only these
    forty servers, where on a larger control plane the memory every process holds whatever the number of servers is
    shared among more of them.
  - **The servers are busy**: each sends its minutes and its log lines every turn, as a server with visitors does. An
    idle one sends less.
  - What it measured is written to `target/cost-test/results.json`, with the 25 statements Postgres spent longest on
    (`statements.tsv`).
- **On demand, in the heavy suites** (decision 0114): by hand, and the heavy workflow's `cost` job on GitHub's runner,
  which keeps the results as an artifact. Never on a push: it builds optimised and runs for a quarter of an hour.

## What it found, and measured

Its first run passed at forty servers, $0.2303 a server a month, but at four it had been $0.57 a server (Postgres's
memory, fixed, shared among four) and its numbers grew faster than the servers did: from 288 transactions a minute for
each server at four servers to 782 at forty. A server's routing table, which each server asks for two or three times a
minute (its sync, and its held claim, decision 0043), read the revisions and the alias of every project of its team one
project at a time, and then every placement, custom domain and bypass token of every team. So each table cost more the
more projects its team had, and every team's tables more with every other team's: 112,000 revision reads and 112,400
alias reads in ten minutes, nearly six in ten of the statements Postgres ran.

The stores now answer for a list of projects at once, each in one query on Postgres (`DeploymentStore::routed`, the
revision production serves and the newest ready revision of each branch from a partial index of ready revisions by
branch, migration 0062; `ServerStore::placements_of`; `DomainStore::of_projects`; `BypassStore::of_projects`), and a
table is the same few reads whatever the team's size and however many teams there are. Its contents are unchanged.

In the cloud sandbox (a few processors shared with other work), forty servers, ten minutes, on 9 December 2026:

| | Before | After |
| --- | --- | --- |
| Control plane, processor | 7.2% of a core | 3.9% of a core |
| Control plane, peak memory | 230 MB | 223 MB |
| Postgres, processor | 8.0% of a core | 4.7% of a core |
| Postgres, memory (PSS) | 76 MB | 77 MB |
| Database | 17 MB | 17 MB |
| Statements Postgres ran | 392,885 | 173,255 |
| Transactions a minute, for each server | 782 | 236 |
| **A server a month** | **$0.2303** | **$0.1715** (PRD: under $0.25) |

Every one of the 27,640 visits in each run was answered by its app.

On GitHub's runner, the suite's first run from the heavy workflow (`-f suites=cost`, run 48272876544, the same day)
passed at $0.1761 a server a month: the control plane at 3.89% of a core and 223 MB at its peak, Postgres at 4.49%,
88 MB and 17 MB stored, 234.6 transactions a minute for each server, and all 27,640 visits answered by their own apps.

What is left is mostly each server's own: a busy server sends its log lines every second (decision 0043), which is a
project lookup, the lines and the trim to the newest 5,000 in one transaction, and its claims and heartbeats. Those grow
with the servers, not faster, and the memory both processes hold whatever the number of servers is shared among more of
them on a larger control plane, so the cost of each server falls as servers are added.

## Consequences

- A change that makes a connected server cost the control plane more (a read per project, a write per second, a table
  of every team's rows) fails the suite before a release, where until now nothing would have said so.
- A read a server makes every few seconds answers for its team's projects in one query, never one per project and never
  across every team: the routing table is held to it, and a new read for it gets a store method that takes the list.

  Changed 21 December 2026: the parts of the table added since read every team's moves, spreads, takedowns and custom
  domains again, and so did an agent's claim of background jobs and its word on its apps, so what one team added was
  read back for every server of every other team each time. Each of these reads takes
  the team or its projects now (`MoveStore::moving_in` and `last_off`, `AbuseStore::taken_down_of`, `spreads_of`,
  `placements_of`), the forwarding of domains whose production moved off a server in one query where it was one for each
  server. What holds it is no longer only the cost suite: the fakes count each read of a whole table, and a test finds
  none in what an agent asks every few seconds; and ast-grep's `every-teams-rows-for-one` refuses such a read.

  Changed 27 December 2026: that rule named nine places, and the same mistake was mended three times outside them. It
  reads every file of the application and the control plane now, tests apart. A read that is meant for every team, as a
  pass on a timer makes, says why on the line before it. It refuses the call and not its `.await`, so a read that is
  handed on, bound first or put in a `try_join!` is refused too.

  Changed 22 December 2026: a claim that names a build its server lacks (decision 0036) read every team's placements,
  moves and spreads where it first had to place a production placed nowhere, and again with each claim while that fitted
  nowhere. It reads the project's own placements first, and the team's room from the team's own rows. A claim now reads
  every team's only while a deploy of its own team waits to be built, to find its app a server.
- The numbers are a shared runner's or a sandbox's, and the prices DigitalOcean's list prices on this date. A failure is
  read from `results.json` and `statements.tsv` and fixed like any other red gate, never by moving the target, which is
  the PRD's. `COST_SERVERS`, `COST_MINUTES` and `COST_SETTLE_SECONDS` make a run larger by hand.
