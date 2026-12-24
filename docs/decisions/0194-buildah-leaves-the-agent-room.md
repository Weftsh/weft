# 0194: buildah builds leave the agent room to call in

Date: 2026-12-21. Status: accepted. Adds to decisions 0077 (apps built from a Dockerfile with buildah), 0078
(the agent's delegated cgroup) and 0074 (an offline server is told once). Updated the same day: the first cut used
`systemd-run --scope` first, which always fails for non-root `User=weft` on a real Weft server, so production fell
through to bare `nice` and a `vcpkg` OpenSSL compile still knocked the agent offline.

## Question

A Dockerfile build runs `buildah` as the agent's user, with no cgroup of its own (0077). A C++ image whose build
runs `cmake --build -jN` (or vcpkg compiling OpenSSL) can fill every core of a small server for many minutes. The
agent's claim and lease-renewal calls are what keep the server online (`OFFLINE_AFTER` is one minute, decision
0043). When those calls are starved of CPU, the control plane marks the server offline, aborts the build, and
retries from the start until it fails with "the server stopped responding on every attempt". How does a heavy
buildah build leave the agent room to keep calling?

## Decision

- **Each buildah build runs under a low-priority, resource-capped place, chosen in this order.**
  1. **Delegated cgroup v2 (first, and what every production `User=weft` agent uses).** When the agent runs in
     systemd's `DelegateSubgroup=agent` under a unit with `Delegate=cpu memory pids` (decision 0078), the build
     creates a sibling `build-<id>` cgroup beside `agent/`, writes `cpu.max` from the host's processors
     (`"<quota_us> 100000"`), `cpu.weight=20`, and `memory.high` from the host's RAM, best-effort raises the
     agent's own `agent/cpu.weight` to `500` (so heartbeats win even when the installed unit file predates those
     properties), then starts the child with `nice -n 10` after moving it into that cgroup's `cgroup.procs` so
     buildah and every compiler grandchild inherit the limits. The temporary cgroup is removed once the child
     exits. No root and no polkit.
  2. **`systemd-run --scope` (second).** Where the agent is not in a delegated hierarchy but may start a transient
     scope (typically root on a laptop), the build is `systemd-run --scope --collect` with `CPUQuota`,
     `CPUWeight=20`, `Nice=10`, `IOWeight=20`, and `MemoryHigh`.
  3. **`nice -n 10` alone (last resort).** Unit tests, a host without cgroup v2, or a probe that fails: still
     behind the agent, but with no hard CPU or memory ceiling.
- **No silent fallback.** Each build logs which mechanism applied (`delegated-cgroup`, `systemd-run`, or
  `nice-fallback`) and, for the last, why the delegated cgroup and systemd-run paths were unavailable.
- **CPU headroom is deterministic from the processor count.** One processor: `CPUQuota=70%` / `cpu.max` 70000/100000.
  Two or more: 75% of the total (`150%`, `300%`, `600%`, `1200%` on 2, 4, 8, 16 processors), so at least a quarter
  of the machine stays free, and on four or more processors at least one whole core. The domain holds the
  arithmetic (`cpu_quota_percent`); the buildah adapter applies it.
- **Memory headroom is a soft ceiling.** `MemoryHigh` / `memory.high` is three quarters of RAM, with at least
  512 MiB reserved when the server has that much (`memory_high_bytes`), so a build that spikes is throttled rather
  than pushing the agent into the OOM killer. It is not a hard `MemoryMax`: a brief spike may still finish.
- **The agent's unit runs ahead of its build children.** The install writes `CPUWeight=500`, `Nice=-5` and
  `OOMScoreAdjust=-500` on `weft-agent.service`. Self-upgrades do not rewrite that unit, so the delegated path also
  raises `agent/cpu.weight` at build time. A reinstall or upgrade puts the same unit in place for new servers.
- **Heartbeats stay on their own thread.** A job still renews its lease on a thread of its own while the build runs
  (`claimed.rs`); this decision does not move that work onto the build's thread. Capping the build is what keeps
  that thread scheduled.

## Why

- Build commands inside runc already have `AppLimits::BUILD` (two cores, 3 GiB). buildah itself was uncapped: it is
  the outer image build, not a `CommandRunner` step, so a parallel compile inside the Dockerfile took the whole
  machine.
- Raising only the agent's nice without capping the build still lets `-j` fill every core; CFS shares by weight, so
  an uncapped buildah with many runnable threads still delays the agent's HTTP calls past a minute.
- `systemd-run --scope` talks to the system bus and needs privileges a `User=weft` agent does not have, so it can
  never be the primary path on a real Weft server. The delegated cgroup the install already hands the agent (0078)
  is writable by that user and already used for container limits.
- `nice` alone is the last resort every Linux image has when neither cgroup path is there.

## Held by

Domain tests of `cpu_quota_percent` and `memory_high_bytes` on 1–16 processors and common RAM sizes. The buildah
adapter's `capped_tests`: preference for the delegated cgroup over systemd-run and nice; exact `cpu.max` /
`cpu.weight` / `memory.high` writes and cleanup; the child placed in `cgroup.procs`; systemd-run and nice
fallbacks with reasons; host caps that preserve headroom; a heartbeat counter beside wrapped burners; and a real
cgroup v2 proof that delegated isolation (with systemd-run forced off) still caps CPU burners. The install's unit
tests: `weft-agent.service` keeps `CPUWeight`, `Nice`, `OOMScoreAdjust`, `Delegate` and `DelegateSubgroup`.

Changed 21 December 2026: a build is also held to `memory.max`, half-way from the soft ceiling to all the server has, and
to 4,096 processes (`pids.max`): a soft ceiling alone let a build that takes memory fast enough, or forks without end,
take the agent with it. And buildah starts in a cgroup inside the build's. runc makes a container's cgroup beside the one
it is started from, so every `RUN` step had run beside the build's cgroup, held to none of the limits above. The whole
cgroup is killed at the time limit and, for a build a stopped agent left, as the next agent starts (decision 0220).

Changed 24 December 2026: a scope is given no `Nice=`, which systemd refuses one ("Unknown assignment: Nice=10"), as it
starts none of the processes in it: every Dockerfile build of a root agent outside a service had failed on it. The
program is started with `nice -n 10` inside the scope, as in the delegated cgroup. It is told to leave the command's
own `$` alone (`--expand-environment=no`, systemd 254 and later), which a newer one would fill in. Whether a scope can
be had is asked with the very settings a build's has, and where systemd refuses them the build runs under `nice` alone,
and the log says what systemd said. A test starts such a scope for real where systemd runs, in CI always.
