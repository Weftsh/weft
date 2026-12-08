# 0126: cargo-machete on every run, for dependencies nothing uses

Date: 2026-12-08. Status: accepted.

## Question

The PRD's gates list cargo-machete beside cargo-deny: a crate that declares a dependency it never uses builds it
for nothing, widens what an advisory can reach, and hides which crate really needs a vendor. Nothing checked it.
When does it run, and how is a false finding answered?

## Decision

- **`cargo machete` is a gate on every run, after clippy** (`xtask/src/gates.rs`). It reads each crate's sources
  for the names its manifest declares and builds nothing, so it takes under a second for the whole workspace. It
  runs on every run, not only when a manifest changes, because a dependency goes unused as often when code stops
  using it as when a manifest changes.
- **CI installs it as a prebuilt binary** beside cargo-nextest and cargo-deny (`taiki-e/install-action`); a local
  run without it says it skipped the gate, as every gate whose tool is missing does.
- **A false finding is answered in the crate's manifest**, with `[package.metadata.cargo-machete] ignored = [...]`
  and a comment saying what uses the dependency (a macro's expansion, a feature switched on for another crate),
  never by leaving the gate out. None is needed today.

## Consequences

- Its first run found one: `weft-adapter-fs` declared `weft-domain` and used nothing of it. It went in a commit of
  its own (`07010f2`), before the gate, so the gate landed green.
- cargo-machete takes itself for a cargo subcommand only where `CARGO_PKG_NAME` is unset, and `cargo xtask` sets it
  for every process it starts, so the gate removes it from cargo-machete's environment; with it there, the gate's
  first local run read `machete` and `--version` as folders and called the tool missing.
- cargo-machete reads names, not types: a dependency used only by another dependency's macro can read as unused.
  The ignore list above is for that case, with its reason beside it.
