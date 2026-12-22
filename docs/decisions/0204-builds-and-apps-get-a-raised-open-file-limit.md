# 0204: Builds and apps get a raised open-file limit

Date: 2026-12-21. Status: accepted. Adds to decisions 0077 (apps from a Dockerfile with buildah) and 0078
(the agent's systemd unit and delegated cgroup). Complements the runc adapter's existing `RLIMIT_NOFILE` on
running containers. Updated the same day: existing servers must pick the fix up on a normal agent/runtime
release upgrade, not only on a fresh install.

## Question

A real Node project's Dockerfile `RUN npm install` inside `buildah build` failed in production with
`EMFILE: too many open files` (`WEF-89`). Buildah/crun build steps default to a soft open-file limit of 1,024
even when the agent's hard limit is hundreds of thousands. Running apps already get a raised `RLIMIT_NOFILE`
from runc (up to 65,536). How do Dockerfile builds get the same ceiling, without failing when the host's hard
limit is lower than Weft asks for — including on servers whose systemd unit was written before this decision?

## Decision

- **Every `buildah build` is given `--ulimit nofile=N:N`**, where `N` is `min(agent hard limit, 65_536)`.
  The hard limit is read from the live `getrlimit` (after any raise) or `/proc/self/limits`. When it is missing
  or `unlimited`, no `--ulimit` is passed (buildah keeps its default) rather than guessing a value the host
  might refuse.
- **Never ask for more than the agent may hold** (unless root). Rootless buildah cannot raise a container above
  the process's hard limit; clamping avoids a failed build for the raise itself. The runtime service, which is
  root, may raise a too-low hard limit toward 65,536.
- **The same 65,536 ceiling runc already uses** for running app containers (`OPEN_FILES` in the runc adapter).
  Image apps still inherit that raise from runc / `ulimit -Sn` as decision 0077 describes.
- **`weft-agent.service` and `weft-runtime.service` set `LimitNOFILE=65536` on install/reinstall.**
- **A normal agent upgrade is enough for already-provisioned servers** (no reinstall required for the common
  case):
  1. The new agent binary raises its soft `RLIMIT_NOFILE` toward 65,536 with `setrlimit` at startup (never
     above its hard limit), before `Host::probe` and before any buildah build — the same shape systemd leaves
     without `LimitNOFILE` is soft 1,024 / hard hundreds of thousands.
  2. Every `buildah build` still passes `--ulimit`, so Dockerfile `RUN` steps see the ceiling even when the
     unit file on disk still lacks `LimitNOFILE`.
  3. On start (agent when root, and always the runtime service), Weft writes
     `/etc/systemd/system/weft-agent.service.d/99-weft-nofile.conf` and the same for `weft-runtime` when
     missing or stale, then `daemon-reload`. That covers a rare too-low hard limit on the next process start;
     it does not restart the agent mid-build. Non-root agents skip the drop-in (no permission); their root
     runtime service still writes it. Self-upgrades still do not rewrite the main unit file (0194).

- **The router may have as many, and one address has at most an eighth of them** (added 21 December 2026). Its unit was
  left out of the above, so it served with systemd's 1,024, too few for a busy server. `weft-router.service` sets
  `LimitNOFILE=65536`, the drop-in covers it on servers installed before, and the router raises its own soft limit
  first thing, so its next release is enough. An address (an IPv6 /64) may hold an eighth of the limit open at once,
  8,192 connections on such a server and 128 at least: a visitor's connection takes one file and one more to the
  app, so one address never has more than a quarter of them, while an office behind one address, a thousand people with
  a page's six connections each, is nowhere near it. The next connection is closed with nothing said, and the
  router's log says so once a minute. A trusted proxy, Cloudflare, the team's other servers and the server itself carry
  other people's visitors and are held to nothing.

## Why

- Production builds hit EMFILE at the default 1,024; a measured `buildah build` without `--ulimit` reports
  `ulimit -n` of 1,024 inside `RUN`, and with `--ulimit nofile=65536:65536` reports 65,536 and can open 3,000
  files at once.
- Passing the flag on each build is explicit and does not depend on writing `containers.conf` on the server.
- Soft `setrlimit` at startup matches how decision 0194 raises `cpu.weight` when the installed unit predates a
  property: the release binary fixes running servers without waiting for a reinstall.
- Clamping to the host hard limit keeps the fix safe on locked-down hosts; `LimitNOFILE` on the unit (and the
  root drop-in) is what raises a too-low hard limit.

## Held by

`weft-adapter-buildah`'s `nofile` unit tests (clamp, skip unlimited, argv shape, soft-1024→65,536 `desired` for
an upgraded agent, root vs non-root hard raise) and `nofile_tests` against real buildah: every build's recorded
argv includes `--ulimit nofile=…`, and a Dockerfile `RUN` sees that `ulimit -n` and opens 3,000 file
descriptors. The agent's `nofile_limit` tests: drop-in written once and left alone when matching; `raise` safe
on every start. The install's unit tests: `weft-agent.service` and `weft-runtime.service` keep
`LimitNOFILE=65536`, and the agent's hold every unit that lasts to it, installed anew or covered by the drop-in. The
router's `open_files` and `connections` tests: an office is let in, one address holding its part is refused the next
over a real socket while what it has is answered, and no proxy or server of the team ever is.
