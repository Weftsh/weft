# 0266: The control plane a deploy ships is compiled in sixteen parts, not in one

Date: 2026-12-24. Status: accepted. Issue #249, of epic #136. Amends 0215.

## Question

`deploy-build.yml` builds what weft.sh runs beside CI, so that nothing is left to build once CI is green (decision
0215). By 22 December 2026 the build ended after CI nearly every time: 380 to 511 seconds against 101 to 408, over the
ten newest pushes that were deployed. Most of it was one crate, `weft-control-plane`, at 252 to 321 seconds: a release
is compiled with `codegen-units = 1`, so that crate kept one processor busy and left three idle. How is it built sooner,
without a cache, which decision 0215 rules out?

## Decision

- **`deploy-build.yml` compiles that one crate in sixteen parts**
  (`--config 'profile.release.package.weft-control-plane.codegen-units=16'`), so it uses every processor. All else is a
  release's: the other crates, the optimisation level and the link-time optimisation across crates.
- **The same line says `strip="symbols"` for that crate again.** Cargo 1.100.1 forgets the profile's `strip` for a crate
  with settings of its own, and says nothing. The build step refuses a program that still holds its symbol table.
- **A release is built as before.** `Cargo.toml` and `release.yml` do not change. So weft.sh runs a control plane that is
  optimised a little differently from the one a release holds, from the same code.
- **Still nothing from a cache**, and `cargo xtask check` still refuses one.

## Times

The `control-plane` job on GitHub's standard runners, in seconds. The two of a row were started together, on the same
code, by hand on branches, which deploys nothing.

| | As before | In sixteen parts | Quicker by |
| --- | --- | --- | --- |
| Runs 51542647260 and 51542647361 | 416 | 325 | 22% |
| Runs 51543875352 and 51543876721 | 515 | 289 | 44% |
| Runs 51545312905 and 51545312972 | 514 | 295 | 43% |
| **The middle one** | **514** | **295** | **43%** |

GitHub's runners differ, and the first row is under a quarter. A fourth pair, two jobs of run 51544346076, took 532 and
300.

## What else was tried

| Setting | Job, seconds |
| --- | --- |
| Sixteen parts, and `lto = false` | 292, 309, 438 (51542646898, 51543876228, 51545312058), 374 (51544346076) |
| 64 parts, and `lto = false` | 328 (51544346076) |
| Sixteen parts for every crate, and `lto = false` | 411 (51544346076) |

None was quicker than the runners differ among themselves, so what is nearest to a release was taken.

## What it costs

- **A larger program**: 41 MB in place of 32 MB. The runs above made one of 53 MB, because it kept its symbol table;
  the 41 MB is from the workflow's own build step, run on another machine. It names no path of the build machine, as
  before: `strings` finds no `/home/runner` in either (run 51544346076).
- **The cost test** (decision 0162), forty servers for ten minutes, one build after the other on the same machine of four
  processors:

| | As before | In sixteen parts |
| --- | --- | --- |
| Control plane, processor | 4.86% of a core | 5.19% of a core |
| Control plane, peak memory | 48 MB | 53 MB |
| Postgres, processor | 5.53% of a core | 5.68% of a core |
| **A server a month** | **$0.1782** | **$0.1821** (PRD: under $0.25) |

All 27,640 visits of each run were answered by their own apps. So the control plane may use up to a fifteenth more
processor time and 5 MB more memory. It is one run of each, and Postgres, the same program in both, differed by 3%.

## Consequences

- To go back, take the two `--config` lines out of `deploy-build.yml`. Nothing else depends on it.
