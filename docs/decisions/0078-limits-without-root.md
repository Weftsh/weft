# 0078: Apps held to their limits by an agent that is not root

Date: 2026-12-05. Status: accepted.

## Question

The PRD holds every app to "cgroup limits per app so one app cannot starve the server", and runs the agent as "a
non-root service user". Decision 0047 held containers to their limits only where the agent is root, so on every
server Weft installs, where the agent is the `weft` user, apps ran isolated but held to no limits: one app could
take the whole server's memory. How does an agent that is not root hold its apps to their limits?

## Decision

- **systemd hands the agent's unit its cgroup.** The unit says `Delegate=cpu memory pids`, so its cgroup
  (`/system.slice/weft-agent.service`) and the files that give its children controllers are the `weft` user's,
  and `DelegateSubgroup=agent`, so systemd starts the agent in a subgroup of it, `agent`, leaving the unit's own
  cgroup free of processes, as cgroup v2 asks of a cgroup that gives its children controllers.
- **Each container's cgroup is made beside the agent's**: an app's at `<unit cgroup>/<container>`, a build
  command's at `<unit cgroup>/builds/<container>`. runc, running as the agent's user, makes them, holds each to
  the same limits root's are held to (memory, and swap where the kernel counts it, CPU and processes), and changes
  them in place (`runc update`) when an app is promoted. What a container uses, and the processes that are its, are
  read from its cgroup as root's are, so an app counts as serving only on a socket its own processes hold.
- **The agent finds it as it starts** (`weft-adapter-runc`'s `delegation`): cgroup v2, its own cgroup a subgroup
  named `agent` of one its user owns, with the cpu, memory and pids controllers handed to it. Anything left running
  in the unit's cgroup itself, as an earlier agent's containers were before their unit was handed it, is moved into
  `agent`, and the controllers are turned on for the containers' cgroups. A container an earlier agent made
  without a cgroup of its own is started again, once, in one.
- **Where it is handed none, the agent says why** as it starts ("apps run in containers, isolated but held to no
  limits: the agent is not root, and ..."), naming what is missing: cgroup v2, `Delegate=`, or `DelegateSubgroup=`,
  which systemd has from version 254. On an older systemd (Ubuntu 22.04's 249, Debian 12's 252, which the check
  before an install refuses since decision 0091) the agent starts in the unit's cgroup itself, which then cannot give its children controllers without systemd refusing to start the
  next agent there, so it holds nothing, and says so: install it on Ubuntu 24.04 or Debian 13, or later, to hold
  apps to their limits.
- **Root's way is unchanged**: an agent that is root makes its containers' cgroups under `/weft`, as before.

## Why

- It is what systemd's delegation is for: a service that manages its own processes' cgroups without being root.
  The unit's cgroup is the only part of the server's hierarchy the agent may change, and every container stays in
  it, so nothing the agent does can reach another service's cgroup.
- Running the agent as root would also hold apps to their limits, but would run builds and everything the agent
  does as root, which the PRD's security defaults refuse.
- `KillMode=process` (decision 0034) still lets containers outlive an agent restart: they are in cgroups of their
  own beside `agent`, and the next agent is started in `agent` again. But systemd does not leave their limits
  alone: on CI, after `systemctl restart`, a container still running had `memory.max`, `pids.max` and `cpu.max` back
  at `max`. So the runtime keeps each container's last limits beside its record (`<id>.limits`), and the next agent,
  taking the container over, sets them again before anything else.

## How it is checked

- Unit tests of how the agent finds its cgroup and says why not, on cgroup trees made of files.
- On CI's runners (systemd on cgroup v2, as root): a unit made as the install makes the agent's runs runc as
  `nobody` with a `config.json` this adapter wrote for an agent that is not root; the container's `memory.max`,
  `pids.max` and `cpu.max` are its limits, a `runc update` as `nobody` raises them, and after `systemctl restart`
  the container runs on with the new main process in `agent`, and is held to its raised limits again once the
  limits the runtime kept are set, as the next agent sets them. A runtime test takes over a container whose limit
  was changed behind its back and finds it held to the limit it last set. And processes left in a real cgroup
  are moved out of it before its children are given their controllers, which the kernel refuses while they are
  there. `cargo xtask` leaves these out where systemd 254 on cgroup v2 is not running the machine, loudly (this
  cloud sandbox: cgroup v1 without systemd); CI fails without them.
