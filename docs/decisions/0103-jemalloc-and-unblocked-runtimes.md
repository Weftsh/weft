# 0103: jemalloc, and nothing that waits on a runtime's threads

Date: 2026-12-07. Status: accepted.

## Question

Weft has to hold up as it grows: one control plane for every team, and on each server one router in front of every
app. Both are Tokio programs on the multi-threaded runtime (`#[tokio::main]` with `rt-multi-thread`: a worker per
processor), so they scale with the machine only while no worker is held up. Two things can hold one up: the memory
allocator, which every request calls many times, and a call that waits (a file, a lock held across a reload, a hash
of 100 MB) made on a worker rather than beside it. Which allocator, and what has to move?

## Decision

- **The control plane, the router and the agent allocate with jemalloc** (`tikv-jemallocator` as the
  `#[global_allocator]` in each `main.rs`). Releases are static musl binaries (decision 0060), and musl's allocator
  serializes threads behind one lock; jemalloc gives each thread a cache of its own and spreads them over many
  arenas. The CLI, which runs for a moment, keeps the system's.
- **On arm64 it is built for 64 KiB pages** (`JEMALLOC_SYS_WITH_LG_PAGE=16` in the Release workflow). jemalloc is built
  for one page size and cannot start on a kernel with larger pages; arm64 servers run kernels with 4, 16 or
  64 KiB pages, and 64 KiB works on all three. x86-64 has 4 KiB pages only.
- **A router's request never waits on a reload of `routes.json` or `upstreams.json`.** Each look at them is a `stat`
  and the clone of an `Arc` (`bins/router/src/watched.rs`); a change is read and parsed by one caller at a time,
  outside the lock the others read through, and they carry on with the contents before it until it is in. Before,
  every request took one global mutex several times, and a reload (the agent rewrites the file whenever the table
  changes) parsed the table and compiled every project's firewall while every other request waited. Choosing a
  replica keeps a small lock of its own, so a load report is still one moment: it sees each request in flight, or
  upstreams read after it (decision 0035).
- **What writes files runs beside the workers.** The router's load report, once a second (`load.json`, the access
  log's minutes, the two weeks of minutes kept), runs on `spawn_blocking`; so does the control plane's hash of a
  folder upload it holds (up to 100 MB, decision 0096). Every call through `ureq` already did (S3, Stripe, GitHub, the
  clouds, Cloudflare, Route 53, Vercel, Web Risk, PostHog).
- **A call on the blocking pool has a time limit.** PostHog's had none: a PostHog that took a batch and never
  answered would have held a thread of the pool per operation until the pool (512 threads) was spent, and S3 and
  GitHub calls with it. It gives up after ten seconds now; every other adapter already had a limit of its own.
- **Left as they are, said here so nobody is surprised:** a router still `stat`s the two files on each look (a
  cached inode, a microsecond, no disk read), reads a build's `deploy.json` the first time each revision is asked for
  (then cached), and checks a static file with `stat` before it opens it through `tokio::fs`. Clippy's
  `await_holding_lock`, on by default and denied by the gates, keeps a std lock from being held across an `.await`.

## Measured

On this sandbox's four processors, release builds as shipped (static musl, `x86_64-unknown-linux-musl`), each pair
run alternately, 40,000 requests 64 at a time through `tools/bench/http.mjs`, against the e2e stack:

| What | System allocator | jemalloc |
| --- | --- | --- |
| Router, a static site | 17,476 and 17,583 req/s, 5.9 s of CPU | 23,834 and 21,988 req/s, 3.8 to 4.1 s of CPU |
| Router, through an app | 13,028 and 13,434 req/s, 4.4 s of CPU | 17,422 and 18,200 req/s, 2.7 to 2.8 s of CPU |
| Router's resident memory after both | 11 to 12 MB | 22 MB |
| Control plane, `GET /v1/projects` (20 projects, in memory) | 2,812 and 3,053 req/s, 38 to 42 s of CPU | 12,040 and 12,021 req/s, 11 s of CPU |
| Control plane's peak memory | 93 to 94 MB | 87 MB |

CPU is the process's own (`/proc/<pid>/stat`), over each run of 42,000 requests. The node client sets the ceiling on
requests a second for the router; its CPU a request is the clearer figure. A request on its own is no faster or
slower either way (p50 0.2 to 0.6 ms through the client, in both).

## Consequences

- A router costs about 10 MB more of a server's memory, once per server, for a third less CPU a request; the
  control plane answers about four times as many requests a second on the same machine.
- `tikv-jemalloc-sys` builds jemalloc from C with the target's compiler and `make`: more work for a cold build, none
  for a warm one, whose dependencies come from the cache. Both crates are MIT or Apache-2.0, which `cargo deny`
  already allows.
- A change that adds a file read, a process or a long computation to a request's path, or to a loop on the runtime,
  puts it on `spawn_blocking` (or `tokio::fs`) from the start; `bins/router/src/whole.rs` is the router's helper for a
  file written whole.
