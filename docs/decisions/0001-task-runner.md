# 0001: `cargo xtask` is the task runner

Date: 2026-12-02. Status: accepted.

## Question

The PRD left open: "Task runner: Nx with its Rust plugin, or `just` + cargo".

## Decision

Neither, for now: a Rust `xtask` crate run through a cargo alias (`cargo xtask <command>`).

## Why

- Nothing to install. Anyone with Rust can run every gate, and CI needs no extra setup step or download.
- One implementation of each gate, the same on a laptop and in CI, so a green local run means a green CI run.
- The checks that need logic (architecture against `cargo metadata`, the generated crate map, file sizes, the
  secret scan) are ordinary Rust with tests, held to the same lints as everything else.
- Cargo already gives incremental, per-crate caching; Nx's affected graph adds most value once the pnpm
  workspace exists.

## When to revisit

When `web/` lands. Then `cargo xtask` calls `pnpm` for the TypeScript gates, and if the combined graph needs
affected-only runs across both languages, Nx is reconsidered with this file updated.
