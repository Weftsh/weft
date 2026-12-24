# 0267: A red run of CI on main is run again once, and stays a failure to fix

Date: 2026-12-24. Status: accepted. Adds to 0264 and 0215.

## Question

From 23 December, 14:00, to 24 December, 10:50 UTC, 78 runs of CI ended on `main` and 13 were red. Nine of those were a test
that passes and fails on the same code (one of them suspected, not reproduced), one was GitHub answering 403, and three were
two changes that do not go together. Each held back the deploy of everything merged until the next green run. May a red run
be run again by itself, when `docs/working/rules.md` says "never call a failure a flake without finding its cause"?

## Decision

Yes, once, by `main-again.yml` and `tools/factory/main_again.py`. It runs the failed jobs of a CI run on `main` again when the
first attempt failed and no newer CI run on `main` exists, in whatever state: a newer one checks these changes too. It does
nothing while an open issue has `stop-all`.

**It calls nothing a flake.** The first attempt failed, and that is what gets an issue and a fix, as before. The deploy watcher
is the only one that opens it, for the first attempt, whatever the second one does. The job opens and closes no issue. Its
summary names the run, the jobs and the tests or steps that failed, and links the first attempt's log. What the second attempt
decides is only whether everybody else's merged work waits for that fix. Two changes that do not go together fail again, and
`main` stays red.

No test is run again inside a job, where nobody would hear of it, and nothing runs a red pull request again.

## A push at the same moment

GitHub has no way to ask "run this again if nothing newer came". A push can land between the job's look and its request, and
the request then takes the place of that push's run when that one waits. So the job looks again after each request, and asks
for the newest run when it was cancelled before a job of it began. `specs/tla/MainDeploys.tla` has the job, one at a time:
the newest push always gets a CI run that ends, and the newest commit CI passed goes live.

A newest run that a person cancels while it waits and this job is at work starts again. One whose jobs had begun does not.

## The deploy after it

GitHub's documentation says that what a workflow does with its own token starts no other workflow, but for a dispatch. Whether
that holds for the end of a run which was asked for again we could not find out: no run here was ever asked for that way, and
a workflow that follows another runs only from `main`. So the job relies on neither. It waits for the second attempt, looks
for a minute whether a deploy of the newest commit CI passed has come, and starts it if not.

`deploy.yml` started by hand took `main`'s newest commit, which may have no CI run (a push of only files CI ignores). It now
takes a commit too, `inputs[sha]`. That opens no way around decision 0215: the commit needs a run of CI that passed on it on this
repository's `main`, from a push or by hand, and `main`'s own copy of `find-build.sh` checks that before anything of the
commit is checked out. `not-older.sh` still refuses one that is older than what is live.

## What it costs

- No pull request and no green run waits for it. After a red run, one job waits beside the second attempt.
- The job may write `actions`: it can start and stop our workflows, and nothing else. It runs `main`'s script alone.
- A deploy it started may be followed by no look of `live.yml`, for the same reason. The deploy's own (`verify-live.sh`) runs as always.
- A newer run it had to start again counts as run again: when that one fails, it is left alone.

## Not chosen

- **The job opens the issue.** The deploy watcher does already, and two would open two.
- **Another try per test, inside the job** (`retries`): it hides the test, and a pull request would go green on it.
- **A token of a person or an app**, so that GitHub starts the deploy: one more key, where a request with the job's own does.
