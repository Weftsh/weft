# CRIU and runc: checkpointing a container with no image

## What we saw

Checkpointing an app's runc container (`runc checkpoint --image-path <dir> <id>`) and restoring it
(`runc restore --detach --image-path <dir> --bundle <bundle> <id>`), in this order:

1. The checkpoint failed with `Can't lookup mount=... for fd=1 path=/var/lib/weft/.../<id>.log`.
2. Once that was fixed, the restore failed in CRIU's mount engine ("mount-v2"), remounting the container's bind
   mounts of the server's own folders (`/usr`, `/etc/...` read-only).
3. Putting `mntns-compat-mode` in CRIU's options for both steps failed the checkpoint: "mntns-compat-mode only
   valid on restore".
4. In the cloud sandbox, any app not running as root failed to checkpoint with `Can't get rlimit: Operation not
   permitted`.
5. On GitHub's runner, every checkpoint failed with `Mount 492 ./sys/fs/cgroup (master_id: 8 shared_id: 0) has
   unreachable sharing. Try --enable-external-masters.`, where the sandbox had passed.
6. Then, there: `FS mnt ./sys/kernel/config dev 0x15 root / unsupported`.
7. A Node app, frozen through the whole stack: CRIU could not parse a file it had open,
   `anon_inode:[io_uring]`, then `Can't open <pid>'s mapfile link`.
8. On fresh Debian 13 and Ubuntu 26.04 machines (the VM test, `tools/vm-test.sh`), the first wake of a snapshotted
   app failed, and so did everything runc started after it: `runc run failed: no cgroup mount found in mountinfo`.
   The server itself had lost its `/sys/fs/cgroup`. CI's runner, with the same runc and CRIU, never showed it.

## Why

1. runc ran the container with its stdout and stderr on a file the agent opened outside it. CRIU saves every open
   file by the mount it is on, and that file's mount is not in the container's mount namespace.
2. Weft's containers have no image: their root is an empty folder and everything they see is a bind mount, some
   read-only. CRIU 4's newer mount engine fails to remount those as they were; its first engine
   (`mntns-compat-mode`) takes them as they are.
3. That option is a restore option only, and CRIU reads one options file (`org.criu.config`, named in the
   container's config) for both steps.
4. CRIU reads the app's resource limits with `prlimit`, which for another user's process needs `CAP_SYS_RESOURCE`.
   The sandbox's root does not have it in its bounding set (`CapBnd: 000001fffeffffff`, bit 24 clear), so nothing
   run here can.
5. systemd makes every mount on a host shared, and runc's default (`rslave`) makes each of the container's mounts a
   replica of one outside it. CRIU cannot save a mount whose master it cannot see. The sandbox's mounts are
   private (no systemd), so nothing there had a master.
6. The container bound the server's `/sys` with everything mounted under it (`rbind`): on a runner that is
   configfs, debugfs, tracefs, securityfs and more, and CRIU cannot save configfs. runc tells CRIU that a bind mount
   is outside the container, but not the mounts an `rbind` brings along.
7. Node's libuv opens an io_uring to batch `epoll_ctl`, whatever `UV_USE_IO_URING` says (libuv 1.51), and CRIU
   cannot save one.
8. Before CRIU restores a container, runc mounts each of its bind mounts under the container's root, recursively, in
   the mount namespace runc itself runs in, and takes them away again lazily (`prepareCriuRestoreMounts`). A bind of a
   shared mount joins its peer group, so its copy of the server's `/sys` is a peer of the server's own; taking away the
   copy's `/sys/fs/cgroup` is propagated to its peers, and the server's own goes too. Under systemd every mount is
   shared. On CI's runner the snapshot tests passed, so its jobs' mounts are not peers of the machine's (mounts that
   are its slaves would explain it); the test below makes them shared, as a server's are.

## What fixed it

1. Each container sees its own output file at `/run/weft/output` (a bind mount of the file the agent reads), and its
   first process sends the app's output there (`exec >>/run/weft/output 2>&1`). runc gives the container's user its
   stdio file, so the app, as `nobody`, may open it.
2. and 3. The options file is written before each step: `tcp-established` before a checkpoint, `tcp-close` and
   `mntns-compat-mode` before a restore (`crates/adapters/runc/src/snapshot.rs`).
4. Nothing here: the snapshot tests run where root has the capability (CI, real servers), and `cargo xtask` leaves
   them out locally, loudly. To try the mechanics in the sandbox, run the app as root inside its container (patch
   `owner` in `runtime.rs` to answer `(0, 0)` and the probe to ignore `CAP_SYS_RESOURCE`, never committed).
5. The container's mounts are private (`"rootfsPropagation": "rprivate"` in its config). To see the failure in the
   sandbox, share its mounts as systemd would (`mount --make-rshared /`), run the snapshot tests with the patch in
   4, and put them back afterwards (`mount --make-rprivate /`).
6. As root, `/sys` is bound alone (`bind`); its cgroups are mounted by runc as before. A container in a user
   namespace keeps `rbind`, since the kernel will not bind a folder without the mounts that cover it there, and it
   is never snapshotted. configfs is not in the sandbox's kernel; debugfs, tracefs and securityfs mounted under its
   `/sys` show the `rbind` carrying them in (`shows_the_servers_sys_without_what_is_mounted_under_it`).
7. The container's seccomp profile answers the io_uring calls with `ENOSYS`, as a kernel without io_uring would,
   and libuv goes on with plain epoll. Docker's default profile denies io_uring as well.
8. `runc restore` runs in a mount namespace of its own, private (`unshare --mount --propagation private`), so what it
   mounts and takes away there reaches nothing of the server's. To see the propagation without CRIU, in a throwaway
   namespace: `unshare -m --propagation unchanged sh -c 'mount --make-rshared /; mkdir -p /tmp/x/sys; mount --rbind
   /sys /tmp/x/sys; umount -l /tmp/x/sys; findmnt /sys/fs/cgroup'` finds nothing.

## How to check

`cargo nextest run -p weft-adapter-runc snapshot` on a machine whose root has `CAP_SYS_RESOURCE` (CI's runners):
`snapshot::with_criu::takes_an_app_up_again_where_it_was` keeps a counter's memory across a snapshot, and
`takes_a_node_app_up_again_where_it_was` a Node one's. `runs_node_without_an_io_uring_which_the_kernel_refuses_it`
runs anywhere the container tests do. `restores_an_app_without_taking_away_what_the_server_has_mounted` runs itself
again in a mount namespace cut off from the machine's and then shared throughout, as a server's under systemd are,
and fails if a restore takes away its `/sys/fs/cgroup`; with the patch in 4, it runs in the sandbox too.
