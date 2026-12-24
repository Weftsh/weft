# 0002: Gates run locally first; `main` is fast-forwarded; CI runs once

Date: 2026-12-02. Status: accepted; what must be green before a push changed by decision 0250, and how
pushes to `main` wait for each other by decision 0264.

## Decision

Work happens on a branch. When `cargo xtask gates` is green on the branch, `main` is fast-forwarded to it and
pushed. CI runs on pushes to `main` and on pull requests, never on other branch pushes. A red `main` is fixed
or reverted before anything else lands.

## Why

The maintainer asked for CI that uses as few minutes as possible. Running the full gates locally first means
CI confirms rather than discovers, and running CI only on `main` and pull requests means each change is built
in CI once, not once per push and again on merge.

## Consequences

- Every gate must run locally with the same command CI uses (`cargo xtask gates` / `cargo xtask ci`).
- External contributors open pull requests, which run CI; maintainers and agents may fast-forward `main`.
- Heavy suites (mutation, fuzzing, VM matrix, real vendors) are on-demand workflows until a schedule is agreed.
