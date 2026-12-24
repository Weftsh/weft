# 0264: Every commit CI passes on main goes live, itself or in a newer one

Date: 2026-12-24. Status: accepted. Amends 0002 and 0215.

## Question

A push to `main` cancelled what an earlier one had on its way. Of 214 pushes from 22 to 24 December, 101 had their CI run
cancelled by the next one. Of the 99 that passed, 11 lost their build to it: their Deploy run was green and deployed nothing
(51182377417, 51192257902). And the Deploy run of a failed CI took a place in the queue, where GitHub keeps one waiting run,
so it could replace a good deploy (read from the workflow, not seen). Which run may wait for, replace or end which?

## Decision

Three queues, each the `concurrency` of its workflow:

- **`ci.yml`**: on `main` the run that is going ends. The newest push waits, in the place of an older one that waited. On a
  pull request a new push ends the old run, as before.
- **`deploy-build.yml`**: each commit is a queue of its own, so every commit is built.
- **`deploy.yml`**: deploys go one after another, the newest waits, and none ends another. A run that deploys nothing, by
  the `if` of the job `find`, has a queue to itself.

`specs/tla/MainDeploys.tla` is the model, and `cargo xtask check` holds the workflows to it
(`xtask/src/workflows_queues.rs`). What may be deployed is as strict as decision 0215 made it.

## What it costs

- A push that comes while CI runs waits for that run: a passing one takes 364 seconds in the middle, nine in ten at most
  502. In return the commit before it goes live too.
- A push whose place in CI is taken is still built, for nothing: two jobs.
- A push alone waits for nothing: no job, step or `needs` was added.

## Times before

From GitHub's own runs, in seconds from the push to the end of the job that puts it live and checks it.

A push alone (none in the 15 minutes before, live before the next): 28 of them, 386 to 587, 484 in the middle. Fastest: CI
51038950882, Deploy 51040027697. Slowest: CI 51507971263, Deploy 51508805263.

Two pushes within three minutes. The first never went live, its CI cancelled:

| Apart | The first's CI | The second |
| --- | --- | --- |
| 95 | 50956367296 | live after 494 (Deploy 50957540368) |
| 42 | 51228352187 | live after 542 (Deploy 51228760575) |
| 29 | 51389399158 | live after 478 (Deploy 51390351811) |
| 31 | 51473632977 | never: CI passed (51473722369), and a third push cancelled its build |

The times after exist only once this is on `main`: the epic, #136, measures them.

## What this does not promise

- A build that fails of itself, though CI passed, makes a red Deploy run. If that took the place of an older deploy, neither
  is live until a later one is.
- A person who runs an older commit's CI again may take the place of a newer one that waits, which then has to be started
  again. weft.sh still never goes back.

## Seen on GitHub

A newer run replaces the one that waits also with `cancel-in-progress: false`: while `warm.yml`'s run 51523163144 was going,
51523394976, 51523476653 and 51523869079 were each cancelled as the next came, with no job started. 51525584055 then ran.

## Not chosen

- **Every push's CI beside the others**: about ten jobs each, and GitHub runs only so many at once for the organisation, so
  a burst would hold up every pull request. One waiting run checks all since the last that passed.
- **A deploy that ends the one going**: with pushes faster than deploys, nothing goes live.
