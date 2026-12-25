# 26. Apps in containers

On the stack as `up.sh` starts it (root, runc installed), after flow 2: `runc --root $E/data-a/containers/state list`
shows one container per web process, named `<project>.<revision>.web`. Its limits are in the cgroup
(`/sys/fs/cgroup/memory/weft/<id>/memory.limit_in_bytes`, `pids/weft/<id>/pids.max`, `cpu/weft/<id>/cpu.cfs_quota_us`
on cgroup v1): 536870912, 1024 and 100000 for production. Inside (`runc ... exec <id> sh -c '...'`): `id` is
`nobody`, `find $E -maxdepth 4` shows only the path to its own build, `$E/agent-token` is not there, `touch /usr/x`
is refused as a read-only file system, every capability set is zero, and `node` is `/opt/node22/bin/node` (Node
here is installed outside `/usr`).

Push a branch `feature/login` to `$E/git/acme/shop.git` and `$W deploy shop --branch feature/login`: its container
is held to 268435456, 256 and 50000. `$W promote shop <its id>`: within a second the same container (the same pid in
`runc list`) is held to production's 536870912, 1024 and 100000, and `r shop.weft.localhost /cart` answers from it.
Flows 2, 4 (rollback and promote) and 12 then run as written, with `runc list`'s pids in place of `pgrep`'s.

The first run failed twice. The agent made its data folder under the session's `umask 077`, so a container's root
folder could not be read by the app's user ("exec: sh: executable file not found"): runc and the root folder are now
made readable whatever the agent's umask, and `up.sh` starts the agent under 022, as systemd does. Then Node,
installed in `/opt/node22` here, was not in the container ("npm: not found"): the folder a runtime the agent's
`PATH` finds is installed in is now shown read-only. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: Apps in containers: the shop app as `nobody`, seeing only its own build, held to production's memory, CPU and processes; a preview held to less, raised in place when promoted
- Result: Pass, after two fixes (a root folder the app could not read under the agent's umask, Node installed outside `/usr` not found)
