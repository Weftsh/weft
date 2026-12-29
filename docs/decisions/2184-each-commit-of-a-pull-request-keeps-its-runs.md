# 2184: Each commit of a pull request keeps its runs, and one job of main's ends the older ones

Date: 2026-12-29. Status: accepted. Adds to 0163, 0215, 0264 and 0270.

## Question

`ci.yml`, `mac.yml`, `build-time.yml` and `walk.yml` had one `concurrency` group for a pull request, with
`cancel-in-progress`, so that a push ends the older one's work. GitHub ends runs in the order they come, and does not promise
that this is the order of their events: on #2153 the runs of two labels came the other way round. An older push's run that
comes last ends the newest commit's, and nothing replaces it. How does the newest commit always keep its runs, while a push
still ends the older one's?

## Decision

**The group has the head commit in it.** No run ends one of another commit, in whatever order they come. `cargo xtask check`
refuses a workflow on `pull_request` that has one group for two commits (`xtask/src/workflows_triggers.rs`), also with
`cancel-in-progress: false` or without it: a group has one waiting place, and GitHub ends the run that has it when the next comes.

**`older-runs.yml` ends the older commits' runs.** Whenever one of the four is asked for on a pull request, it runs
`tools/factory/older_runs.py`: which runs of this branch are not over, then which commit is the newest, and then it cancels
those of any other. In that order, because a push between the two questions would else lose its own runs. It does not matter
which run started it, so an older push's run that comes late is ended too. For each branch one goes and one waits.

**A run of the newest commit asks for what its event may have wrong.** Within one commit the run that comes last still ends the
one before it: the sign-off's label for the clean builds, out of draft for the walk. It asks GitHub for the label, or for the
draft, as it is now. Without an answer it goes by its event, so it walks no less and signs off no more than that said.

`specs/tla/BuildTime.tla` has all of it, and breaks with the workflows as they were, with a run that goes by its event, and
with the two questions the other way round.

## Who may stop a run

A workflow on `pull_request` runs a stranger's code, so its token only reads, as before. `build-time.yml` and `walk.yml`
now read pull requests too, each in one step before any of that code runs. The clean builds ask beside the fetch of
their base. The token that can cancel (`actions: write`) is `older-runs.yml`'s alone: it follows the others by
`workflow_run`, so it is `main`'s copy that runs, with `main`'s script, and it takes nothing from the run that started
it but its number.

## What it costs

- A small job of seconds when a run of the four is asked for. Two pushes in a row share it.
- The older push's work goes on until that job ran, where GitHub ended it at once.
- The newest commit's run starts no later: it waits for no older run to end, and the questions come after the checkout.
- When GitHub does not answer the job, an older run goes on to its end. It is of a commit nobody reads.

## Not chosen

- **One group, and a first job that starts the newest commit's run again** when it was ended: a token that may write, beside a
  stranger's code, and a second beginning.
- **A step in each workflow that stops its own run when it is of an older commit**: it comes too late, since the newer run has
  ended by then.
- **`pull_request_target`**: decision 0215 refuses it.

`main` keeps its queue (0264): its groups are the same words as before. That an older push's run can take the waiting place there
is #2195.
