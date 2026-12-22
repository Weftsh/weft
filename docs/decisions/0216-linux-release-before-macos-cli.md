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
- **Apple Silicon CLI only, attached later.** `build-macos` builds `weft-cli` for `aarch64-apple-darwin` on
  `macos-latest` (no `x86_64-apple-darwin`). `publish-macos` needs `publish` (or a rehearsal's stand-in) and
  `build-macos`: it packs that one archive, extends `SHA256SUMS` with `bash tools/release/extend-sums.sh`
  without changing any Linux hash, re-signs, attests the new bytes, and uploads the archive plus the re-signed
  sums onto the same release (archives first, then `SHA256SUMS` / `SHA256SUMS.sig`). A macOS install before that
  attach fails with "SHA256SUMS does not list" until the Apple Silicon asset is up; Linux agents are unaffected.
- **One signed sum file.** Agents and install scripts still read `SHA256SUMS` and `SHA256SUMS.sig` (0069, 0189).
  Extending the file and re-signing keeps every previously listed Linux digest identical; `weft-agent` verifies the
  signature it fetches and the archive name it needs. `install/cli.sh` refuses Intel Macs with a clear error.
- **Held by xtask.** `cargo xtask check` refuses a `release.yml` whose `publish` waits on a macOS job, or that
  lacks `build-linux` / `build-macos` / `publish-macos` in that shape (see `xtask/src/workflows_release.rs`).

## Coordination with decision 0215

Decision 0215 splits pack / sign / publish, pins actions, and holds signing keys in environments. Keep this
dependency rule on top of that: `pack` needs only `build-linux` and `dashboard`; `publish` needs `sign` and never
a macOS job; Apple Silicon attach stays in `publish-macos` after that publish (or a rehearsal); invoke
`extend-sums.sh` with `bash`, not `sh`; do not reintroduce `x86_64-apple-darwin`.
