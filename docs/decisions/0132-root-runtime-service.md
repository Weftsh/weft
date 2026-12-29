# 0132: On servers Weft installs, apps run in a root runtime service, which snapshots them

Date: 2026-12-08. Status: accepted.

## Question

The PRD freezes an app by checkpointing its container ("CRIU with runc") and wakes it from the snapshot in under 2 s.
Decision 0052 built that where the agent is root. On every server Weft installs, the agent is the `weft` user (decision
0047), so freeze there is a cold stop, and a wake is as slow as the app's start (audit 2026-12-06, gap 3). runc cannot
help a user that is not root: its checkpoint and restore of a rootless container say "untested", and it never asks
CRIU for its unprivileged mode ("the setup of rootless containers might make this complicated", `criu_linux.go`, runc
1.3.4). What holds apps on an installed server so they can be snapshotted, without making root of what the agent does?

## Decision

- **A runtime service, root, beside the agent** (`weft-agent runtime`, the `weft-runtime` unit): `RuncRuntime` run as
  root, as on a server whose agent is root, reached over a socket in its own folder that answers the agent's user
  alone (`SO_PEERCRED`). Rootful containers, held to their limits in cgroups of its own, snapshotted and restored with
  CRIU as decision 0052 describes. The agent stays the `weft` user: what it reads from the control plane, repositories
  and archives is never read as root. The service is the containerd the PRD names, cut to what Weft's apps need.
- **What the agent may ask is the `Runtime` port**, one request per line, and nothing else: start, stop, limit, the
  processes, their output and use, checkpoint and restore. Every spec is checked before anything runs:
  - its id is a process id (`<project>.<revision>.<service>`: letters, digits, `.`, `_` and `-`, never `..`), checked
    before anything else, since it names the service's own files;
  - its build is a folder of `<data>/builds/<project>/<revision>`, named with no `.` or `..`, reached with no link on
    the way (`openat2` with `RESOLVE_NO_SYMLINKS`) and the agent's user's own; each toolchain folder one of
    `<data>/toolchains`'s the same way; the folder it runs in one of its build's;
  - a service of a team's (decision 2051), asked for by a request of its own, names three folders right inside its own
    `<data>/services/<id>`: its image's filesystem, its data and its dumps, each checked the same way; a port of the range
    Weft gives apps; and no user, as it runs as the owner of its data folder, which is the agent's user;
  - that service's data and dumps are mounted in its image's filesystem by the runtime service itself, `nosuid,nodev`,
    before runc starts, and runc is not told of them: runc follows the image's links, and a link to `/dev` had it make
    device nodes in the agent's folder. A link anywhere on the way refuses the start, as does a place under `/proc`,
    `/sys`, `/dev` or `/tmp`, where runc mounts its own over it. These mounts go as soon as the container is made, which
    has its own by then: Linux removes no folder something is mounted on, so one that stayed would keep the agent from
    replacing the image of a service that exited, or removing a deleted one;
  - what the container is given is that folder as it was found, bind-mounted into the service's own folder first,
    which only root may change: the agent cannot swap a link in between the check and the mount;
  - an image app (decision 0077) and gVisor's (decision 0107) stay with the agent's own runtime, as now.
- **Snapshots are the service's**, under `/var/lib/weft-runtime/snapshots`, readable by root alone: a CRIU image is a
  process's whole state, its user ids among it, and restored as root, one the agent could write would run as anyone.
  The agent names the process; the service chooses where its image goes. A snapshot is forgotten when the process is
  started afresh, stopped or restored, and when the agent says nothing will restore it.
- **The agent uses the service when its unit names it** (`WEFT_RUNTIME_SOCKET`), and its own runtime otherwise:
  laptops, the e2e stack, a server installed before this release. An app the agent's own runtime still runs keeps
  running until it is stopped; every stop asks both.
- **The service moves to each release as the agent does, never on the agent's word.** It runs from a root-owned copy
  (`/usr/local/lib/weft/runtime/<version>/weft-agent`). When the release the agent runs is newer than its own, it
  fetches that release itself, checks Weft's signature on its sums and the archive against them (decision 0069), and
  starts again from it; containers outlive it, as they outlive the agent. It never goes back to an older release.
  Where releases come from is its unit's (`WEFT_RELEASES`), never the agent's. About to exit, it waits for the calls
  under way to be answered (but a command in a service, decision 2063), and the agent's calls wait for it to answer again (15 s at most), so a restart is never
  taken for its apps stopping.
- **CRIU is installed** where the system's own archive has it (Ubuntu from 26.04), and on Ubuntu 24.04, whose archive
  has none, from CRIU's own PPA (decision 0168); where neither can, the service says so as it starts, and freeze stays
  a cold stop there.

## Consequences

- On an installed server with CRIU, a frozen app keeps what it held in memory and wakes in a fraction of a second.
- A second root process on each server, with a socket only the agent's user can use: a bug in its checks is a way to
  root for whoever holds the `weft` user. Its checks have tests that try each way round them.
- An app now runs as the `weft` user in a rootful container, where it ran as the same user in a user namespace.
