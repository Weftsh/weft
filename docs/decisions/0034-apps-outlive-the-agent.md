# 0034: Apps keep serving while the agent restarts

Date: 2026-12-02. Status: accepted.

## Question

The PRD's acceptance list says "Upgrading from N-1 to N keeps every app serving". An end-to-end run found that
an agent stopped cleanly (`TERM`, as systemd sends on a restart or upgrade) stopped every app it ran, so each
upgrade took every app on the server down until the new agent started them again. Who owns an app's processes
while the agent restarts?

## Decision

- **A stopping agent hands its apps over** (`Runtime::hand_over`): it finishes the job under way and exits,
  and its apps keep running. The router keeps serving them from the upstreams it already has.
- **The next agent takes them over.** The process runtime records each process's group and a fingerprint of
  what it was started as (command, folder, environment; a hash that stays the same across agent builds). A new
  runtime in the same folder adopts every recorded process still running as its own (checked through `/proc`),
  keeps it when asked to start it the same way, and replaces it otherwise; the agent's first reconcile stops
  any it no longer wants. A crashed agent's apps are taken over the same way.
- **The agent remembers what it needs to carry on** (`apps.json`): each web process's port, and how far each
  process's output reached the control plane, so no log line is sent twice or lost.
- **systemd signals the agent alone** (`KillMode=process` in its unit): the default would kill every process
  the agent started, whatever the agent did.
- **The router is sent only what runs** (amended 10 December 2026). A port remembered in `apps.json` is sent to
  the router only while the runtime lists its process running: a hand run found that after a restart of the
  whole stack, whose apps went with it, the router sent requests to ports nothing listened on and answered 502 until
  the agent had started each again. As it starts, before its runtime exists, the agent leaves out every address
  it sent that refuses a connection within 200 ms (6 ms after the agent was started, in the hand run), then
  sends what its runtime lists running once that runtime is up (0.6 s); afterwards it leaves out a
  process that exits until it runs again, and keeps its port, so one the runtime could not list for a moment comes
  back as it was. A request for an app with no replica waits for one as it would for a wake (two seconds for a
  browser, then a page that reloads itself; thirty for anything else, then a retryable 503); an uptime check is
  answered at once. A request the router sends on before the agent's first step is still answered 502.
- **A runtime that cannot say what runs is never taken for one that runs nothing** (changed 21 December 2026).
  `Runtime::processes` fails when the engine's listing does, or the runtime service (0132) does not answer: a server
  short of memory for a moment, a service starting again for longer than its caller waits. It answered an empty list,
  or every process as exited, and in that same turn the agent took every app out of service, stopped each and started
  it again on another port. Now the turn leaves every app as it is, and says so once until the runtime answers. A
  freeze, or a stop for a full disk, is refused rather than recorded of an app that may run on; no build is removed and
  no caller port taken back; a move is told neither that the app runs nor that it stopped; and no log line is sent
  twice. A frozen app is woken all the same: its freeze left nothing of it running. An agent's own runtime that cannot
  list what is there as it starts, in five tries over a second, does not start.

## Why

- An upgrade is the most common restart, and it must cost nothing: 200 requests through a restart on the last
  run all answered, from the same process.
- Containers, the production runtime to come, outlive their agent by design; the process runtime now behaves
  the same, so the agent's code does not depend on which runtime it has.

## What this leaves for later

- Stopping Weft on a server for good (uninstall) must now stop the apps itself: the uninstall script, when it
  exists, stops the router, the agent and every process recorded under `/var/lib/weft`.
