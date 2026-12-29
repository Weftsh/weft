# 0270: A pull request is walked beside CI, and nothing waits for it

Date: 2026-12-24 (amended 2026-12-25, #526: the walk is spread over up to four runners, decision 0526; 2026-12-29, #2120: a
draft's own areas). Status: accepted. Adds to 0237 and 0243.

## Question

QA used the app by hand for every pull request, also the parts a script can use. The whole walk runs on `main` at night
(decision 0243), so what a change broke was found after it was live. What is walked before a merge, who reads it, and what
may a public run say of what it heard?

## Decision

**What, and when.** `.github/workflows/walk.yml` walks a pull request that is out of draft, again after each push, and a
newer push ends the walk of the older one. It walks what `tools/walk.sh changed` chooses. GitHub's merge of the pull
request is what is checked out, and it is compared with that merge's first parent, so what `main` got meanwhile is not
walked. A change that reaches no area builds nothing and says so. A draft is walked only in the areas whose own files it
changes, so that a new step has run before anybody judges it: red for one of those, `claim.py` does not give it to QA.

**What it answers.** One check, `walk`: green when nothing is held against the change, red when a step is, or when the walk
could not start or was stopped. Its annotations and the run's summary hold the whole answer (`tools/walk/verdict.mjs`), so
an agent reads it with `gh api` alone (`docs/working/gates.md`, "CI budget").

**What counts as failing on `main` too.** A step marked `known`, and one that is `FAIL` in the newest walk of the heavy suites on
this repository's own `main`, at most seven days old. `tools/lib/main-runs.sh walked` finds it, so a fork's branch called
`main` is never asked. Without one, or when GitHub does not answer, only the marks count, and the answer says that.

**What is never shown.** The repository is public, and so are its logs and artifacts. What a step about access heard would tell
of a hole before it is closed. So what the walk prints is not in the log, the transcripts, screens and logs stay on the
runner and go with it, and none of the artifacts holds them (decision 0526). Of such a step the answer gives the name
alone; to see the rest, the area is walked by hand.

**Whose code it runs.** A stranger's, as root on GitHub's runner. The workflow is on `pull_request`, never
`pull_request_target`, names no secret, may only read, and saves no cache. So a fork's pull request is walked like any other.
Started by hand on `main` it could write `main`'s caches, as any job there can: name a commit of this repository. What ships
starts from no cache either way (decision 0215).

**Who reads a red one.** QA (`docs/working/factory.md`, "The check `walk`"). It is not CI: it stops no merge, and the
factory's scripts leave out its three checks by name (decision 0526).

**What would make it one a merge needs.** Fifty runs in a row with no failure that was the walk's own fault. Until then a red one
may be the walk's, and would hold up what is right.

## Not chosen

- **The whole walk on every pull request**: about 25 minutes of one runner, for areas the change cannot reach.
- **A job of `ci.yml`**: `gates` judges every job there (decision 0208), and a merge would wait for the walk.
- **The walk's own code from `main`**: a change to the walk could then not be tried before it merges. A pull request can
  change the walk or mark a step `known` for itself, and the reviewer sees that in its diff.

## Tested

`xtask/src/workflows_walk_tests.rs` holds the events, the permissions, the name, that nothing is printed and what is kept,
and runs the workflow's own steps: the comparison on a merge made after `main` moved on, main's walk when GitHub does not
answer, and every way it can end. `tools/lib/main-runs_test.sh` has the fork's run, the run without a walk and the old one.
