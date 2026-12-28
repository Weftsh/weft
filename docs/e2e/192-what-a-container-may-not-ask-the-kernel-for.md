# 192. What a container may not ask the kernel for

A build runs code nobody at the team read, and under runc the kernel is the server's. Every container, app, build,
one-off command or cron, now refuses a new user namespace, `clone3`, io_uring, eBPF, the keyrings, `userfaultfd` and
`perf_event_open` (decision 0188), as a kernel without them would answer. A control plane on Postgres, one server whose
agent runs containers as root, and shop, whose release phase and web process each run a probe of those calls:

```sh
python3 -I probe.py      # as nobody on the machine: unshare(CLONE_NEWUSER) ok, keyctl ok, bpf EPERM, clone3 EINVAL
weft deploy shop
weft logs shop           # the release phase: unshare(CLONE_NEWUSER) EPERM, keyctl ENOSYS, bpf ENOSYS, clone3 ENOSYS
curl -H 'Host: shop.weft.localhost' :18992/  # weft-bare-host: own control plane (#1554); the app: the same, "a thread started"
weft run shop "python3 -I probe.py"           # a one-off command: the same
grep Seccomp /proc/<app pid>/status           # Seccomp: 2, Seccomp_filters: 1
```

Last run 13 December 2026: see below.

## Last run

- Date: 13 December 2026
- Flow: What a container may not ask the kernel for (decision 0188): this build's control plane on Postgres (127.0.0.1:4797, a database of its own), a server connected as 127.0.0.1 whose agent runs as root with runc 1.3.4 (apps and builds in containers, "frozen apps are stopped, and started afresh when woken": this sandbox's root lacks `CAP_SYS_RESOURCE`), its data on a tmpfs, its router on :18992, and shop from acme/shop: a Procfile whose release phase and web process (a Python server that runs it on each GET) both run probe.py, which asks the kernel for `unshare(CLONE_NEWUSER)`, `keyctl`, `bpf` and `clone3`, then starts a thread. On the machine itself, as `nobody`: "unshare(CLONE_NEWUSER) ok, keyctl ok, bpf EPERM, clone3 EINVAL". `weft deploy shop`: running, "runs: a web process". `weft logs shop`, the release phase in its build container: "probe as uid 65534: unshare(CLONE_NEWUSER) EPERM, keyctl ENOSYS, bpf ENOSYS, clone3 ENOSYS, a thread started". The app through the router (`Host: shop.weft.localhost`): the same line. `weft run shop "python3 -I probe.py"`: the same line. The app's processes read `Seccomp: 2`, `Seccomp_filters: 1` in `/proc/<pid>/status`. The test that tries it from a build fails against the profile before (keyctl, clone and unshare answered) and passes with this one; CRIU's own tests cannot run here (no `CAP_SYS_RESOURCE`) and run on CI.
- Result: Pass
