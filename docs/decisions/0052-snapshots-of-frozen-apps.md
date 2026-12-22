# 0052: A frozen app is snapshotted with CRIU, on its server's disk

Date: 2026-12-03. Status: accepted. Where snapshots are kept beyond the server is the maintainer's to decide.

## Question

The PRD freezes an app by checkpointing its container ("CRIU with runc"), keeps the snapshot "to the customer's S3
or disk", and wakes it by restoring the snapshot ("snapshot restore under 2 s"), with "spin down (restart from
image)" as the fallback "when a snapshot is missing or stale". Until now (decisions 0017, 0051) a frozen app was
stopped and woken by starting it again from its build: the fallback alone, so an app lost everything it held in
memory each time it froze, and woke as slowly as it starts. What takes a snapshot, where is it kept, when is one
restored, and what happens where CRIU cannot work?

## Decision

- **runc and CRIU, behind the `Runtime` port.** `checkpoint(id, image)` stops a running process with its whole
  state (memory, open files, the socket it listens on) in an image folder, and forgets it; `restore(spec, image)`
  runs it again from there. A restore refuses an image of the process as it was started another way (its
  command, folders or variables: the fingerprint each container is recorded with), and runs nothing when it fails.
  A runtime that cannot snapshot says why (`snapshots()`); plain processes never can. Every runtime passes the same
  contract case, both ways.
- **Where it works.** The agent is root with the capabilities CRIU needs to save another user's process
  (`CAP_SYS_ADMIN`, `CAP_SYS_PTRACE`, `CAP_NET_ADMIN`, and `CAP_SYS_RESOURCE`, without which CRIU cannot read the
  app's resource limits), and `criu check` passes. Ubuntu has CRIU in its own archive again from 26.04; 24.04 only from CRIU's PPA. Everywhere else
  the agent stops frozen apps, as before, and says why as it starts. On the servers Weft installs the agent is the
  `weft` user (decision 0047), so there, snapshots wait for what limits wait for.
- **A container CRIU can save whole.** Its mounts are private (`rootfsPropagation: rprivate`): runc's default
  leaves each a replica of the server's, and where the server's mounts are shared, as systemd makes them, CRIU
  refuses to save one whose master is outside the container. As root it is shown the server's `/sys` without what
  is mounted under it (configfs, debugfs and the like, which CRIU cannot all save). And it may not use io_uring
  (seccomp answers `ENOSYS`), which CRIU cannot save and Node's libuv opens unasked; Docker's default profile denies
  it too, as a large part of the kernel's attack surface.
- **What CRIU is told** (a file in the container's bundle that its config names, `org.criu.config`): established
  connections are saved and, restored, closed, since the router opens new ones; a restore uses CRIU's first mount
  engine (`mntns-compat-mode`), which takes the bind mounts of a container with no image as they are where the
  newer one fails to remount them. Each container writes its output to a file inside it (`/run/weft/output`), so
  every file the app has open is one CRIU can find within the container.
- **CRIU's pagemap cache is off** as it saves (`CRIU_PMC_OFF=1`): CRIU 4.2 lists the guard regions glibc from 2.42
  puts on thread stacks out of address order, and the cache then stops on an assertion on arm64
  (`docs/solutions/criu-and-runc.md`, 9). Off, CRIU reads each mapping's pages with a call of its own rather than
  several small mappings' at once; a Python app's snapshot here still took under a second, test and all.
- **Held to its limits as they are now.** A restore writes the container's config again from the spec, so an app
  promoted while it was frozen wakes held to production's limits, as one started afresh would.
- **On the server's disk**, in `<data>/snapshots/<process>/`, readable by root alone, as the PRD's storage table
  puts freeze snapshots on local disk. Not in the team's bucket: a snapshot is the app's memory, which holds its
  variables and secrets, and Weft never puts those in the bucket (decision 0046). Moving a frozen app to another server
  by its snapshot needs the snapshot sealed before it leaves the server, with a key the maintainer chooses.
- **What is snapshotted.** Each process a wake would start: the first replica of the web process, and each worker.
  Other replicas are stopped. The web process wakes on the port it had, which no other app is given meanwhile.
- **In what order** (`specs/tla/Snapshots.tla`). A freeze forgets any older snapshot, writes `frozen.json`,
  checkpoints, then writes the record that the image is whole (with the port). A wake takes the record away
  before it restores, so a snapshot is restored once at most, whatever crashes; with no record, or a restore that
  fails (its port taken meanwhile), it starts the app afresh. The reconcile loop removes images with no record and
  snapshots of apps no longer frozen.
- **Tested where CRIU works.** The adapter's snapshot tests (`snapshot::with_criu`) run real containers: an app's
  memory kept across a snapshot and restored within the PRD's 2 s, production's limits on a restore after a
  promotion, nothing left running when a restore fails. CI installs CRIU when the container tests run and fails
  without it; a machine where CRIU cannot save another user's process leaves those tests out, loudly. This cloud
  sandbox is one (its root lacks `CAP_SYS_RESOURCE`): there they were run with the app as root inside its
  container, all passing (a checkpoint in about 0.25 s, a restore in about 0.13 s). On CI's runner they pass as
  `nobody`, a Node app's among them. Through the whole stack (`docs/e2e.md`, flow 31), a Node app woke from its
  snapshot in 0.14 s with its memory.

## Consequences

- An app that freezes keeps what it had in memory (sessions, caches, counters), and wakes in a fraction of a second
  instead of its start time.
- A frozen app holds its memory on the server's disk instead of in RAM: the disk is what one server holding many
  apps now spends.
