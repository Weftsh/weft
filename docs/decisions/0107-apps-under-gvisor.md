# 0107: Apps and builds under gVisor

Date: 2026-12-07. Status: accepted.

## Question

The PRD runs apps in "containerd, cgroups; gVisor optional", with gVisor "behind a feature flag" and "gVisor
checkpoint where enabled". Decision 0047 put every app process and build command in a runc container and left
gVisor as the option for stronger isolation, unbuilt. How does a server turn gVisor on, and what does an app under
it keep of what runc gives it?

## Decision

- **The setting.** `WEFT_RUNTIME=gvisor` on the agent puts every app process and every build command in a container
  that gVisor's `runsc` makes, from the same OCI bundle runc is handed, held to the same limits in the same cgroups
  (`/weft/<id>` when the agent is root, beside it in the cgroup systemd hands its unit when it is not, decision
  0078). The app's system calls go to gVisor's kernel, not the server's: a kernel bug the app could reach is
  gVisor's, in a process of the agent's, not the server's. `WEFT_RUNTIME=containers` (runc) stays the default.
- **One adapter, two programs.** `weft-adapter-runc` drives runc or runsc through the same verbs (`run --detach`,
  `kill`, `delete --force`, `list --format json`, `state`); the engine is a value the runtime holds, not a second
  adapter. Where the two differ, the adapter says so in one place:
  - runsc has no `update`, so a preview promoted to production is raised to production's limits by writing its
    cgroup's own files (`memory.max`, `cpu.max`, `pids.max` on cgroup v2; v1's on v1), which runsc made from the
    container's config. The same process carries on.
  - A detached `runsc run` hands the output file it is given to root, so the app cannot open it again inside the
    container as runc's wrapper does (`/run/weft/output`, which CRIU needs, decision 0052). Under gVisor the app
    keeps the output runsc hands it, and that path is not mounted.
  - Rootless runsc cannot start in a user namespace a config names, so an agent that is not root runs its apps as
    its own user under gVisor (gVisor's own kernel and user namespace stand between them and the server).
- **The platform.** `WEFT_GVISOR_PLATFORM` names gVisor's platform (`systrap`, `ptrace`, `kvm`). Unset, the agent
  makes one container on runsc's default as it starts; if that says nothing in 5 s (a machine that cannot give
  systrap what it needs, as nested virtual machines often cannot) it uses `ptrace`, which runs wherever runsc does,
  more slowly, and says which in its first lines: "apps run in containers under gVisor (runsc, on its ptrace
  platform), each held to its limits".
- **The network.** An app under gVisor is on the server's network (`--network=host`), so the router reaches it on
  loopback at its `PORT` as it reaches a runc app, and the install's nftables rule (decision 0076) still closes
  20000-29999 to all but the server.
- **Switching.** Each engine keeps its containers in a folder of its own (`<data>/containers` and
  `<data>/build-containers` for runc, `<data>/gvisor` and `<data>/gvisor-builds` for runsc). An agent started on one
  takes the other's containers over and stops them, so its apps start again under the engine it was told: nothing
  is left running that the agent no longer sees.
- **Freezing.** gVisor cannot checkpoint a sandbox on the server's network ("checkpoint not supported when using
  hostinet"), so an idle app under gVisor is stopped and woken fresh, as an app is where CRIU is missing, and the
  agent says why as it starts.
- **Apps from a Dockerfile.** An image app runs in a network of its own that pasta makes (decision 0077), in a user
  namespace pasta owns; runsc's gofer cannot join it ("error setting namespace of type user ... invalid argument").
  Under gVisor such an app is refused, with "an app from a Dockerfile does not run under gVisor yet:
  WEFT_RUNTIME=containers runs it in runc (decision 0107)" in its deploy's log; the server's other apps are not
  affected.
- **Next.** gVisor's own network (`--network=sandbox`) inside pasta's namespace would give image apps their network
  under gVisor and let gVisor checkpoint every app, the PRD's "gVisor checkpoint where enabled". Tried by hand here,
  runsc refused to mount the server's `/sys` in another network namespace and did not join the one named; that is
  the next step of this gap, not a difference left standing.

## Checked

- `weft-adapter-runc`'s tests under runsc (`with_runsc::`, 15 of them, and the runtime contract every runtime
  passes): the app sees gVisor's kernel (4.4.0) where the server's is 6.18; cannot read the agent's token or another
  app's build; answers on the loopback the router reaches; is held to its limits and raised in place; a frozen app
  is stopped with gVisor's reason; each build command runs under gVisor and leaves no container behind; a platform
  the machine cannot give is refused with why and leaves no container; a Dockerfile app is refused with its reason.
  `cargo xtask` runs them where runsc is installed, and leaves them out and says so where it is not. CI installs
  runsc (Ubuntu's `runsc` package, in universe from 24.04) and runs them.
- By hand, on `up.sh`'s stack: the agent restarted with `WEFT_RUNTIME=gvisor` picked `ptrace` (this machine's systrap
  never ran a process), took the runc apps over and served `appsdk` and the Next.js app `nxcache` (200). Inside
  one: kernel 4.4.0, uid 65534, no `/etc/weft/agent.env`, and its cgroup at 536870912 bytes, a quota of 100000 and
  1024 processes. `weft deploy appsdk` ran `npm install` under gVisor and the new revision served 200, its build
  container gone afterwards. Started again without the setting, the agent retired the gVisor apps to runc (all
  200), with no runsc process left.

## Consequences

- A server gets gVisor with one package (`apt install runsc`) and one setting; an app does not change.
- Under gVisor apps start more slowly and system calls cost more, the more so on `ptrace`; it is for teams that want
  the stronger wall, not the default.
- Until the next step, apps under gVisor are not snapshotted (they wake from a fresh start) and Dockerfile apps
  run only in runc.
