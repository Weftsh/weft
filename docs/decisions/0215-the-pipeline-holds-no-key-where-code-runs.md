# 0215: The pipeline gives no key to code it did not write, and gets faster doing it

Date: 2026-12-21. Status: accepted. Amends 0060, 0069, 0105, 0113 and 0208. Which runs wait
for which changed by decision 0264; how the deploy's control plane is compiled, by decision 0266.

## Question

A review of the pipeline found that what guards production and the releases was only as strong as the weakest
workflow. Any branch could run `release.yml` and `deploy.yml` with the signing key and weft-sh's root key; both jobs
built with every dependency's build scripts, third-party actions named by a movable tag, and caches any job on `main`
can write, on the machine that then held those keys; a step that failed inside `echo "x=$(...)"` passed; and a browser
gate the plan failed to work out was skipped, green. The maintainer's rule for the fix, the same day: "If you're
changing the pipeline at all I expect it to stay fast or get 20x faster." So: how is a key kept away from code we
did not write, with less waiting than before?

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

**CI's rust leg is five legs** (`xtask/src/legs.rs`): `lint` (no test, no browser), `rust` in two parts, `containers`
and `coverage`, beside `site` and `dashboard`, the last on two runners of three shards each. A leg the change does not
reach does not start. `cargo xtask plan --base <commit>` prints the whole plan once, as `name=value` lines, in place
of eight commands; the required `gates` job runs always and passes a skipped leg only where the plan said, in as many
words, `false`. A change to a static rule alone runs xtask's own tests and no crate's, since every run holds every
file to it anyway. The commits CI passed on come from one script (`tools/lib/main-runs.sh`), which knows a fork's
branch called `main` from ours.

`cargo xtask check` holds every one of these (`xtask/src/workflows*.rs`, `deploy_scripts*.rs`), each rule tested on
the workflow text that broke it, and the `gates` job's own script is run by a test with every mix of results.

## What it costs, and saves

Seconds on GitHub's standard runners, from each run's own record on `main`.

| | Before | After |
| --- | --- | --- |
| CI on a push, from start to verdict | 515 to 658 over ten runs, the rust leg 500 to 599 of it in the three read step by step (50911146388, 50941815940, 50946505970) | 495 for the first run in legs, its new jobs with no cache yet (50953453443); 367 for the next (50956606861) |
| A tree that breaks a static rule: until CI says so | after the leg's build, 100 or more | 37 on a pull request |
| Deploy, from CI's verdict to live | 388, 391 and 409 (50926383339, 50935820265, 50939413954) | 44, 47, 52 and 69; 127 where CI ended before the build beside it did (50957540368) |
| From a push to live | 910, 955 and 985 (`d7e98a31`, `4ed53367`, `e4099d61`) | 495 (`efc09dc5`) and 544 (`bb4a853c`) |

So a deploy takes a sixth to a ninth of what it did, or a third where its build ends last; CI takes about a third less
once its caches are there; and a push is live in about half the time. Nothing here is twenty times faster. What is left
is mostly tests: the Rust tests' two parts at 144 and 253 seconds, the dashboard's browser features' at 230 and 284.

More runners are used at once than before, for fewer minutes of waiting. The repository is public, so GitHub's
standard runners cost nothing; with `WEFT_LINUX_RUNNER` naming a paid one, each job is billed by itself.

## Consequences

- A new workflow, job or secret follows the same rules or `cargo xtask check` says which it breaks.
- `deploy.yml` started by hand needs `deploy-build.yml` to have run on that commit: it says how to start it.
- A commit whose build fails but whose CI passes is not deployed, and says so, where before the deploy's own build failed.
- The site's leg restores the dashboard's cache of dependencies, so the two leave one cache, not two.
