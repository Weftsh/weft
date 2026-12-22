# 0099: Full metrics are kept by each server's router, 14 days, and read with a grant

Date: 2026-12-06. Status: accepted.

## Question

The PRD's operating model: "The control plane receives health, summaries and events only. When someone opens full
logs or metrics, the browser fetches them from the customer's own router over a short-lived signed URL." Logs do this
(decision 0085). Metrics did not: the control plane keeps a day of per-minute summaries (decision 0054), and nothing
reaches further back or says which routes were busy or slow. What does a server keep, and how is it read?

## Decision

- **The router keeps each project's minutes on its server, 14 days of them** (`<data>/metrics/<project>/<day>.jsonl`,
  one file per day, a line per deployment and minute): its requests by how they were answered, the bytes it sent, its
  latencies as the histogram the router counts them in (so a quantile over hours is as good as over a minute), its
  routes, and its slowest requests. A minute is written once it has been over for a minute (a long answer's bytes
  are counted in the minute its head went), and the minutes not yet written are read from memory, so the view is
  live. Files older than 14 days are removed, and a project's oldest days go first past 64 MB. A router stopping
  (SIGTERM, as systemd stops it on every restart) writes every minute it counted, the one in progress too, each line
  marked with the router that wrote it, so the next router's line for the rest of that minute is counted beside it,
  not taken for the same count.
  Changed 21 December 2026: a request's method is kept to 20 characters, and today's file takes no more lines once it
  holds a project's 64 MB by itself. A visitor chooses the method, and an unbounded one filled a server's disk.
  Changed 22 December 2026: a minute whose line could not be written, on a full disk, stays in memory and is tried again
  each minute, for 15 of them; it was marked kept before the write, and lost with it.
- **A route is a request's path with what looks like an id in it made `:id`**: a segment of digits, a UUID, a hex
  string of 16 or more, or one longer than 40 characters; never its query, which carries tokens. A minute keeps its
  20 busiest routes and adds the rest up as `(other)`; while it is counted, a minute holds 100 routes at most, the
  rest counted as `(other)` too, so a scan of random paths cannot fill the server's memory.
- **The five slowest requests of each minute are kept** with their method, path (no query), status, deployment and
  how long their head took.
- **Read at `/.weft/metrics?grant=…&minutes=N`** on any host the server routes for the project, to a grant the
  control plane signs (`metrics-grant`, the shape of a whole log's grant with its own `kind`, so neither is read as
  the other), good for five minutes. It answers JSON: the period's points (a step of 1, 5, 15 or 60 minutes, whichever
  is the smallest that gives 360 points or fewer), its 50 busiest routes with their p50 and p95, and its 20 slowest
  requests. `minutes` is 1 to 20160 (14 days), a day if left out. Anything else gets the 404 a project with no app
  here gets. The answer carries `Access-Control-Allow-Origin: *`, so the dashboard reads it from the browser: the grant
  in its address is all it needs, it sends no cookie, and anyone holding the link could read it anyway.
- **`metrics.full`** (`weft metrics <project> --full`, the MCP tool `get_full_metrics`) answers a link for each of
  the team's servers that serves one of the project's apps, as `logs.whole` does. `weft metrics --full` reads them
  all and adds them up (counts and bytes add; a point's or route's p50 and p95 are the highest of the servers', exact
  for an app on one server), and prints the period's totals, its busiest routes and its slowest requests; with
  `--json`, the links and what it read from them, added up.
- **The dashboard's Metrics tab** reads them when a member looks back over 7 or 14 days, which the control plane does
  not keep, and for every period the busiest routes and slowest requests below its charts. It asks the control plane
  for the links, fetches each from the browser, and adds them up as the CLI does. A server it cannot reach is named,
  and the rest are shown. The control plane's minutes still draw the hour, six hours and day, with what the apps held
  of their server, which the router does not count.

## Why

A minute's few numbers, its routes and five requests are small enough for a server to keep for weeks, and the router
already counts every request in a histogram. Keeping them where they are counted is the PRD's split: the control plane
holds a day of summaries for its charts and the autoscaler; the detail stays on the customer's server and goes from
there to whoever asked, never through the control plane. Grants and links work as whole logs' do, so there is one way
to reach a server's own data.

## What this does not do

- CPU and memory stay a day long, in the control plane: the agent measures them, and the router keeps what it counts.
- A server keeps what its own router counted: an app that moved keeps its earlier minutes on the server it left, and a
  link goes only to the servers that serve the project now.
