# 0054: Request and resource metrics are per-minute summaries, kept a day

Date: 2026-12-03. Status: accepted.

## Question

The PRD promises "streaming logs, request and resource metrics" in v1, and "per-app CPU, memory and bandwidth
shown to customers for their own capacity planning, not billed". Its autoscaler's load signals are "request rate and
latency at the router, CPU, memory". Someone running an app (or an agent looking after it) wants to know how many
requests it answered, how many failed, how fast, what it sent, and what it used. What is measured, where, and what
does the control plane keep?

## Decision

- **The router counts each app's requests by the minute**: how many, by status class (`2xx`, `3xx`, `4xx`, `5xx`;
  a `1xx`, a WebSocket's upgrade, counts with `2xx`), how long until the answer's head was ready (p50 and p95,
  from a histogram whose buckets are a sixteenth of a power of two apart, so a quantile is within a
  thirty-second, about 3%, of the truth), and the bytes of the answers' bodies: a body's length when it is
  known, counted as its head goes (wrapping it to count would lose its `Content-Length`), and a streamed body's
  bytes as they are sent. Every answer for a build's host counts: a file, a redirect, a function, the app's. A request
  for a host no app answers counts for nobody. The router writes the minute in progress and the four before it in
  its load report beside the agent (`load.json`, decision 0035), every second.
- **The agent adds what each app used** in that minute: the CPU time its processes used since its last turn, and
  the most memory they held when it looked, as its runtime reads them (`Runtime::usage`): a container's cgroup
  (`cpu.stat` and `memory.current` on cgroup v2, `cpuacct.usage` and `memory.usage_in_bytes` on v1), which counts
  the page cache the app's files fill as well; a plain process's `/proc` (its resident set, and CPU time read in
  `USER_HZ` ticks of 10 ms). A runtime that cannot tell says nothing: containers made by an agent that is not
  root have no cgroup to read. Since 24 December 2026 it also sends the app's fullest instance: of its processes, the one
  nearest its own limit when it looked, with the memory that one used without the file cache the kernel can take back,
  and the limit (`Runtime::held_to`), so a person sees whether the figure may go down or must go up (decision 0257).
- **The agent sends a minute each time it changes**, on its turn (at least every 20 seconds), so the minute in
  progress is seen as it goes; the control plane keeps one row per app, server and minute, the last sent. Without
  a fresh report from the router (decision 0035) it sends nothing, since a minute's requests are not known, and
  keeps what the apps used for when they are; a minute the control plane did not take is sent again next turn.
  Since the control plane keeps the last sent, a router started again (an update, a new certificate) would make
  the minutes it had counted read as nothing, and the one in progress start again from nought: a router starting
  reads the last report beside the agent, its predecessor's, at most a second old, and adds what that one counted
  to what it counts in each minute of its own reports. A router stopped as systemd stops it (SIGTERM, on every
  restart) takes no new connection, gives what is in flight up to five seconds to be answered (`stopping::DRAIN`),
  and writes a last report before it goes, so a restart loses no request; one killed outright loses those of its
  last second.
- **Read with `metrics.get`** (`weft metrics <project>`, the MCP tool `get_metrics`): the project's minutes, its
  deployments' summed, or one deployment's (`--deployment`), the last hour unless asked for more, oldest first.
  Counts, bytes, CPU and memory add up across deployments and servers; a minute's p50 and p95 are the highest of
  theirs, which is exact for an app on one server (every app in v1, decision 0024). It says the fullest instance of the
  deployment production serves now, that of the others routed now, and when: nothing of what is routed no more, whose
  figures would say nothing of what runs, and nothing where no server measured one.
- **Shown on the project's Metrics tab** in the dashboard: five figures for the period (requests and the bytes
  sent, the share answered 5xx, the slowest minute's p95, the newest memory over the fullest instance and its limit,
  the CPU used), requests per bar
  stacked by how they were answered over the slowest answers' p95, on one time axis (two charts, never two
  scales on one), and every minute in a table, over the last hour, six hours or day (60, 72 or 96 bars), read
  again every 20 seconds. Its colours are checked for colour-blind separation and contrast in both themes.
- **Kept a day**: rows older than 24 hours by the control plane's clock are deleted as new ones are written
  (`KEPT_METRIC_MINUTES`), with any dated more than five minutes ahead of it, which are not taken either.
  (Changed 21 December 2026: it was 24 hours before the project's newest minute, whose time a server says, so one
  minute dated a year ahead deleted the project's and every true one that followed.) An agent whose server's clock is
  out dates each minute it sends by the control plane's, which it knows from each answer (decision 0181), moved by whole
  minutes and by the same number until the clock is changed, so a minute sent again as it goes on is the same minute.

## Why

A minute's summary of an app is a few numbers, which is what the PRD lets the control plane hold ("summaries
and health only"). Counting in the router sees every request, frozen apps' wakes and static files included,
without touching the app. Sending the minute in progress costs one small request per turn and shows a deploy's
effect within seconds rather than a minute later.

## Where this differs from the PRD

The PRD has full metrics fetched from the customer's router over a signed URL; this keeps only per-minute
summaries in the control plane, a day of them, and nothing finer. Longer history (hourly, for weeks) and the
router's own detailed view are left for later, with logs' move there (decisions 0008 and 0053).

## What this leaves for later

- Hourly summaries kept for weeks.
- Metrics per route or path, and slowest requests.
- The autoscaler reading these instead of the router's in-flight peaks.
