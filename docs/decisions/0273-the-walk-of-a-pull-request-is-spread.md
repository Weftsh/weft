# 0273: The walk of a pull request is spread over runners that share one build

Date: 2026-12-25. Status: accepted. Adds to 0270.

## Question

One runner built everything and then walked every area a change reaches: 8 to 25 minutes, and QA waited. How is it spread,
what do the jobs hand each other, and what did it bring?

## Decision

**Three jobs.** `walk-build` chooses the areas, places them and builds once. Each `walk-runner (<n>)` walks its share and
compiles nothing. `walk` adds up, and names every area no runner answered for. The factory's scripts leave out all three
names: none is CI.

**At most four runners.** `tools/walk/spread.mjs` places the longest area first, each on the runner with the least, by
the newest night's times, and takes no more runners than bring the end nearer. GitHub runs twenty of our jobs at once
(decision 0243).

**What is handed on**, each an artifact of the run that made it:

| Artifact | Holds | Read by | Kept |
| --- | --- | --- | --- |
| `walk-answer-main` | the newest night's `steps.txt` | `walk`, to hold no step against a change that fails on `main` too | 1 day |
| `walk-programs` | the programs, the dashboard and the site, and the releases for `installs`; no key (`*.pem`) | this run's runners | 1 day |
| `walk-answer-<n>` | how each step of that runner ended (`verdict.mjs part`) | `walk` | 14 days |

The programs are a pull request's own code, so no other workflow reads them. Anyone can download an artifact here: none
holds what a step heard.

**The walk's step is `continue-on-error`.** Whether a red step counts is for `walk` to say, which knows what fails on
`main` too. A runner that died wrote no answer, and its areas make `walk` red.

**By hand, a commit that has `tools/walk/verdict.mjs`.** An older one never writes down that an area ended, so each would
be held against it (#926's first runs): it is refused before the build.

## Measured

Merged changes started by hand, from the start to the end of `walk`, queue included:

| Change | Areas | Runners | Minutes | The longest runner |
| --- | --- | --- | --- | --- |
| agent, #998 | 2 | 2 | 9.4 | `freeze`, 348 s |
| router, #926 | 6 | 4 | 9.8 | the one with `drains`, 368 s |
| several, #970 | 9 | 4 | 11.7 | `buttons` alone, 534 s |
| control plane, #956 | 10 | 4 | 16.9 | `meanwhile` alone, 783 s |
| dashboard, #943 | 13 | 4 | 17.3 | the one with `buttons`, 563 s |

Two of five are within ten minutes, not the four #526 asked for. Six runners do not help: #943 took five of them and 16.8
minutes, and the others are placed as with four. The time is the build (2 to 4 minutes), the longest single area, and the
queue for a runner.

## Not chosen

- **Six runners**: no sooner, and two fewer for `gates`.
- **Each runner builds for itself**: the same minutes of compiling, up to four times.

## Tested

`xtask/src/workflows_walk_tests.rs`, also that this file names every job and artifact; `tools/walk/spread.test.mjs` and
`verdict.test.mjs`.
