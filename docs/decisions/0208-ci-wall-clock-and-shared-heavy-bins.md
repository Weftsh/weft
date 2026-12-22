# 0208: CI legs side by side, shared heavy-suite binaries, and a one-click larger runner

Date: 2026-12-21. Status: accepted; the rust leg split, and the deploy built beside CI, by decision 0215.

## Question

The delivery loop for Weftsh/weft (PR CI → main CI → Heavy suites → Release → Deploy) was about an hour of wall
clock on 2026-12-21, with every gate still green: main CI's single `gates` job took about 15 minutes serially
(clippy, tests, marketing site, dashboard, coverage); Heavy suites rebuilt the same release binaries about twelve
times (ten conformance shards plus load and cost); Release musl builds were cold every time; Deploy built the
dashboard, site and musl control plane one after another after waiting on that serial CI. How do we cut wall clock
dramatically without dropping a gate, a signature check, or the ruleset that requires the check named `gates`?

## Decision

- **CI runs three legs side by side**, then a required aggregator still named `gates` (ruleset 30008776):
  - `rust`: format, static checks, the Rust rule pack, clippy, tests, Semgrep, web lint, cargo-deny, TLC, the app
    SDK, coverage — every gate that is not a browser suite.
  - `site`: the marketing site's Playwright and Lighthouse gate alone (`cargo xtask ci --leg site`).
  - `dashboard`: the dashboard's Playwright gate alone (`cargo xtask ci --leg dashboard`).
  - `gates`: `if: always()`, fails the run unless every needed leg is `success` or (for site/dashboard) `skipped`.
  A laptop still runs `cargo xtask gates` / `affected` as one serial plan (`--leg` defaults to `all`).
- **Heavy suites build release binaries once.** A `release-bins` job compiles
  `weft-control-plane`, `weft-agent`, `weft-router`, `weft` and `weft-load`, uploads them, and every
  `conformance` / `load` / `cost` job downloads them into `WEFT_BIN_DIR`. The suite scripts
  (`tools/lib/prebuilt-bins.sh`) use those binaries when set and otherwise build as before, so a hand run is
  unchanged. Upgrade, chaos, timed, VMs and ZAP still build what they need (different profiles or multiple trees).
- **Release musl builds restore a per-target rust-cache** (`shared-key: release-<target>`). Decision 0163 already
  keeps rust-lld (not mold) and CI's dependency cache (not a shared sccache); this only stops the cross-target
  cold starts that 0163 did not cover.
- **Deploy builds the dashboard, marketing site and musl control plane side by side** in one step (three process
  groups, fail if any fails), still after CI has passed on that commit. It does not reuse CI's debug artifacts:
  production needs a remapped musl binary and production site env, which CI does not produce.
- **`vars.WEFT_LINUX_RUNNER`** (repository or org) selects the Linux runner label for CI, Heavy, Release (Linux
  targets), Deploy, vendors, build-time, pebble and CLA. Empty means `ubuntu-latest`. Arm and macOS jobs keep
  their own labels. Lundin can flip Blacksmith (or any larger runner) on or off without editing workflows.
- **`WEFT_BIN_DIR` checks every requested binary**, including extras named with `--also` (e.g. `weft-load` for the
  load suite): the prebuilt path verifies each name is present and executable, same as the local build path would
  produce. `tools/lib/prebuilt-bins_test.sh` holds that.

## Baseline (2026-12-21, `ubuntu-latest`)

| Workflow | Run | Wall | Dominant cost |
| --- | --- | --- | --- |
| CI (`ci.yml`) | 50865935722 | 15.2 m | one `gates` job 14.8 m (tests ~330 s, dashboard ~231 s, site ~97 s, clippy ~57 s) |
| Heavy | 50865988584 | 12.4 m | load 12.2 m; conformance shards 8–12 m each (each rebuilding); upgrade 7.7 m |
| Release | 50834549603 | ~9.8 m | musl x86_64 8.7 m, musl arm64 7.2 m |
| Deploy | typical | ~15 m | serial Node + musl after waiting on serial main CI |

Expected after this change (same gates, same runners): CI wall ≈ longest leg (~8–12 m rust with coverage) instead of
the sum; Heavy conformance/load/cost lose one release compile each (~several minutes × 12); Deploy wall ≈ max of
the three builds; Release musl warm after the first run on a given toolchain.

## Follow-up (2026-12-21, run 50892613474)

The first `main` push after this landed finished every rust gate in 716.1 s (11 m 56.1 s) on `ubuntu-latest`, then
GitHub killed the gates step at the twelve-minute `rust_minutes` cap. The rust step budget is therefore eighteen
minutes when the plan runs crate tests (fourteen otherwise), and the `rust` job `timeout-minutes` is twenty-five
so checkout, toolchain and cache setup/save keep at least five minutes of headroom above the step. The same
numbers apply when `WEFT_LINUX_RUNNER` names a larger machine: that runner finishes sooner, so headroom stays
proportional. `cargo xtask check` holds both floors (`xtask/src/workflows.rs`).

## Consequences

- A change to how legs are planned (`xtask` / `ci.yml`) still runs every gate the plan names; only the machine
  layout changes.
- The required check name remains `gates`. `signed` stays the commit-signature ruleset check, untouched here.
- Hand runs of `tools/conformance-test.sh`, `load-test.sh` and `cost-test.sh` without `WEFT_BIN_DIR` still build.
- Operators who want faster Linux jobs set `WEFT_LINUX_RUNNER` once; they can clear it to fall back.
- The rust leg's step and job timeouts must keep the floors above; shrinking them without measuring a full-workspace
  run on `ubuntu-latest` recreates run 50892613474.
