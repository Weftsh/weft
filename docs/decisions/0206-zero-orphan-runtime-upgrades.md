# 0206: Zero-orphan runtime upgrades (no silent ProcessRuntime fallback)

Date: 2026-12-21. Status: accepted.

## Question

During the v0.1.8 rollout (2026-12-21 16:02 UTC), two Ubuntu 24.04 servers self-upgraded from v0.1.7. Three
live production Dockerfile/image apps on `srv_z4g8smw1nracge0t` went to 503 / 10s+ timeouts and never
recovered. Redeploys of Dockerfile apps then failed at startup with
`sh: 2: docker-entrypoint.sh: not found` — the image ENTRYPOINT running as a host shell command. What broke,
and how does every future agent/runtime upgrade keep customer apps reachable?

## Decision

- **Never bare-kill pasta (or any live networking helper) under running containers.** `network_upgrade::ensure`
  may install a newer `passt` package on Ubuntu 24.04 as root (decision 0202). It must not run
  `pkill -x pasta` / `pkill -x pasta.avx2` / `killall pasta`. Killing pasta severs loopback port forwarding while
  leaving container processes up and unreachable. After a package replace, each container whose
  `/proc/<pasta-pid>/exe` shows `(deleted)` is stopped cleanly through the runtime (`halt` / `disconnect`) so
  the agent reconciles it onto the new binary. A static `cargo xtask` gate refuses any new bare pasta kill in
  production sources.
- **Never silently fall back to `ProcessRuntime` when containers already exist.** `WEFT_RUNTIME` unset
  (`RuntimeChoice::Either`) may use plain processes only on a server that has never held containers. If
  fingerprints or bundles exist under the agent's container dir, gVisor's, or `weft-runtime`'s home, the agent
  must wait for pasta / `weft-runtime` (up to ~90s) and then fail loud — not start apps as host processes.
  The same refusal applies when the runtime socket never answers but containers already live there.
- **`ProcessRuntime` refuses `ProcessSpec.image`.** A Dockerfile/OCI app must never run as `sh -c` on the host.
  Starting one returns a clear error naming decision 0206, so `docker-entrypoint.sh: not found` cannot recur
  from a silent fallback. Cucumber features that need a Dockerfile end-to-end use a harness stand-in over
  `FakeImageBuilder`'s host-runnable rootfs; that stand-in is not production agent code.
- **Pasta readiness failures are not cached.** A non-root agent may race `weft-runtime`'s package upgrade; a
  failed `keeps_tcp_alive` check must be retried, not remembered for the process lifetime.

## Why

- Decision 0202 correctly upgraded pasta for TCP keep-alives, but ending every pasta at once assumed the agent
  would immediately restart every app. During the rollout race, apps were left with dead networks, and
  `Either` fell back to `ProcessRuntime`, which then executed image ENTRYPOINTs on the host.
- Per-container restart after a replaced binary keeps apps that still have a live (old) pasta reachable until
  their turn, and never orphans a container with a severed network.
- Refusing image specs under `ProcessRuntime` is a hard backstop: even a future fallback bug cannot produce
  `docker-entrypoint.sh: not found` on a customer server.

## How it is proved

- `network_upgrade` tests: upgrade installs the package, never invokes `pkill`, and leaves a live pasta-named
  process running; `pasta_binary_replaced` sees a replaced on-disk binary.
- `ProcessRuntime` refuses `spec.image.is_some()` before spawning.
- Agent tests: `held_containers`, pasta-wait matching, and `Either` refusal when containers already exist.
- `cargo xtask check` / gates run `orphan_kills`: any production `pkill`/`killall` of pasta (and any such kill
  inside `weft-adapter-runc`) fails the static checks.
