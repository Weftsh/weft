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
    container's config (or, for an agent that is not root, the shell that started runsc made). The same process
    carries on.
  - A detached `runsc run` hands the output file it is given to root, so the app cannot open it again inside the
    container as runc's wrapper does (`/run/weft/output`, which CRIU needs, decision 0052). Under gVisor the app
    keeps the output runsc hands it, and that path is not mounted.
  - An agent that is not root starts runsc inside the user and network namespaces pasta made for the container
    (`nsenter --target <pasta's holder> --user --net --preserve-credentials`), as its own user: runsc's gofer cannot
    open a user namespace a config names from one of its own ("error opening /proc/<pid>/ns/user: permission
    denied"), and inside pasta's it already holds the capabilities it needs, so it makes no user namespace of its
    own, to which Ubuntu from 24.04 would give none. `--preserve-credentials` because pasta's namespace refuses
    `setgroups`. The container runs as the root of that namespace, which is the agent's user on the server and owns
    the build, as under runc. Only `run` is given `--rootless`; `list`, `state`, `kill` and `delete` are the agent's
    own calls, from outside those namespaces.
  - runsc run rootless makes no cgroup at all: it reads none of the config's, and its sandbox would stay in the
    agent's own cgroup, held to nothing. So the shell that starts it, as the agent's user, makes the container's
    cgroup beside the agent's in the one systemd hands its unit, writes its limits there and moves itself into it
    before it starts runsc (`limits::entered`): runsc, its gofer and its sandbox, and the app in them, are held from
    their first instruction, and the agent raises the limits in place as under root. Builds' cgroups are made under
    `builds` there, which the agent makes with its controllers on as it starts (runc made it on its way, runsc does
    not). Once the container is deleted, its cgroup is removed. An agent handed no cgroup holds its containers to no
    limits, as under runc.
- **The platform.** `WEFT_GVISOR_PLATFORM` names gVisor's platform (`systrap`, `ptrace`, `kvm`). Unset, the agent
  makes one container on runsc's default as it starts; if that says nothing in 5 s (a machine that cannot give
  systrap what it needs, as nested virtual machines often cannot) it uses `ptrace`, which runs wherever runsc does,
  more slowly, and says which in its first lines: "apps run in containers under gVisor (runsc, on its ptrace
  platform), each held to its limits".
