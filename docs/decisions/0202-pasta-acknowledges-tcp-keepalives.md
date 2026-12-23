# 0202: pasta acknowledges TCP keep-alives

Date: 2026-12-21. Status: accepted.

## Question

An app in a Weft container (decision 0166) that turns on `SO_KEEPALIVE` with a short idle delay (ioredis
`keepAlive: 5000`, Node `socket.setKeepAlive(true, 5000)`, or plain TCP the same way) loses the connection about
ten seconds after the first probe: `read ETIMEDOUT` at `delay + ~10s`. The same idle socket without keep-alive,
or with an application-level PING, stays open. Found in production on Ubuntu 24.04 (`srv_z4g8smw1nracge0t`):
raw TLS to Valkey, plain TCP to Postgres, and ioredis all failed the same way; container keep-alive sysctls and
conntrack were at their defaults. What breaks those connections, and how does every Weft server keep them —
including servers already provisioned, through the normal agent upgrade path?

## Decision

- **The bug is in pasta before 2024-11-21.** Ubuntu 24.04's archive ships `passt` `0.0~git20240220`, which treats a
  TCP keep-alive probe (`SEG.SEQ = SND.NXT-1`) as a duplicate ACK and schedules a fast retransmit instead of
  acknowledging it (passt commit `3a93acc`, release `2024_11_21.238c69f`; Podman discussion
  [containers/podman#24572](https://github.com/containers/podman/discussions/24572)). Debian 13 and Ubuntu 26.04
  already ship a pasta new enough (`0.0~git20250503` and `0.0~git20260120`). There is no pasta flag that fixes it.
- **On Ubuntu 24.04 the install replaces that package** with Ubuntu 26.04's `passt` (`0.0~git20260120.386b5f5-1`),
  fetched from Ubuntu's archive and checked against SHA-256 sums the install carries (amd64 and arm64). It only
  depends on `libc6 (>= 2.38)`, which 24.04 has. The upgrade runs after the archive's `passt` is installed and
  before the AppArmor step (decision 0166): 26.04's package ships its own pasta profile, so Weft does not write
  one. A server whose pasta already reports a date on or after 2024-11-21 is left alone. A download or sum that
  fails stops the install: an old pasta must not stay.
- **Existing servers get the same upgrade on agent rollout.** The release carries only `weft-agent` and
  `weft-router` (decision 0069); host packages are not in the tarball. When the agent moves to a release that
  includes this check, `weft-runtime` follows that release and restarts as root. On start (and before a root
  agent makes a network), the runtime reads `pasta --version` and, on Ubuntu 24.04 with an old date, installs
  the same pinned `.deb` the install uses. Live pasta processes are left alone (decision 0207): a bare
  `pkill` orphans containers. Each container whose pasta still maps the replaced binary (`(deleted)` in
  `/proc/<pid>/exe`) is stopped cleanly through the runtime so the agent starts it again with the new pasta.
  No sysctl, systemd unit flag, or pasta CLI flag is involved. A non-root process that still sees an old pasta
  waits/retries for weft-runtime, then refuses to make a network and says how to fix it.
- **The runtime refuses an old pasta** that it could not upgrade (wrong OS, not root, bad sum, or unsupported
  arch). An agent that somehow still has Ubuntu 24.04's package never starts apps into a network that will drop
  keep-alives.
- **Hand reinstall still works:** `weft servers install <id>` runs the same upgrade during install, for servers
  that cannot self-update or that need the AppArmor / package step before the next rollout lands.

## Why

- Fetching Ubuntu's own newer package, with a sum Weft pins, matches how the install already trusts the archive and
  how CRIU on 24.04 is taken from a known source (decision 0168), without a third-party PPA for pasta.
- Doing the upgrade in the root runtime on start matches how buildah's Docker Hub drop-in is reconciled on
  existing servers without a reinstall: the new agent binary carries the fix; systemd restarting `weft-runtime`
  for a release move is enough. Putting apt in the release unpack path would break the 0069 trust model.
- Holding the floor in the runtime stops a silent regression if someone downgrades the package by hand.
- Application-level PINGs work around the bug but every Redis, Postgres and TLS client that uses keep-alive would
  have to opt out; fixing pasta fixes them all.

## How it is proved

- The install's tests run the upgrade step against a stand-in `pasta` and a pinned `.deb` layout: it upgrades when
  the version is old, leaves a new enough pasta alone, and refuses a bad sum.
- `weft-adapter-runc` parses version strings, upgrades from a stand-in PATH as root would, and holds the floor; a
  root test opens a TCP socket inside a real pasta network with `SO_KEEPALIVE` and a 1 s idle delay, waits past
  `delay + 15s`, and still reads and writes.
- By hand on an Ubuntu 24.04 server that still had `0.0~git20240220`: the same keep-alive probe dropped at
  ~11–16 s; after the pinned `0.0~git20260120` package and a restart of the app's pasta, the same probe stayed
  open past 30 s.

Changed 21 December 2026: the package an agent run by root downloads to upgrade pasta goes to a folder made for it alone,
its name random and closed to everyone else (`weft_os::PrivateDir`), where it went to one in
`/tmp` named for the process.

Changed 23 December 2026: a pasta that prints nothing has its version read from its package (`dpkg-query`). Debian 13's
writes `--version` to a buffer and leaves with `_exit`, so through a pipe it says nothing: since this decision the
install stopped on Debian 13, and an agent there made no network. An old pasta, or one whose package is not known either,
is refused as before.
