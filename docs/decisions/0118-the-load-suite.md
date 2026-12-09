# 0118: The load suite holds the PRD's targets on real binaries, with a client of our own in place of k6

Date: 2026-12-07. Status: accepted.

## Question

The PRD's success metrics name three numbers a server must keep: the router's overhead on warm requests under 10 ms
at the 95th percentile, a wake from frozen under 2 s at the 95th percentile, and the agent under 50 MB of resident
memory. Its testing strategy asks for load tests and benchmarks of exactly these ("router overhead, wake storms,
agent memory"), nightly and before a release, with k6 and criterion. Nothing measured them. How are they measured
and held, and with what?

## Decision

- **One script, `tools/load-test.sh`, run as the upgrade test is** (decision 0116): this tree built as a release,
  optimised as servers run it, and run as a server runs it (a control plane, an agent and a router, the real
  binaries), with a static site and several apps deployed through the CLI. It carries out
  `specs/features/targets.feature` (`@load`), says each step as it holds, and fails on the first that does not. The
  features runner leaves `@load` to it, and a test holds the scenario's steps to what the script says, word for word.
  - **The router's overhead**: an app (a Python server keeping its connections alive) asked at its own address and
    through the router by its name, 2000 requests one at a time and 2000 sixteen at a time, on kept-alive
    connections after 200 that are not timed. The overhead is the 95th percentile through the router less the 95th
    percentile asked directly, under 10 ms at both; the static site's own 95th percentile is under 10 ms too, since
    there the router is all there is.
  - **A wake storm**: the app set to freeze after a minute; each time the router has it frozen (its `load.json`),
    fifty visitors at once, each on a connection of its own, three times. Every one must be answered by the app, and
    the 95th percentile of all 150 must be under 2 s. A wake here is a cold start of the app: CRIU's restore
    (decision 0052) is faster where a server has it.
  - **The agent's memory**: its peak resident set (`VmHWM`) over the whole run, its builds and the storms included,
    under 50 MB, while it serves every app. The router's peak is reported beside it.
  - What it measured is written to `target/load-test/results.json`, each run's quantiles with it.
- **`weft-load`, a client of our own, in place of k6.** A small crate (`crates/load`, layer `tool`) on hyper, which
  the router already uses: latency runs on kept-alive connections at a set concurrency after a warm-up, and storms
  of requests started together on fresh connections, each timed to the end of its body and checked for the text the
  app answers with. k6 is a Go binary fetched from outside, which this repository runs nothing of, and its scripts
  are JavaScript that would time Weft through a runtime of its own; the numbers asked for are three quantiles and a
  count, which a hundred lines of Rust give, tested with the rest.
- **No criterion benchmarks.** The targets are end to end: what a visitor waits for through the real router, a wake
  as the agent and router do it together, an agent's memory over a day's work. Microbenchmarks of functions measure
  none of them, and every run of clippy over all targets would build criterion for nothing. A function whose speed
  matters on its own gets a benchmark when it does.
- **On demand, in the heavy suites** (decision 0114): `tools/load-test.sh` by hand, and the heavy workflow's `load`
  job on GitHub's runner, which keeps the run's results as an artifact. Never on a push: it builds optimised and
  waits minutes for an app to freeze.

## What it found, and measured

Its first runs found two faults in the router, each fixed with a test that failed for its reason first:

- **Nagle's algorithm on every connection.** A proxied answer leaves in two writes, its head and then its body as the
  app sends it; with Nagle's algorithm on, the body waited for the visitor's acknowledgement of the head, which a
  visitor delays by up to 40 ms. Asked through the router, an app that answered in 0.14 ms at the 95th percentile
  took 41 ms. The router now turns it off (`TCP_NODELAY`) on every connection it takes and makes: visitors', apps',
  and other routers'. A static file, written whole, never waited.
- **A wake storm's stale replica.** A frozen app's held requests are let go together when it wakes. One of them read
  the upstreams.json that named the new replica, and those that looked while it read were handed the contents
  before (by design, so no request waited on a reload): no replica, answered "This app is starting" (503), or,
  where the router had not read the file since the app froze, the replica stopped as it froze, a refused
  connection (502). One visitor in fifty met one or the other. A request choosing a replica now waits for a change
  being read, which is one small file's read. The router's log says why it answered any 502.

Then, in the cloud sandbox (a few processors shared with other work), with the defaults (eight apps, three storms,
2000 requests per latency run), on 7 December 2026:

| Target | PRD | Measured |
| --- | --- | --- |
| Router overhead, 95th percentile, one at a time | < 10 ms | 0.16 ms (direct 0.14 ms, routed 0.31 ms) |
| Router overhead, 95th percentile, sixteen at a time | < 10 ms | 0.71 ms (direct 5.27 ms, routed 5.98 ms) |
| Static site, 95th percentile | < 10 ms | 0.29 ms |
| Wake from frozen, 95th percentile of 150 visitors | < 2 s | 817 ms, every visitor answered by the app (a cold start: CRIU cannot run here) |
| Agent's peak resident memory, serving nine apps and a site | < 50 MB | 11 MB (the router's: 16 MB) |

On GitHub's runner (`ubuntu-latest`, four processors, the heavy workflow's `load` job, run 48289996055 on 9 December
2026, the same defaults), as the runner's own user, so apps ran as plain processes and every wake was a cold start:

| Target | PRD | Measured on the runner |
| --- | --- | --- |
| Router overhead, 95th percentile, one at a time | < 10 ms | 0.13 ms (direct 0.10 ms, routed 0.23 ms) |
| Router overhead, 95th percentile, sixteen at a time | < 10 ms | 0.78 ms (direct 2.97 ms, routed 3.75 ms) |
| Static site, 95th percentile | < 10 ms | 0.23 ms |
| Wake from frozen, 95th percentile of 150 visitors | < 2 s | 658 ms, every visitor answered by the app |
| Agent's peak resident memory, serving nine apps and a site | < 50 MB | 11 MB (the router's: 17 MB) |

## Consequences

- A change that makes the router slower, a wake slower or the agent bigger fails the suite before a release, where
  until now nothing would have said so.
- The numbers are a shared runner's or a sandbox's, not a dedicated server's: the targets hold there with room, or
  the suite says by how much they do not. A failure is read from `results.json` and the logs it keeps, and is fixed
  like any other red gate, never by moving a target, which is the PRD's.
- `LOAD_APPS`, `LOAD_ROUNDS` and `LOAD_REQUESTS` make a run larger by hand; the targets stay as they are.
