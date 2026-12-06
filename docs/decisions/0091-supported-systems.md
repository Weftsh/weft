# 0091: Ubuntu 24.04 and Debian 13 first, and the check before an install says so

Date: 2026-12-06. Status: accepted.

## Question

Decision 0016 took Ubuntu 22.04 or later and Debian 12 or later "provisionally" as the PRD's "Ubuntu and Debian
supported first". Since then two things every app is promised need more than those systems have:

- **Per-app limits** ("cgroup limits per app so one app cannot starve the server"): an agent that is not root holds
  its apps to their limits through systemd's `DelegateSubgroup=`, which systemd has from version 254 (decision 0078).
  Ubuntu 22.04 has systemd 249 and Debian 12 has 252, so apps there ran held to no limits, and nothing said so
  before the install.
- **Apps from a Dockerfile** run in a network of their own through pasta (decision 0077). The install script
  `apt-get install`s `passt`, which Ubuntu 22.04 does not package, so the install itself would stop there, on a
  server the check had passed.

The PRD asks for "a supported-OS list; preflight checks that print exact fixes". Which systems does Weft support,
and what does the check say about the rest?

## Decision

- **Ubuntu 24.04 or later, and Debian 13 or later.** Both have systemd 254 or later (255 and 257) and package passt,
  runc, buildah and nftables, so every app on them is held to its limits and an app with a Dockerfile runs. The
  servers Weft makes in a customer's cloud were Ubuntu 24.04 already.
- **An older Ubuntu or Debian is refused, with the fix for it**: "the system is Ubuntu 22.04.5 LTS: Weft needs
  Ubuntu 24.04 or later, or Debian 13 or later, to hold each app to its own limits and to run apps from a
  Dockerfile: upgrade it with `do-release-upgrade`, or reinstall it with Ubuntu 24.04". Debian's says to upgrade to
  Debian 13 (trixie) as its release notes describe, or reinstall with it. Any other system is told to reinstall
  with one of the two.
- **systemd's own version is checked too**, from `systemctl --version`: older than 254 is refused, saying that
  systemd 254 or later is what holds each app to its limits without root, and that Ubuntu 24.04 and Debian 13 have
  it. It catches a system that calls itself supported but runs an older systemd. A server that does not say its
  version is judged by its system alone.
- **The self-host script checks the same** before it installs anything: the system from `/etc/os-release` and
  systemd's version, with the same fixes.
- **Nothing changes for servers already installed**: an agent on an older systemd still starts, holds no limits
  and says why (decision 0078).

## Why

- A server that passes the check should get everything the PRD promises. Accepting Ubuntu 22.04 and Debian 12
  meant either an install that stopped half way (passt) or apps held to no limits, found only afterwards.
- Installing without passt on older systems, with Dockerfile apps turned off, would still leave their apps without
  limits: the older systemd is the larger gap, and no package can fix it.
- Ubuntu 24.04 and Debian 13 are each distribution's current release. Upgrading in place is one command on Ubuntu
  and a documented path on Debian, and a new server can be made with either everywhere Weft makes servers.

## Consequences

- `weft servers install` refuses Ubuntu 22.04 and Debian 12 servers that it accepted before, with the fix.
- The facts the check reads gain systemd's version (one more read-only command over SSH).
- The VM matrix (PRD, "Quality gates") runs Ubuntu 24.04 and Debian 13, on x86-64 and arm64.
