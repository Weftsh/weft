# 0188: What a container may not ask the kernel for

Date: 2026-12-13. Status: accepted. Adds to decisions 0047 (apps in runc containers), 0052 (snapshots of frozen apps),
0062 (builds in containers) and 0107 (apps under gVisor).

## Question

Apps, builds, one-off commands and command crons each run in a runc container with no capabilities and no new
privileges (0047, 0062), and its seccomp profile refused only io_uring, for CRIU (0052). 0047 left a fuller profile for
later, since what a profile would refuse mostly needs a capability first (the threat model's gap 11). That holds for
mounting, loading modules or rebooting, not for the calls an unprivileged process may make and most of the last years'
local exploits went through. A build runs code nobody at the team read (a dependency's install script), and under runc
the kernel is the server's. Tried from inside a build, before this decision: `clone` and `unshare` made a user
namespace, in which a process is root of its own namespaces and reaches netfilter, mounts and the rest of what a
server's root alone should; `keyctl` reached the kernel's keyrings; and `perf_event_open`, `bpf` and `userfaultfd` were
answered by the kernel itself, refused there only where the server's settings refuse them.

## Decision

Every container is given one profile (`crates/adapters/runc/src/seccomp.rs`), root agent or not. It allows everything
but these, as Docker's default profile refuses them to a container without capabilities:

- **A new user namespace**: `unshare` or `clone` with `CLONE_NEWUSER` answers `EPERM`, as a kernel that allows none
  does. With it refused, every other new namespace needs `CAP_SYS_ADMIN`, which no container has. Chrome and
  bubblewrap then run without their sandbox, as they do in Docker; Weft's own screenshots already start Chrome with
  `--no-sandbox`.
- **`clone3`** answers `ENOSYS`: its flags are in memory a filter cannot read, and the C library then makes the same
  thread or process with `clone`, whose flags it can. Docker's default profile answers it the same way.
- **io_uring** (as before, for CRIU), **eBPF** (`bpf`), **the kernel's keyrings** (`keyctl`, `add_key`,
  `request_key`), **`userfaultfd`** and **`perf_event_open`** answer `ENOSYS`, as a kernel built without them does, so a
  program that can do without one goes on, as Node's libuv does without io_uring.

The profile is a list of what is refused, not Docker's list of what is allowed: an app that runs today runs tomorrow,
and each call refused is named, with why.

Under gVisor (0107) an app's calls reach gVisor's own kernel, not the server's; runsc does not apply a container's
profile unless told to, and Weft does not tell it.

## Consequences

- A program that needs a user namespace of its own (rootless Podman or buildah inside a build, bubblewrap with no
  setuid helper) fails in a build or an app; Docker's default refuses it too. An image built from a Dockerfile is
  built by buildah on the server, outside any container, and is not affected.
- CRIU saves and restores a process's seccomp filter, as it did io_uring's; the snapshot tests run under this profile.
- Tested from inside a real container:
  `a_build_makes_no_user_namespace_nor_the_riskiest_calls_yet_starts_threads_and_processes`
  (`crates/adapters/runc/src/builds_seccomp_tests.rs`) asks the kernel for each call and fails, against the profile
  before this one, on `keyctl`, `clone`, `unshare` and the rest. By hand (`docs/e2e.md`, flow 192), a release phase,
  the app it deployed and `weft run` each asked the same of a real agent's containers and were refused each call.
- Still open: no allow-list. Calls outside these few stay as reachable as the server's kernel and settings make them;
  gVisor is the option for more (0107).
