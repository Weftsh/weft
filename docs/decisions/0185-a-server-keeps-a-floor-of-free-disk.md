# 0185: A server keeps a floor of free disk

Date: 2026-12-11. Status: accepted. Adds to decisions 0017 (freezing and waking), 0036 (building again a revision a
server lacks), 0047 (an app's own folder, the one part of the server's disk it may change), 0082 (writes to local
disk, measured and shown) and 0097 (what servers say of the apps they serve).

## Question

An app may write to its own folder on its server (0047), and Weft measures and shows what it wrote (0082), but nothing
held it back (the threat model's gap 22). One app that writes without end, by a bug or on purpose, fills the server's
disk, and then every other app on the server fails its writes, its builds fail, its agent cannot keep its records and
its router cannot keep its minutes. The PRD asks for stateless apps and a warning when one writes to local disk; it
names no limit. How does one app's writing stay its own problem?

## Decision

Each agent keeps a floor of free disk on the filesystem its data folder is on, where every app's folder, every build,
snapshot and log of the server is, as Kubernetes' kubelet keeps one for a node (`nodefs.available<10%`,
`nodefs.inodesFree<5%`, its eviction defaults).

- **The floor**: 10% of the space and 5% of the inodes. `WEFT_DISK_FLOOR` sets the space's percent, from 1 to 50; the
  inodes' floor is half of it, and at least 1%. Any other value stops the agent as it starts.
- **Looked at every second**, by `statvfs`, on a thread of its own: a call the kernel answers from memory.
- **Under the floor, the agent first frees what Weft can make again**: the builds of revisions it no longer routes,
  made more than an hour ago, run by no process and not waiting to be kept in the team's bucket (0046), oldest first,
  until the disk is above the floor, each with what was kept beside it (its variables, its log). A rollback to one builds
  it again, from the team's bucket or from the same commit, as on a server that never had it (0036).
- **What the router keeps for revisions gone goes before those builds** (Changed 22 December 2026: nothing removed it,
  so over many deploys it added up until an app that had written little was stopped for it). Beside a build the router
  keeps the answers of its prerendered functions (`page-cache/<project>/<revision>`, 0148, up to 512 MB) and the images
  it made and fetched (`image-cache/...`, 0022, 0026). Under the floor those of revisions no table here routes and no
  process runs go, the longest unwritten first, until the disk is above it (`bins/agent/src/disk_caches.rs`), and a
  build that is removed takes its own along. A routed revision's stay. A rollback to a revision whose pages went
  renders each again at its first visit. The router may still be writing there: it writes each file whole, so it
  answers without keeping, or makes the folder again and counts afresh what is in it. The model
  (`specs/tla/DiskFloor.tla`) is as it was: it is of what starts and stops an app's processes at once, and none of its
  actors reads, waits for or is stopped by these folders.
- **And what Dockerfile builds keep for the next one goes after those builds** (Changed 22 December 2026: only what no
  build used was pruned (0192), so an app was stopped with gigabytes of layers, cache mounts and base images beside it).
  The image builder gives up its stores whole, the one unused longest first, until there is room (0220,
  `ImageBuilder::make_room`). After the builds and not before, since a server that deploys often lives near the floor on
  old builds: they make room at each deploy, and every project's next build stays fast. While something large is
  removed, nothing is measured or stopped: a store of many files takes seconds, a very large one minutes, and an app
  that is still writing has that long.
- **Then it stops the writer.** From twice the floor down, it measures each running app's folder (each file changed
  since its build was kept there, its size and how many, no folder left out as 0082 leaves out caches) every ten
  seconds, and at every look under the floor; at its first look under the floor it stops the app whose folder grew most
  in what is short (bytes, or files when it is inodes) since the measure before, if any grew at all. It does so at each
  look while the disk stays under the floor. An app that wrote nothing is never stopped: stopping it frees nothing,
  since its files are kept.
