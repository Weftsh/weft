# 31. A frozen app's snapshot

`acme/counter` (`tools/e2e/repos.sh`) is a Node server that answers how many requests it has answered, counted in
memory. `$W projects create counter --repo acme/counter && $W projects update counter --freeze-production 1 && $W
deploy counter && ready counter`, then `r counter.weft.localhost /` twice: `1`, `2`.

As `up.sh` runs it, the agent says "frozen apps are stopped, and started afresh when woken" with
`error="the agent lacks CAP_SYS_RESOURCE, which CRIU needs"` (this sandbox's root cannot have it). A minute idle, the counter is in
`$E/data-a/frozen.json`, `runc list` has no container for it, and `$E/data-a/snapshots` was never made. The next
request woke it in 0.69 s, answering `1`: started afresh.

The snapshot path needs a scratch agent whose apps run as root inside their containers and whose probe ignores
`CAP_SYS_RESOURCE` (`docs/solutions/criu-and-runc.md`, never committed). With it, the agent says "frozen apps are
snapshotted with CRIU, and woken where they were". The first freeze could not snapshot the counter, and said so in
its logs (`$W logs counter`, under `freeze`): "could not take a snapshot of … so it will start afresh: …
(anon_inode:[io_uring])". Node's libuv opens an io_uring whatever `UV_USE_IO_URING` says, and CRIU cannot
save one: containers now refuse io_uring (seccomp), and libuv goes on without it. Run again, a minute idle froze it
with a 34 MB image in `snapshots/<process>/` (`drwx------`, root's) and `<process>.json` holding its port, and no
container running; `r counter.weft.localhost /` woke it in 0.14 s (0.18 s the second time) answering `3`, then
`4`: the same process, where it was. `snapshots/` was empty afterwards and `frozen.json` clear.

Frozen again, then the whole stack stopped and started (`down.sh`, `up.sh`) once the record was written: the next
agent woke it from the snapshot the last one took, `3` after `2`, in 0.12 s. Stopped instead the moment
`frozen.json` named it, before the checkpoint had finished: an image was left with no record, the wake started it
afresh (`1`), and the next reconcile removed the image, as `specs/tla/Snapshots.tla` has it.

The adapter's snapshot tests run on CI's runner with real CRIU, apps as `nobody`; there they found what this
sandbox could not show (its mounts are private and its kernel has no configfs): a container's mounts are private,
and `/sys` is shown without what the server mounts under it. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: A frozen app's snapshot: the counter app frozen after a minute idle and woken by a request, keeping its count where the agent can snapshot it (0.14 s), started afresh with a line in its logs where it cannot; a snapshot taken by one agent restored by the next after the whole stack restarts; an agent stopped mid-checkpoint leaves nothing that is restored
- Result: Pass (decision 0052), after two fixes found here (Node's io_uring, the cgroup mount on a systemd host); the snapshot path with a scratch build, as this sandbox's root cannot save a `nobody` app