- **A runsc that works, or none.** That first container runs eight commands, each started and waited for by its
  shell, before it says its word, as a build or an app does at once. A runsc whose sandbox dies as a shell waits is
  refused as the agent starts, with what the container said and, under gVisor, where a runsc that works comes from
  (gVisor's own apt repository), rather than taken and found broken by each app and build.
- **The network.** An app under gVisor has a network of its own, as under runc (decision 0166): pasta makes its
  namespaces and forwards in only its `PORT`, where the router reaches it on the server's loopback, and its caller
  port for calls to its team's other apps (decision 0167), and out only the proxy the server names; gVisor's kernel
  takes that network as its own (`--network=host`, run inside it). Where the agent is root, the container's config
  joins pasta's network namespace; where it is not, runsc is started inside it (above). So does each build, one-off
  command and cron. Under gVisor, as under runc, an app or build reaches no other app's port and nothing else on the
  server's loopback. Until this, gVisor's apps were on the server's own network and reached every app's port there.
- **Switching.** Each engine keeps its containers in a folder of its own (`<data>/containers` and
  `<data>/build-containers` for runc, `<data>/gvisor` and `<data>/gvisor-builds` for runsc). An agent started on one
  takes the other's containers over and stops them, so its apps start again under the engine it was told: nothing
  is left running that the agent no longer sees.
- **Freezing.** gVisor cannot checkpoint a sandbox on a network it was handed ("checkpoint not supported when using
  hostinet"), as each app's is, so an idle app under gVisor is stopped and woken fresh, as an app is where CRIU is
  missing, and the agent says why as it starts.
- **Apps from a Dockerfile.** An image app runs in a network of its own that pasta makes (decision 0077), in a user
  namespace pasta owns; runsc's gofer cannot join it ("error setting namespace of type user ... invalid argument").
  Under gVisor such an app is refused, with "an app from a Dockerfile does not run under gVisor yet:
  WEFT_RUNTIME=containers runs it in runc (decision 0107)" in its deploy's log; the server's other apps are not
  affected.
- **Next.** gVisor's own network stack (`--network=sandbox`) inside pasta's namespace would let gVisor checkpoint
  every app, the PRD's "gVisor checkpoint where enabled", and starting runsc inside pasta's namespaces, as an agent
  that is not root does, may give image apps theirs. Tried by hand here, runsc on its own stack refused to mount the
  server's `/sys` in another network namespace and did not join the one named; that is the next step of this gap,
  not a difference left standing.

## Checked

- `weft-adapter-runc`'s tests under runsc (`with_runsc::`, 20 of them, the runtime contract every runtime passes
  among them): the app sees gVisor's kernel where the server's is 6.18; cannot read the agent's token or another
  app's build; answers on the loopback the router reaches, and reaches neither another app's port nor anything else
  on the server's loopback; calls its team's other apps by name through its caller port; is held to its limits and
  raised in place; a frozen app is stopped with gVisor's reason; each build command runs under gVisor in a network
  of its own, reaching no app and only the proxy the server names, and leaves no container behind; a platform the
  machine cannot give is refused with why and leaves no container; a Dockerfile app is refused with its reason; and,
  for an agent that is not root (`not_root::`), the app runs in the network pasta made for it, as the root of its
  namespace, and what it writes in its build is the agent's user's. With runsc started outside pasta's namespaces
  (`entering()` left empty) that test fails: the app is on the server's own network, where pasta already holds its
  port. One more, `delegation::on_systemd::with_runsc::`, holds the containers of an agent that is not root to their
  limits in the cgroup systemd hands its unit, and raises them there. It failed the first time it ran, on CI (run
  48467101412): `memory.max` was empty where 268435456 was wanted, the unit's cgroups were `.control` and `agent`
  alone, and runsc's sandbox, gofer and sentry were all in `agent`, as runsc run rootless makes no cgroup; the shell
  that starts runsc now makes it and enters it first. `cargo xtask` runs them where runsc (and, for
  the last, systemd) is, and leaves them out and says so where it is not. Here, releases 20230807 and 20261207.2 pass
  every one but the last, which needs systemd and runs on CI.
- On CI, Ubuntu 26.04's `runsc` package (release 20240729) crashed on GitHub's runner: its sentry panicked with
  `running on goroutine 824633732608 (task goroutine for kernel.Task ... is 0)` as a shell waited for a command it
  had started. gVisor checks that a task runs on its own goroutine by reading the goroutine's id at a fixed place in
  Go's runtime, and the "id" it read, 0xc000002e00, is a heap address: that build reads another field there. CI
  installs gVisor's own release 20261207.2 instead (`.github/workflows/ci.yml`), checked against the sum gVisor's apt
  index gives for it; the 15 tests there were then passed on the runner (run 48459023053).
- By hand, as root, on `up.sh`'s stack (10 December 2026, release 20261207.2 on its default platform, systrap): the
  agent restarted with `WEFT_RUNTIME=gvisor` took the runc apps over (`runc list` empty after) and served `front`
  and `site` (200). Inside `shop`'s container: kernel 4.19.0-gvisor, uid 65534; its own port answered, and `front`'s
  port, the router (8080), the control plane (4700) and Postgres (55432) were refused; `/etc/hosts` named
  `front.internal`, `shop.internal` and `site.internal`, and calls by name from `front` to `shop` and `site`, and
  from `shop` to `front` and `site`, all answered 200. `weft deploy shop` ran `npm install` under gVisor (834 ms),
  the new revision ran and the old one was gone, no build container was left, and `front` reached the new `shop`.
- By hand, an agent that is not root (a user of its own, `wefttry`, on cgroup v1, so held to no limits, which it
  said), with its router, on a control plane in memory: `shop` and `front` in one network, built and served through
  the router (200 each). Inside each: its own port answered, and the other's port, the control plane, the router, the
  git stand-in and Postgres were refused; `shop.internal` and `front.internal` answered 200 from both. The app ran
  as uid 0 with no capabilities, `/etc` read-only; a file it wrote in its build was `wefttry`'s on the server; pasta
  and runsc ran as `wefttry`.
- First, on 7 December, with release 20230807 on `ptrace` (that machine's systrap never ran a process): the agent
  took the runc apps over and served `appsdk` and the Next.js app `nxcache` (200); inside one, kernel 4.4.0, no
  `/etc/weft/agent.env`, and its cgroup at 536870912 bytes, a quota of 100000 and 1024 processes. Started again
  without the setting, the agent retired the gVisor apps to runc (all 200), with no runsc process left.

## Consequences

- A server gets gVisor with one package (`runsc`, from gVisor's own releases where the distribution's crashes, as
  Ubuntu 26.04's does) and one setting; an app does not change.
- Under gVisor, as under runc, each app and build is in a network of its own: an app reaches its own port, its team's
  apps its networks hold by name, and the proxy, and nothing else on the server.
- Under gVisor apps start more slowly and system calls cost more, the more so on `ptrace`; it is for teams that want
  the stronger wall, not the default.
- Until the next step, apps under gVisor are not snapshotted (they wake from a fresh start) and Dockerfile apps
  run only in runc.
