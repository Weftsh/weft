# 0250: A push needs the static checks and the tests of what changed; CI runs the other gates

Date: 2026-12-23. Status: accepted. It changes 0002 ("gates run locally first") and one line of 0240 (the gates run in the
background before a push).

## Question

Decision 0002 had every gate green on the branch before anything landed, "so CI confirms rather than discovers". That was
written for one laptop that stays warm, and a `main` that was fast-forwarded. Now most work is done by cloud sessions that
start with nothing compiled, and every change goes through a pull request. What must be green before a push?

## Decision

- **Before a push**: `cargo xtask check`, and the tests of what you changed (`cargo nextest run -p <crate>`, a feature file,
  or a web package's own lint, types and tests). The same for a person, an agent and a contributor from outside.
- **On the pull request**: CI runs every gate the change reaches. It may be where one of them first fails.
- `cargo xtask affected`, `cargo xtask gates` and `tools/factory/gates.sh` stay as they are, to repeat CI's answer by
  hand. No step asks for them before a push.

## Why

A cloud session compiles everything the change reaches before the first gate can answer, and every session pays for that
again. CI has the caches `main` saved: its last 30 green runs, looked at on 23 December 2026, took 1.5 to 10.3 minutes, with
a median of 7.3. Running the same gates twice for each push proved nothing the second time.

## What still holds

- Nothing merges before CI is green: the ruleset on `main` asks for a pull request, `gates` and `signed`, and the merger
  for `factory` (decision 0242).
- A push to `main` deploys only once CI is green on it (`deploy.yml`).
- From 0002: every gate runs with the same command here and in CI, CI runs on `main` and pull requests only, and a red
  `main` is fixed or reverted before anything else lands.
- A failure CI found is fixed first, starting with a test that fails here for its reason (`docs/working/rules.md`).
- A heavy suite started by hand is still tried here first (`docs/working/rules.md`).

## What it costs

A fault that only a wider gate sees, such as another crate's test, is found minutes after the push, so a pull request is red
a little more often and takes one more CI run. Should that become common, make the gate that finds it part of `cargo xtask
check`, if it is quick enough, before asking for all of them again.

## Not chosen

- **`affected` in the background before each push**: it is the same compiling, and the session waits for it all the same.
- **`cargo xtask check` alone**: the tests of the crate that changed are quick, and they find most of what goes wrong.
