# 0253: main keeps its compiled dependencies as files of one release, for cloud sessions

Date: 2026-12-23. Status: accepted. Says where 0216's "what is published is never replaced" does not reach.

## Question

A fresh cloud session compiles every dependency before its first test. `main` could do it once for all. Where are the
files kept, how does a session trust one, and what may a run remove while others run and sessions read?

## Decision

- **One release, tagged `warm-dependencies`.** It is not a release of Weft. Each file is for one state of the toolchain
  and the manifests, which its name says (`tools/lib/warm-name.sh`).
- **Every push to `main` starts a run, and the whole run is in the group**: `concurrency` on the workflow, not on one job,
  with `cancel-in-progress: false`. One runs at a time, and the newest that waits replaces the older ones. #496 builds it
  so.
- **In its turn it asks** for a whole file with its name. One whose sending broke off is listed too, with a `state` other
  than `uploaded`, and does not count. If a whole one is there, the run ends.
- **Otherwise it builds one and looks again.** A whole one by now: it ends. A broken-off one is removed. Then it attests
  and sends its file, and removes all whole files but the newest 3.
- **A session** unpacks the file with its name only if it is whole and attested. Otherwise, or if the file goes meanwhile,
  it builds as it does today.
- **The build is of the whole workspace, then of each crate alone**, packed with gzip.

`specs/tla/WarmDependencies.tla` holds this, with four versions that break.

## Why

- **A release**: tried from a session (#474), the hosts of Actions artifacts, the Actions cache and ghcr.io are refused
  there. A release's files are not.
- **GitHub's build provenance, no key of our own**: a release does not say who made a file. The attestation names the
  workflow, the branch and the SHA-256, and there is no secret to keep.
- **The whole run in the group**: a run that asks earlier can find a file that the run before it then removes as old, or
  lose its place to an older push's run that asked more slowly. `main` rests without a file. A run with nothing to do may
  wait behind a build: nothing waits for it.
- **Files may be removed here**: 0216 protects what agents and installers read, and none reads this release. A session
  that loses a file only builds as before. A whole file is still never replaced under its name.
- **Each crate alone too**: Cargo gives dependencies other features there and compiles them again.
  `cargo test -p weft-domain --no-run` took 44 seconds from nothing, 39 after a restore of the workspace's build and 24
  with its own there too. The pinned Cargo still ignores `resolver.feature-unification`, which would end that.
- **gzip**: 395 MB, unpacked in 8 seconds. `xz -1` makes 262 MB, but takes 18. A session has no `zstd`.

Measured with 4 cores on 23 December 2026, at 20fa79e4. The whole workspace took 3:16 after a restore, 6:19 and 7:18 from
nothing.

## Consequences

- **GitHub's "immutable releases" must stay off for this repository**, as today: with it on, a published release's files
  can be neither added nor removed.
- GitHub does not promise that runs queue in the order of their pushes. If they do not, if an old run is started again by
  hand, or if the last one is cut off, the newest state may have no file until the next push.
- A broken-off file whose name never comes back stays. No session unpacks it.
