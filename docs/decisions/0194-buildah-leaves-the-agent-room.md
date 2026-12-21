# 0194: buildah builds leave the agent room to call in

Date: 2026-12-21. Status: accepted. Adds to decisions 0077 (apps built from a Dockerfile with buildah) and 0074 (an
offline server is told once).

## Question

A Dockerfile build runs `buildah` as the agent's user, with no cgroup of its own (0077). A C++ image whose build
runs `cmake --build -jN` (or vcpkg compiling OpenSSL) can fill every core of a small server for many minutes. The
agent's claim and lease-renewal calls are what keep the server online (`OFFLINE_AFTER` is one minute, decision
0043). When those calls are starved of CPU, the control plane marks the server offline, aborts the build, and
retries from the start until it fails with "the server stopped responding on every attempt". How does a heavy
buildah build leave the agent room to keep calling?

## Decision

- **Each buildah build runs under a low-priority, resource-capped scope.** Where `systemd-run --scope` works
  (systemd is the manager and this user may start a transient scope), the build is started as
  `systemd-run --scope --collect` with `CPUQuota` set from the host's processors, `CPUWeight=20`, `Nice=10`,
  `IOWeight=20`, and `MemoryHigh` from the host's RAM. Where it does not (unit tests, a laptop without systemd, a
  probe that fails), the same build runs as `nice -n 10 -- buildah …`, so it is still behind the agent.
- **CPU headroom is deterministic from the processor count.** One processor: `CPUQuota=70%`. Two or more: 75% of
  the total (`150%`, `300%`, `600%`, `1200%` on 2, 4, 8, 16 processors), so at least a quarter of the machine stays
  free, and on four or more processors at least one whole core. The domain holds the arithmetic
  (`cpu_quota_percent`); the buildah adapter applies it.
- **Memory headroom is a soft ceiling.** `MemoryHigh` is three quarters of RAM, with at least 512 MiB reserved when
  the server has that much (`memory_high_bytes`), so a build that spikes is throttled rather than pushing the agent
  into the OOM killer. It is not a hard `MemoryMax`: a brief spike may still finish.
- **The agent's unit runs ahead of its build children.** The install writes `CPUWeight=500`, `Nice=-5` and
  `OOMScoreAdjust=-500` on `weft-agent.service`, so the Linux scheduler and the OOM killer prefer the agent (and
  its renew thread) over a nice-d, low-weight buildah scope. A reinstall or upgrade puts the same unit in place.
- **Heartbeats stay on their own thread.** A job still renews its lease on a thread of its own while the build runs
  (`claimed.rs`); this decision does not move that work onto the build's thread. Capping the build is what keeps
  that thread scheduled.

## Why

- Build commands inside runc already have `AppLimits::BUILD` (two cores, 3 GiB). buildah itself was uncapped: it is
  the outer image build, not a `CommandRunner` step, so a parallel compile inside the Dockerfile took the whole
  machine.
- Raising only the agent's nice without capping the build still lets `-j` fill every core; CFS shares by weight, so
  an uncapped buildah with many runnable threads still delays the agent's HTTP calls past a minute.
- `systemd-run --scope` is what an operator expects for a transient cgroup with the same properties the unit file
  uses; `nice` is the fallback every Linux image has when systemd is not the manager.

## Held by

Domain tests of `cpu_quota_percent` and `memory_high_bytes` on 1–16 processors and common RAM sizes. The buildah
adapter's `capped_tests`: the systemd-run argv (or the nice fallback), host caps that preserve headroom, a
heartbeat counter that keeps ticking beside wrapped CPU burners, and a probe that a scope with those properties
starts when the adapter would use systemd-run. The install's unit tests: `weft-agent.service` keeps `CPUWeight`,
`Nice` and `OOMScoreAdjust`.
