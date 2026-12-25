# 106. An agent that is not root, through the runtime service

What a server Weft installs will run (decision 0132): the agent as a user of its own, and apps in containers that
the root runtime service makes for it, so they are held to their limits and can be snapshotted. Here, by hand: the
service as root (`weft-agent runtime`, with `WEFT_DATA_DIR`, `WEFT_RUNTIME_HOME` and `WEFT_RUNTIME_SOCKET` naming
folders under `/tmp/weft-rs`), an in-memory control plane on :4790, and the agent and the router as `ubuntu`, the
agent with the same `WEFT_RUNTIME_SOCKET`. acme/hello is a Procfile app (`web: node server.js`) whose answer counts
the requests it has had.

```sh
# the service: "apps run in containers, each held to its limits"; "frozen apps are stopped, and started afresh when
#   woken", error="runc runs here without CAP_SYS_RESOURCE, which CRIU needs" (this sandbox's root); "answering the agent"
#   path=/tmp/weft-rs/data socket=/tmp/weft-rs/run/socket, a socket only ubuntu may open (srw------- ubuntu)
# the agent: "apps run in the runtime service, and apps from an image in the agent's own" socket=/tmp/weft-rs/run/socket
$W projects create hello --repo acme/hello && $W deploy hello && ready hello
r hello.weft.localhost /    # hello from the runtime service, hit 1
runc --root /tmp/weft-rs/home/containers/state list   # prj_….rev_….web running, owner root
runc --root /tmp/weft-rs/data/containers/state list   # nothing: the agent's own runtime runs no app
# the app's process is ubuntu's, in /weft/<id> of every hierarchy: memory.limit_in_bytes 536870912, pids.max 1024
$W projects update hello --freeze-production 1   # 50 s later the service's container is gone
r hello.weft.localhost /    # hello from the runtime service, hit 1: woken in 139 ms, started afresh in the service
# the agent stopped (SIGTERM) and started again: the app's pid unchanged, and the next answer "hit 3"
```

The agent had nothing of its own to stop: its runtime found the app in the service as it started and left it there.
A pin of a build the service mounted was left behind when the container was deleted with runc directly; the service,
started again, took it away (no mount under `/tmp/weft-rs` afterwards). The first deploy failed with git's "dubious
ownership" because the test repository was root's, which `ubuntu` may not read as its own: chowned, it built. Last run
8 December 2026, without snapshots, which this sandbox's root cannot take.

Then the service following the agent's releases, as `weft-runtime.service` runs it: `0.0.1`, `0.0.2` and `0.0.3` of
this tree built with a throwaway release key, published as the Release workflow publishes them and served on :8097;
the service started from its own copy, `/tmp/weft-rs/programs/0.0.1/weft-agent` (root's), by a loop that starts it
again two seconds after it exits, as `Restart=always` does, with `WEFT_RUNTIME_PROGRAMS` and `WEFT_RELEASES` naming
them.

```sh
runuser -u ubuntu -- ln -sfn 0.0.2 /tmp/weft-rs/data/releases/current   # what the agent's move leaves, and all the service reads
# 45 s later: moving to the release the agent runs version="0.0.2", "service exited 0", weft runtime service version="0.0.2"
ls /tmp/weft-rs/programs   # 0.0.2 current: root's, 0755, the agent's program alone, 0.0.1's copy gone
r hello.weft.localhost /   # hello from the runtime service, hit 2: the same container, pid 29676
# the link back to 0.0.2 once the service ran 0.0.3: a minute later it still ran 0.0.3
# 0.0.4 signed with another key: cannot move to the release the agent runs version="0.0.4" error=".../SHA256SUMS is not
#   signed with Weft's release key", and the service stayed on 0.0.3
```

The first move showed a fault: in the two seconds the service was gone, the agent read "no processes" from it and
tried twice to start the app again ("the runtime service ... did not answer: Connection refused"). Nothing came of it,
since the service was not there to take the start, and a start of a running app with the same spec does nothing; but an
agent that takes a restart for its apps stopping is wrong. The agent's calls now wait for the service to answer again,
15 s at most, and the service, about to exit, waits for the calls under way. Moved to 0.0.3 the same way, the agent
said nothing at all, and the app answered "hit 4".

## Last run

- Date: 2026-12-08
- Flow: An agent that is not root, through the runtime service (decision 0132): the service as root, the agent and the router as `ubuntu`; a Procfile app in a container of the service's, root's, held to its limits; frozen and woken (started afresh, as this sandbox's root cannot snapshot); the agent restarted with the app untouched. Then the service moving to each release the agent moves to: built as 0.0.1 from its own copy, the agent's link moved to 0.0.2 and then 0.0.3, each fetched and checked by the service itself, the copy before removed, the app's process the same throughout and the agent saying nothing of the restart (after a fix); the agent's link back to 0.0.2 left the service on 0.0.3, and a 0.0.4 signed with another key was refused
- Result: Pass, after a fix
