# 0243: The heavy suites run every night

Date: 2026-12-22. Status: accepted. It amends 0114, which ran them by hand until the maintainer agreed to a schedule.
The maintainer agreed on 2026-12-22.
Decision 1481 gives Sunday's mutants a run of their own.

## Question

Agents merge to `main` many times a day, and a merge deploys. What a push is too short for (fuzzing, load, chaos, the
upgrade, a fresh machine of each system, the vercel.json corpus) ran only when somebody started it, mostly before a
release. A regression could sit on `main` for days. When do the suites run, and who hears of a red one?

## Decision

- **Every night, all but the mutants. On Sunday, every suite.** `.github/workflows/nightly.yml`, at 06:23 UTC. The
  mutants are about half of the runner time and move slowly.
- **It starts `heavy.yml` and does nothing else.** The night's run is then one of `heavy.yml`'s own, so a release on that
  commit counts what passed in it (decision 0174). Calling `heavy.yml` as a reusable workflow would have hidden it there.
- **What fails on `main` is an issue**, "Nightly suites failed on main", labelled `needs-check`, where the factory picks
  up work. It names the jobs and links the run. Never what they found: a fuzzer's finding may be a way in. While that
  issue is open, the next red run is a comment on it.
- **The issue comes from a job of `heavy.yml`** (`report`), not from a workflow that waits for the run to end, so it does
  not hang on GitHub telling one workflow of another that a third one started.
- **The real vendors and Pebble stay by hand.** The vendors' contracts spend money in real accounts (decision 0125).

- **2026-12-23: the whole walk is one of the night's suites** (`walk`, issue #277): Weft run on one machine and used as
  people, their agents and their apps' visitors use it (`tools/walk.sh steps`). A step that does not do what it says fails
  it. Which one, and what it said, is on that run's own page and in its artifact; the issue names the job alone, as for the
  others. A release does not wait on it: that is decision 0237's to ask.
- **2026-12-27: the walk says what is answered otherwise than at the last walk of `main` before it** (issue #932), on its
  run's page, below what failed. It is compared with what the newest earlier run on `main` kept as `walk-answers`, whether
  that walk passed or not; a walk of a branch too. A difference is told and fails nothing, and the issue says nothing of
  it: it may be meant, or the walk's own noise. No recording made on the runner is committed: a builder's machine cannot
  fetch one, somebody would have to bring it up to date after every change that is meant, and two walks on the same kind
  of machine need none.

## Consequences

- On GitHub's runners this costs nothing while the repository is public. The suites take most of the twenty jobs GitHub
  runs at once for about half an hour, about an hour on Sunday; a push in that time waits.
- A regression is found the morning after it lands instead of before the next release.

## Tested

`xtask/src/workflows_nightly_tests.rs`: the night asks for every suite `heavy.yml` lists but the mutants, and Sunday for
all; `report` waits for every other job; a red run opens one issue and the next one adds to it. `tools/walk/otherwise.test.mjs`:
what the page says of two walks, and that it ends in 0 whatever it finds.