- **What an app prints is held to a size** (Changed 21 December 2026: the file its output goes to grew for as long as
  it ran, was not counted here, and stayed after it stopped). The agent reads it every second, sends its lines and
  frees what it sent; of what the control plane has not taken, it keeps the newest 256 MB, as much as of a project's
  whole log (decision 0085), and the lines say how much is missing (`crates/os/src/output.rs`). All of it counts here
  as what the app wrote. It frees the file's blocks in place (`fallocate`, a hole), so nothing that has the file open
  is told of it, CRIU among them. Where a filesystem has no holes the file grows, and it counts as what the app wrote,
  as it does everywhere. It goes with its process: once stopped, or with a frozen app's snapshot.
- **A reserve for the record.** The agent keeps a file of 1 MiB in its data folder, its blocks allocated
  (`fallocate`), and lets go of it just before it writes a stop down, so that the record has room on a disk an app has
  filled. It takes it again once the disk stays above the floor with it, never sooner: taken back at the floor, it would
  put the disk under again, and the next look would stop another app for a line of its log.
- **A stopped app stays stopped, with its files.** The agent writes it down in `<data>/filled-disk.json` before its
  processes stop, under the lock its turns, freezes and wakes take (`specs/tla/DiskFloor.tla`), so neither its turn,
  nor the next agent after a restart, nor its restart after a crash starts it again; a freeze of it does nothing and a
  wake of it fails. Its router answers its visitors 503: "This app was stopped: it was filling its server's disk." The
  agent writes into the project's logs what it stopped and why.
- **It says so everywhere a deployment's state is shown.** Its server reports it as `stopped`, which the control plane
  shows as `failed` with why (`deployments.list` in the API, the MCP tools, `weft deployments list`, the dashboard).
  A stopped production fails its uptime checks, which mail the team that production is down (0100).
- **A deploy starts it again**: the new revision runs as any does. Once its revision is no longer routed here, the
  server forgets it was stopped, so a rollback to it is a person's choice to run it again.
- **Nothing new starts under the floor**: a build, a one-off command or a command cron claimed while the disk is under
  it fails at once, saying how full the disk is and what the server keeps free.

## Why

- A floor on the whole disk needs nothing of the filesystem (no quotas, which ext4 and XFS take only when mounted for
  them, no loop device per app) and nothing a person has to set per app; it is how Kubernetes holds a node.
- Stopping the app that grew most stops the one doing the harm, and never one whose files are only large: the growth is
  measured between two measures, not taken from totals. Measuring from twice the floor lets the first look under it
  stop the writer: on a 48 MB disk, an app writing 4 MiB a second took the last 10% before a second look did (flow 186
  of `docs/e2e.md`, found by trying it), and with the watch it was stopped at 7.9%.
- Keeping its files keeps whatever it meant to keep: a person can read them, move them to the team's bucket and deploy
  again. Removing them would make a full disk lose data.
- What Weft can make again goes first, as kubelet removes unused images before it evicts a pod: builds of revisions no
  longer routed would otherwise pile up on a server for good.

## What this leaves

- **A writer faster than the margin** fills the disk between two looks: 10% of a 25 GB disk is 2.5 GB, written in the
  second between them only at 2.5 GB a second. A slower one fills it too where it writes faster than a long removal
  makes room (Added 22 December 2026).
- **A build, a one-off command or a cron already running** when the disk crosses the floor runs on to its time limit.
  A build that fails or a command that ends has its folder removed; a build that succeeds is kept whole, however
  large.
- **A folder deployed by a team with no bucket** cannot be built again once its build is removed: the control plane
  holds its upload only until its build ends (0096), so a rollback to it does not run on that server, and the folder is
  deployed again instead. A team with a bucket keeps every build there.
- **No share of the disk per app**: one app may use all of it above the floor. The PRD names no limit per app, and
  Kubernetes' per-pod one needs each pod to ask for its storage.
- **A frozen app's snapshot** is written to the disk where the server keeps them; freezing is not refused under the
  floor.
- **The server's page does not show its disk.** What is short shows where it bites: a stopped app's state, a build's
  failure, and the agent's log.
