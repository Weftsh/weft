# 0005: Apps run behind a Runtime port; plain processes first, containerd next

Date: 2026-12-02. Status: accepted; containers are runc's, not containerd's (decision 0047).

## Question

The PRD runs `web` and `worker` processes as containers on containerd, with per-app CPU and memory limits,
and freezes idle ones with CRIU. Weft so far serves only static builds. What comes first?

## Decision

A `Runtime` port (`weft_ports::Runtime`): start a process by id, stop it, list what runs. The agent decides
what should run (the services of every revision the routing table points at) and the runtime only does as
told, so the supervision logic is written once for every runtime. Its contract in `weft-testkit` is what
every runtime passes.

The first adapter runs plain processes (`weft_adapter_process::ProcessRuntime`): `sh -c` in a process group,
a clean environment (the project's variables, and of the agent's own only `PATH`, `HOME`, `LANG`,
`TMPDIR`, and the proxy and CA settings a server may need to reach the internet), output to a log. Builds
start the same way, so the agent's token never reaches a repository's commands or its dependencies' install
scripts. It is the runtime for laptops (macOS has no containerd) and for the
behaviour tests. The containerd adapter comes next and passes the same contract.

## Why

- What makes an app work (a PORT, waiting until it listens, routing traffic to it, stopping revisions
  nothing routes to, saying why a start failed) does not depend on the runtime. Building it first against
  processes proves it end to end today, in tests that run in a second.
- containerd needs images (the builder, which is not built yet) and root. This sandbox and GitHub's runners
  can run it, so its adapter can be tested in CI when it lands, like Postgres (decision 0004).

## Consequences

- Until the containerd adapter lands, apps run as the agent's user with no limits and no isolation. That is
  acceptable on a server whose owner deploys only their own code, and it is said in the adapter's docs.
- Freeze and wake need checkpoints, which only the container runtime can take; with processes, "frozen"
  will mean stopped and started again (the PRD's spin-down fallback).
