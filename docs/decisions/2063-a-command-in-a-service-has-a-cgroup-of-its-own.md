# 2063: A command in a service has a cgroup of its own, and makes way for the next

Date: 2026-12-29. Status: accepted. Adds to 2051. Beside 0132, 0214 and 0217.

## Question

A dump or a restore runs inside the service's container, next to the database (`Runtime::run_in`). `ServiceOps` asks that
nothing of it runs past its end, or the next restore writes beside it. How is what it started told from what the service
runs, also by an agent or a runtime service that starts after the last one died? And what does a second command do?

## Decision

1. **Each command runs in a cgroup inside its service's**, which `runc exec --cgroup` puts it in. A process cannot leave it,
   and it counts towards the service's memory and processes. What is stopped is that cgroup, so never the service's own.
2. **A command is over once its cgroup is removed**, which the kernel allows only when nothing runs in it. runc puts nothing
   in one that is gone, so a command that was still starting does not come late. It is removed however the command ended.
3. **The next command in a service stops the last.** A control plane asks for one at a time, so a second means that whoever
   asked for the first is gone, or that its end has passed. A runtime that starts stops what it finds in every service.
4. **The runtime service waits for no command**, neither to stop the service nor to move to a new release.

Its words can be read by every user of the server while it runs, as any program's can: a secret has no place in them.

## Not chosen

- **Its process group or its session**: a child leaves either with one call.
- **Following parents to children**: a child whose parent ended is the container's first process's, as the database's are.
- **Refusing the second command**: after an agent died, no backup or restore would run until the first one's limit, which
  is up to six hours.
- **Stopping it as the agent's connection closes**: an agent that is root has none, so there would be two ways to do it.
