# 0062: Each build command runs in a container of its own

Date: 2026-12-04. Status: accepted. Departs from the PRD's "rootless BuildKit": the maintainer is asked.

## Question

A build runs the repository's install, build and release commands, and every install script of every dependency.
Until now they ran as plain processes of the agent's user (`ShellRunner`), with a clean environment but nothing
else between them and the server: on the servers Weft installs, the agent is the `weft` user and
`/etc/weft/agent.env` is readable by the `weft` group, so a build (or a dependency's `postinstall`) could read the
agent's token, and with it claim the team's jobs, read their variables and report as the server. It could also read
every other revision's build and variables under `/var/lib/weft`. Apps were shut off from all of this a day earlier
(decision 0047); builds, which run more code nobody has read, were not. What should a build run in?

## Decision

- **A runc container per command** (`BuildContainers`, in `weft-adapter-runc`), made as an app's is: an empty,
  read-only root; the system's programs and libraries, a list of files from `/etc` (never `/etc/weft`, `/etc/shadow`
  or SSH's keys) and the language runtimes the agent finds on its `PATH`, read-only; the build's whole checkout,
  read-write, at the path it has on the server (at `/weft/build` since decision 0156), so a monorepo's install at
  its root works from a project's root directory; and a `/tmp` of its own on the server's disk (not in memory, where
  a package manager's cache would count against the build's memory), which is its `HOME`. Its own process, IPC, host name, mount and cgroup namespaces; no
  capabilities, no new privileges, io_uring refused. The server's network, which an install needs.
- **Not BuildKit.** BuildKit builds images from a Dockerfile. Weft's builds have no image: a revision is a folder on
  the server, served by the router or run by runc (decision 0047), and the commands are the repository's own. What
  the PRD asks of rootless BuildKit here is that the build cannot reach what it should not, which a container gives
  with the runtime the agent already uses. BuildKit, and an image, arrive with Dockerfile builds.
- **Held to `AppLimits::BUILD`** when the agent is root: 3 GB of memory with swap, two cores and 4096 processes for
  each command, more than any app gets (a Next.js build wants about two gigabytes) but a ceiling on each. A command
  stopped for its memory says so after its output: the container's first process reads its own cgroup's
  `oom_kill` count (`memory.events` on cgroup v2, `memory.oom_control` on v1, where a parent does not count its
  children's) and names the limit.
- **Whose.** As root, the build runs as nobody, who is given the checkout first (the agent's clone is root's): every
  file in it, walked without following a link, so a repository's link to `/etc/shadow` changes the link and nothing
  else. Its apps then run as nobody too, as they did when the build was root's. An agent that is not root (the
  servers Weft installs) makes each container in a user namespace of its own user, as it does for apps: isolated,
  held to no limits.
- **Its time limit stops everything in it.** At the limit the container's first process is killed, which takes every
  process in its namespace with it; the agent's own runner, which writes the log, keeps the tail and names the
  command as the repository wrote it, is handed the line that starts the container (`CommandSpec::wrapper`) and only
  waits.
- **Nothing is left.** Each command's container, bundle and `/tmp` are removed as it ends; an agent started after one
  stopped mid-build removes whatever that one left (the build's lease runs out and it is built again).
- **Chosen with the apps' runtime** (`WEFT_RUNTIME`): builds go in containers wherever apps do, once a test build has
  said a word in one as the agent starts; under `either` they fall back to plain processes, saying why, and under
  `containers` the agent refuses to start without them.
- **Output and errors in order.** runc in the foreground copies a container's output and errors through two pipes,
  which interleaved by chance (a test caught it); the container's first process joins them before anything runs.

## Checked

- The adapter's tests make real containers, as root (`cargo xtask` under `sudo -n`, as CI): a command runs in its
  checkout with its variables as nobody, who is given the checkout; it cannot read a stand-in for the agent's token,
  another project's build or the containers' own state; it sees fewer than eight processes, has no capabilities and
  cannot write to `/usr`; a command that runs past its limit is stopped with what it started, in about its limit; a
  command held to 64 MB that reads 400 MB is stopped and says so, and the next failure is not put down to memory; a
  link in the checkout to a root-only file outside reads nothing and leaves that file root's; a folder outside the
  checkout is refused; output and errors keep their order over twenty runs (failing without the fix); the start-up
  check leaves nothing; a container a stopped agent left running is removed by the next.
- By hand, end to end: see `docs/e2e.md`, flow 45.

## Consequences

- `ShellRunner` stays the runner for laptops, the behaviour tests and servers where runc cannot run, and runs the
  line that starts each container on servers where it can.
- A package manager's cache is fresh for every command (its `/tmp` goes with it): installs fetch again until the
  build cache (PRD, "Build cache") keeps one per project, outside the checkout.
- A build reaches the network as the server does, the router and its own team's apps on the loopback included. Only
  one team's apps ever run on a server (decision 0041).
