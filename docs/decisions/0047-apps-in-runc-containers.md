# 0047: Apps run in runc containers, each held to its limits

Date: 2026-12-03. Status: accepted. Departs from the PRD's word "containerd": the maintainer is asked.

## Question

The PRD runs apps on "containerd, cgroups", with "cgroup limits per app so one app cannot starve the server;
previews get tighter defaults", and freezes them with "CRIU with runc". Until now (decision 0005) an app was a
plain process of the agent's user: it could read the agent's token (`/etc/weft/agent.env` is readable by the
`weft` group), every other revision's build and variables under `/var/lib/weft`, and use all of the server's
memory. What runs an app, what may it see, and what may it use?

## Decision

- **runc, driven directly** (`weft-adapter-runc`), behind the same `Runtime` port and contract. containerd is a
  daemon whose job is images (pulling, unpacking, snapshots) and an API in front of runc. Weft's apps have no
  image: a revision is a build folder on the server. containerd would add a daemon, a root-equivalent socket and
  a gRPC client, and give a container nothing runc does not. runc is what containerd runs underneath, and
  `runc checkpoint` and `restore` are the CRIU path the PRD names for freezing. When apps built from a Dockerfile
  arrive, they bring images, and with them a containerd adapter (or runc over an unpacked image) that passes the
  same contract.
- **No image.** Each container's root is an empty, read-only folder. It sees the system's programs and libraries
  (`/usr`, and `/bin`, `/lib` and the rest as the server has them), a list of files from `/etc` (name resolution,
  users, time zone, the linker's cache, certificate authorities), its own build at the path it has on the server,
  read-write, and a fresh `/tmp`. It does not see `/etc/weft`, the agent's data, other builds or their variables,
  `/etc/shadow` or SSH's keys. A language runtime installed outside the system's folders (Node in `/opt/node22`,
  nvm's, Bun's), found as the agent's own `PATH` finds `node`, `bun` and `deno`, is shown read-only too, its install
  folder whole (the `bin` folder's parent) and its `bin` first on the app's `PATH`, so an app runs on the runtime
  its build used. Never a home folder itself, the root, `/etc`, or a folder holding the agent's data or
  `/etc/weft`.
- **Isolated.** Its own process, IPC, host name, mount and cgroup namespaces; no capabilities; no new privileges;
  `/proc`'s sensitive files masked or read-only, as runc's own defaults do. The server's network, because the
  router reaches each replica on its `PORT` on the loopback. The app runs as its build's owner, never as root
  (a build that is root's runs as `nobody`).
- **Limited** (`AppLimits`, in the domain). Memory is what placement sets aside for each replica (`Need`: 512 MB
  in production, 256 MB for a preview), swap included where the kernel counts it, so an app never uses more than
  the scheduler made room for; a whole core in production and half of one for a preview; 1024 processes and
  threads in production, 256 for a preview, so a fork bomb stays inside its app. A preview promoted to production
  is raised to production's limits in place (`runc update`), without a restart. A running process is never
  lowered, since less memory than it uses would stop it: a revision that stops being production's gets a
  preview's limits the next time it starts.
- **Stopping.** The container's first process is a small shell that passes `TERM` on to the app, which a first
  process in a namespace would not otherwise get; `KILL` after five seconds.
- **Containers outlive the agent**, as processes do (decision 0034): an agent started after an upgrade takes over
  the containers the last one recorded, keeps those started the same way, and replaces the rest.
- **Root.** Only root may make a cgroup and hold a container to it, so limits need the agent to run as root, as
  containerd does. An agent that is not root makes each container in a user namespace of its own user: as
  isolated, held to nothing (checked by hand: the contract and the isolation tests pass as `nobody`).
- **On the servers Weft installs, the agent stays the `weft` user**, as the PRD's security defaults ask ("agent
  runs as a non-root service user"). The install adds runc, so apps there are isolated in containers, but not yet
  held to limits. Holding them without root is cgroup v2 delegation (`Delegate=yes` on the agent's unit; the
  agent moves itself to a leaf of the subtree it is given and makes each container's cgroup beside it), which
  needs a cgroup v2 server with systemd to build and check against, and so waits for the VM matrix. Whether to
  run the agent as root until then, which would hold every app to its limits now but run builds as root too, is
  the maintainer's to decide.

- **Chosen as the agent starts** (`WEFT_RUNTIME`): containers where runc is installed and can make one (the
  agent makes a container that says a word and removes it, in about a tenth of a second, since an installed runc
  does not promise a kernel or security policy that allows its user namespaces), saying whether they are held to
  limits; plain processes, saying so and why, where it cannot; `containers` refuses to start without runc, and
  `processes` asks for plain processes. A server moved from one to the other has its apps started again, once, in
  the new one: what the other left running is stopped, so no app runs twice.
- **The agent's umask is 022** (systemd's), so the builds it makes can be read by an app that runs as another
  user; a container's root folder and runc's own files are made readable whatever the agent's umask (a test runs
  the runtime under `umask 077`).

## Checked

- The adapter's tests make real containers: the runtime contract, and attacks that must fail. An app reading the
  agent's token or another revision's build finds no such file; it sees fewer than eight processes, has no
  capabilities and cannot write to `/usr`; `head -c 600m /dev/zero | tail` in a preview is killed for its memory;
  100 background processes with a limit of 64 are refused after 64 (with memory to spare: on cgroup v2, which
  counts the kernel's memory for each process, a preview's 256 MB runs out before its 256 processes); a running app's limit is raised in place; an app
  that traps `TERM` stops in well under the grace period, and its cgroup goes with it.
- By hand, end to end (docs/e2e.md, flow 26): the shop app built and served in a container as `nobody`, held to
  512 MB, a core and 1024 processes, seeing only its own build; a preview held to 256 MB, half a core and 256,
  raised to production's in about a second when promoted, the same process; variables, logs, a cron, a WebSocket,
  rollback and promote as before; 200 requests every 50 ms all answered through an agent restart, the same
  container before and after.
- They need root: `cargo xtask` runs them as they are when it is root, under `sudo -n` when it is not (GitHub's
  runners), and a laptop with neither leaves them out and says so. CI never does.
- Here (cgroup v1 with swap accounting) and, in CI, GitHub's runners (cgroup v2). The rootless path with cgroup
  v2 delegation, which could limit a non-root agent's containers, is not built: it waits for the VM matrix.

## Consequences

- Plain processes (`weft-adapter-process`) stay the runtime for laptops (`weft dev`) and the behaviour tests.
- No seccomp profile yet: with no capabilities and no new privileges most of what one would refuse is refused
  already. gVisor stays the PRD's option for stronger isolation.
