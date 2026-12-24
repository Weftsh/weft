# 0216: Linux release publishes before the Apple Silicon CLI

Date: 2026-12-22. Status: accepted. Adds to decisions 0060 (self-host and releases) and 0069 (agents update
themselves).

## Question

The Release workflow's one `build` matrix mixed Linux musl targets with `macos-latest` CLI builds, and `publish`
needed the whole matrix. On `v0.1.10` (run 50930661479) both Linux musl builds, `check` and `dashboard` succeeded
in minutes, but `build (aarch64-apple-darwin, macos-latest, …)` sat in GitHub's macOS runner queue for about 16
minutes and was cancelled before any step ran, so `publish` never ran and live `weft-agent` servers could not
auto-upgrade. How does a release get Linux agent/router/control-plane binaries out immediately without waiting on
macOS runners, while keeping signing and checksums sound? And which macOS CLI targets does Weft ship?

## Decision

- **Linux publish first.** `build-linux` (the musl targets) and `dashboard` feed `pack` → `sign` → `publish`
  (decision 0215's split): packs Linux archives, writes `SHA256SUMS`, signs it with Weft's release key, attests,
  and creates the GitHub Release `vX.Y.Z` with every Linux archive, install scripts and SBOM. `npm` waits on that
  Linux publish alone. `build-macos` is never in `pack`'s, `publish`'s or `npm`'s `needs`.
- **Apple Silicon CLI only, added later.** `build-macos` builds `weft-cli` for `aarch64-apple-darwin` on
  `macos-latest` (no `x86_64-apple-darwin`). `publish-macos` needs `publish` (or a rehearsal's stand-in) and
  `build-macos`: it packs that one archive, writes `SHA256SUMS.macos` naming it alone, signs that with the release's
  key, attests all three and adds them to the release, the archive last. `install/cli.sh` on a Mac reads those sums,
  or `SHA256SUMS` where a release (one from before this, or a mirror's own) lists the Mac's build there. Before the
  archive is there it says that the Mac build follows a new release by a while. It refuses Intel Macs with a clear
  error.
- **What is published is never replaced.** An agent fetches `SHA256SUMS`, its signature and its archive one after the
  other and does not try again: one it cannot check is a release its server cannot run, which its next claim says and
  which halts the rollout for every server (0069). GitHub swaps no file: `gh release upload --clobber` deletes the old
  one, then uploads the new. The first form of this decision extended `SHA256SUMS`, signed it again and replaced both
  on the live release, minutes after its publish, when agents are fetching. Nothing an agent reads changes now once it
  is out.
- **Until the Mac build is there, a Mac gets the release before** (added 2026-12-24, #527). 0.1.13 had no Mac build for
  three hours, since `macos-latest` had no runner, and the documented command failed on every Mac meanwhile. `latest`
  still moves with the Linux files: holding it back would hold back Linux and `self-host.sh` too. Instead `pack` writes
  into `install.sh` the highest release below this one that has all three Mac files, and the script takes that one,
  checked as any other, when its own archive is not there (a 404), nobody set `WEFT_VERSION`, and in no other case. So
  whoever can hide a file can hold a Mac at that one release, signed by Weft, and at no other.
- **A Mac build that did not come is reported, not tried again** (added 2026-12-24, #527). `mac-report` opens an issue
  with the command that starts the failed jobs again, and closes it once a later attempt added the files. With the line
  above a late Mac build stops nobody, and a report needs no right to start runs.
- **Held by xtask.** `cargo xtask check` refuses a `release.yml` whose `publish` waits on a macOS job, or that
  lacks `build-linux` / `build-macos` / `publish-macos` in that shape, and any workflow with `--clobber` or
  `gh release delete` in it: without them `gh` itself refuses a name that is out (see
  `xtask/src/workflows_release.rs`, whose tests run the signing step too).

## Coordination with decision 0215

Decision 0215 splits pack / sign / publish, pins actions, and holds signing keys in environments. Keep this
dependency rule on top of that: `pack` needs only `build-linux` and `dashboard`; `publish` needs `sign` and never
a macOS job; the Apple Silicon CLI is added in `publish-macos` after that publish (or a rehearsal), under names of its
own; do not reintroduce `x86_64-apple-darwin`.
