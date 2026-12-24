# 0260: A schedule is never a workflow's only way in

Date: 2026-12-24. Status: accepted. It changes when the job of 0255 runs, and adds to 0243.

## Question

`factory-restarts.yml` (0255) had one way in, a schedule of every ten minutes. It was on `main` from 23 December 2026, 23:36
UTC. By 03:33 UTC GitHub had not run it once, and its first run came at 03:42, four hours late. `nightly.yml`, due on 23
December at 06:23 UTC, started at 14:07. Why is not known, and nobody could start either by hand. What starts them?

## Decision

The restarts start in three ways:

- **When a CI run ends** (`workflow_run`), of any branch and with any result. GitHub delivers that at once, as it does for
  `deploy.yml`, and while the factory is at work CI ends many times an hour. The run is only a clock: nothing is read of
  it, and the script goes by what GitHub says of the pull requests.
- **By hand** (`workflow_dispatch`), from `main` alone.
- **By the schedule**, which stays as a second way in.

However it was started, the job runs `main`'s copy of the script, checks out no pull request and may write what it could
before. There is still one run at a time (`specs/tla/FactoryRestarts.tla`). Of those that wait, GitHub keeps the newest and
cancels the rest, which loses nothing: a run looks at everything there is.

**For every workflow:** `cargo xtask check` refuses a `schedule` without `workflow_dispatch`
(`xtask/src/workflows_triggers.rs`), so that it can be tried, and started when the schedule does not come. `nightly.yml` has
it too: by hand it starts what a night from Monday to Saturday does.

## What is left open

- With no CI run at all, only the schedule and a hand start run the job. A start that is lost as the last CI run of an
  evening ends may wait for hours.
- The night's suites still start when GitHub gets to them. They come late, but they come.

## Not chosen

- **Only finished runs on `main`**, as `deploy.yml` has it: most CI runs are of pull requests, and those are who waits.
- **A pause between runs.** A look is about eight calls to GitHub's API, and CI starts under 30 times an hour: well inside
  the 1,000 calls an hour the job's token has.
