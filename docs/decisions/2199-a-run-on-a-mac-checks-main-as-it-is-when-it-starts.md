# 2199: A run of main on a Mac checks main as it is when the Mac starts, not the commit of its push

Date: 2026-12-29. Status: accepted. Changes 1011 on which commit a run checks and which other run stops it from asking.

## Question

On `main` one run of `mac.yml` goes and one waits, and one that comes takes the place of the one that waits. GitHub does not
promise that runs come in the order of their pushes (#2179). When an older push's run came last, it took the newest one's
place and checked its own, older commit. `mac-again` took the highest run id for the newest code. How does a Mac check the
newest code in whichever order the runs come?

## Decision

- **On `main` the job `mac` checks out `main`**, as it is when a Mac takes the job. The run that comes last starts after every
  push, so it checks the newest code. On a pull request, and by hand on another branch, it checks the run's own commit, as before.
- **`mac-again` asks whether another run of `mac.yml` on `main` is not over.** The run that asks has the one place there is, so
  such a run waits, and will check `main` as it is later. Whichever push it is of and whatever its id, nothing is asked for
  then. A run that is over never stops it, also one with a higher id. When GitHub does not answer, or its list lacks the run
  that asks, nothing is asked for and the job is red.
- **The issues name the commit that the Mac had.** `mac` hands it on as an output. When there is none, since the job ended
  before the checkout or its Mac was lost, they name the run's own commit and say that the run did not tell.

`specs/tla/MacRuns.tla` has the runs of pushes come late and in any order. The workflow as it was breaks it
(`MacRunsMC.must-fail-own.cfg`). `xtask/src/workflows_main_mac_tests.rs` and `tools/lib/mac-again_test.sh` hold the workflow
and the script to it.

## What it costs

- **A run follows the `mac.yml` of its own commit.** If the newest push changed that file and an older push's run came last, the
  code is the newest and the steps are the older ones. The new steps are first used by the next run; the pull request has
  already tried them.
  So older steps run against newer code, and what a step needs to agree with that code it reads from the checkout. Caddy's
  version and its sum both come from there: with the run's own sum, a push that moved Caddy while the run waited for its Mac
  made it refuse the right archive (#2255).
- GitHub's page of a run shows the commit it was made of, which may be older than the one checked. The step "Which commit that
  is" and the issues have the right one.

## Not chosen

- **`queue: max`, as `warm.yml` has it** (#2201): every push would then have a run on a Mac, and there are too few Macs for one.
- **A last job that starts a run when the newest code was not checked**, as for CI (#2195): it costs a second run on a Mac, for
  what a checkout gives.
