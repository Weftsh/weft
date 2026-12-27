# 0114: The heavy suites run on demand

Date: 2026-12-07. Status: accepted. Decision 1481 changes how the mutants are split.

## Question

The PRD's testing strategy and quality gates name suites too long for a push: a mutation score on the domain of at
least 70% (cargo-mutants), fuzz targets with no new crashes (cargo-fuzz), benchmarks and load (criterion, k6), chaos,
Semgrep and ZAP, the real vendors' contracts, the VM matrix, and an upgrade test from the releases before. The PRD
runs most of them nightly or before a release. CI holds a push to ten minutes, and the CI budget (CLAUDE.md) allows
no scheduled workflow without the maintainer's agreement. Where do they run, and how is each judged?

## Decision

- **One workflow, `.github/workflows/heavy.yml`, started by hand** (Actions, Heavy suites, Run workflow, or
  `gh api -X POST repos/Weftsh/weft/actions/workflows/heavy.yml/dispatches -f ref=main`), never scheduled until the
  maintainer agrees to one. Each suite is a job of its own there, judged as the PRD judges it, and each is a command
  a developer can run on their own machine first. The pebble workflow (decision 0101) stays apart: it needs Pebble.
- **Mutants** (`cargo xtask mutants`, `xtask/src/mutants.rs`): cargo-mutants changes the domain's code one small way
  at a time and runs the domain's own tests against each change, with nextest. The score is the share of the changes
  that build which the tests catch, a timeout counting as caught (a mutant that loops is noticed), and it is held to
  70%. The domain alone, as the PRD says: it holds the rules, and its tests are fast enough to run some three
  thousand times. The workflow runs it in ten parts side by side (`--shard k/10`), each kept as an artifact with its
  missed mutants and their logs, and judges them together in a last job (`--judge`). A part is never judged alone.
  Each missed mutant is printed by name: a line the tests run without checking what it does.

## Consequences

- A run of the mutants takes about half an hour of wall time and some five hours of runner time (each part builds
  the domain once, then each mutant's change incrementally). It is a cost for a release candidate, not a push.
- On this machine, a sample of one fortieth of the domain's mutants (72) took five minutes on four processors and
  caught 54 of the 64 that built: 84%. Most of the missed ones were functions the domain's own tests never call
  (`TokenScope::parse`, `ReportReason::offered_as`), held only by the application's and the control plane's tests.
- The first whole run on GitHub's runners (heavy run 48303652840, on `fce085c`, 9 December 2026) caught 90.2% of the
  domain's mutants that built: 2,981 caught and 7 timed out, 326 missed, 269 that did not build. It took 45 minutes
  of wall time and 5.8 hours of runner time. The missed ones are listed by name in the judging job's log; the most
  are in `autoscale_load.rs` (15), `cloud.rs` and `account.rs` (12 each).
- A suite the PRD runs nightly is a step behind until it has a schedule: a regression is found when someone starts
  the workflow, typically before a release.
