# 0215: The pipeline gives no key to code it did not write, and gets faster doing it

Date: 2026-12-21. Status: accepted. Amends 0060, 0069 and 0105.

## Question

A review of the pipeline found that what guards production and the releases was only as strong as the weakest
workflow. Any branch could run `release.yml` and `deploy.yml` with the signing key and weft-sh's root key; both jobs
built with every dependency's build scripts, third-party actions named by a movable tag, and caches any job on `main`
can write, on the machine that then held those keys; and a step that failed inside `echo "x=$(...)"` passed. The
maintainer's rule for the fix, the same day: "If you're changing the pipeline at all I expect it to stay fast or get
20x faster." So: how is a key kept away from code we did not write, with less waiting than before?

## Decision

**Deploying is not building.** `deploy-build.yml` builds the control plane, the dashboard and the site as soon as a
commit reaches `main`, beside CI. It holds no key, may change nothing and restores no cache. `deploy.yml` starts when
CI has passed, builds nothing, runs no dependency's code: it takes what was built from that very commit, checks its
sums, and puts it on weft-sh from a job behind the `production` environment. It refuses to go back to an older commit
than the one deployed (a re-run of an old CI run did), to unpack anything but plain files and folders, and to deploy a
control plane built without the release key. Its scripts are staged in a folder only root can enter, not in `/tmp`.

**A key is reachable from `main` alone.** The deploy key belongs to the `production` environment, the release's
signing key to `release`, each open to `main` (and `release/v*` for a release) only. The workflows ask for them there;
moving the secrets into the environments, and protecting `release/v*`, is the maintainer's to do in GitHub's settings.
A secret is given to the one step that uses it, never to a job. A release refuses a version that already has a tag.

**What runs is what was read.** Every action is pinned to a commit, its release beside it (`tools/pin-actions.sh`
writes them, and moves them on purpose). Every checkout leaves no token behind. Every step runs under
`bash -eo pipefail`.

`cargo xtask check` holds every one of these (`xtask/src/workflows*.rs`, `deploy_scripts*.rs`), each rule tested on
the workflow text that broke it.

## What it costs, and saves

Seconds on GitHub's standard runners, from each run's own record.

| | Before | After |
| --- | --- | --- |
| Deploy, from CI's verdict to live | 324 to 876 over six runs, 273 of a usual 354 building | the 25 or so it took to upload, switch and check, and the wait for a runner: to be timed on its first run on `main` |

## Consequences

- A new workflow, job or secret follows the same rules or `cargo xtask check` says which it breaks.
- `deploy.yml` started by hand needs `deploy-build.yml` to have run on that commit: it says how to start it.
- A commit whose build fails but whose CI passes is not deployed, and says so, where before the deploy's own build failed.
