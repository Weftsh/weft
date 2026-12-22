# 0204: Builds and apps get a raised open-file limit

Date: 2026-12-21. Status: accepted. Adds to decisions 0077 (apps from a Dockerfile with buildah) and 0078
(the agent's systemd unit and delegated cgroup). Complements the runc adapter's existing `RLIMIT_NOFILE` on
running containers. Updated the same day: existing servers must pick the fix up on a normal agent/runtime
release upgrade, not only on a fresh install. Changed 21 December 2026: the router and the control plane too, where an
open file is a connection (see the end).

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

- **One address has at most an eighth of the router's** (added 22 December 2026). The router has as many as the rest,
  by its unit and by raising its own soft limit first thing (below), and the drop-in covers it on servers installed
  before. An address (an IPv6 /64) may hold an eighth of the limit open at once,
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
`LimitNOFILE=65536`.

## Changed 21 December 2026: the router and the control plane

`weft-router.service` and the self-hosted `weft-control-plane.service` had systemd's 1,024 as well, and there each open
file is a connection: about a thousand callers that say nothing left neither able to take another, nor the control
plane able to reach Postgres. Both units set `LimitNOFILE=65536` now, and both programs raise their own soft limit as
they start (`raise_open_files`), which covers a unit written before, an operator's own, and a router started by the one
it takes over from. The control plane also lets go of callers that make it wait, as the router did already: 30 s for a
connection's first request, 150 s for its next (longer than a proxy in front keeps an idle connection), 30 s for the
next piece of a body, which must keep up 8 KB a second past its first 30 s, and 60 s for a caller to read some of an
answer (`bins/control-plane/src/serving.rs`). What the control plane itself takes to answer has no limit: a held claim
(decision 0043) is not cut.

Held by `serving_tests.rs` in both programs; the rule pack's `server-without-limits`, which refuses `axum::serve` and a
hyper connection with no `header_read_timeout` in any program; and `cargo xtask check`, which refuses a unit systemd
keeps running with no `LimitNOFILE` (`xtask/src/security/unit_files.rs`).

The router's `connections` tests: an office is let in, one address holding its part is refused the next over a real
socket while what it has is answered, and no proxy or server of the team ever is.

## Changed 22 December 2026: one address at the control plane too

Letting go of a caller that keeps the control plane waiting bounds how long a connection lasts, not how many one address
has, and a control plane its operator installed with no proxy in front meets every address itself. It holds an address
to an eighth of its open files now, as the router does: 8,192 connections as Weft installs it, 128 at least, the next
one closed with nothing said and its log saying so once a minute. A server's agent keeps at most eight connections open,
so a thousand servers behind one address have their calls answered, and most are left for everyone else. A proxy brings
everyone's callers and is held to nothing: one on the same server, one named in `WEFT_TRUSTED_PROXIES`, and Cloudflare.
One on another machine that is not named there counts as the one address it is. Both programs count with
`weft_os::Shares`.

Held by `callers_tests.rs` in the control plane (a thousand servers behind one address, one address over its part beside
every other, a proxy in front, and the same over real sockets) and `shares.rs`'s own tests.
