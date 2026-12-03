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

## How to check

`cargo nextest run -p weft-adapter-runc snapshot` on a machine whose root has `CAP_SYS_RESOURCE` (CI's runners):
`snapshot::with_criu::takes_an_app_up_again_where_it_was` keeps a counter's memory across a snapshot.
