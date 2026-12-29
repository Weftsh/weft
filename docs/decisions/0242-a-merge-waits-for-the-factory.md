# 0242: A merge waits for the factory's own check

Date: 2026-12-22. Status: accepted. It adds to 0110 and 0215; see 0256.

## Question

Only the factory's merger merges (`docs/working/rules.md`), after QA used a change and the reviewer read it. Until now
only words held that: another session, or a button pressed too early, could merge whatever had green CI. What does GitHub
ask for?

## Decision

A check, `factory`, on every pull request (`.github/workflows/factory.yml`, `tools/factory-check.sh`). It is green when
`review-pass` is on and the newest `TEST VERDICT` and the newest `VERDICT` are both a PASS that names the newest commit,
each posted by an agent of ours. On top of that:

- **A change to the rules, the checks or the pipeline, or to the code of sign-in, permissions, secrets or billing**, also
  needs `Architecture: sound` in that `VERDICT`. A new file counts, so does one moved away, and so does a list that GitHub
  cut short. `asks_for_sound` in `tools/factory/merge.py` holds the paths for the check and the merger both: when each had
  a list of its own, the two differed (#636). When it cannot be asked, the check is red.
- **What takes back the newest merge** (`claude/revert-*` with `review-pass`) needs no verdicts when its tree is exactly what
  `main` held before. This only adds a way in: any other revert goes by the two verdicts, and so does one that
  takes back a change to the database, because the database has run it already.

**No person is waited for.** What fails gets fixed, and what is unclear is settled by the agent that has the pull request
and written down (the maintainer, 22 December 2026: "nothing waits for a person before a merge"). The one exception is a
stranger's fork: no agent runs its code before the maintainer let it in, and until then there are no verdicts.

**What GitHub does not answer lets nothing in.** The script asks GitHub itself and stops at the first question that fails.

The label is not enough by itself: it stays on when somebody pushes again, so what merges would not be what was read.

Whether an author is one of ours is their permission in the repository, because `author_association` calls a member
`CONTRIBUTOR` when a workflow asks.

The check has its name only once `review-pass` is on, or was just taken off. Before that the job is called something
else and does nothing. GitHub holds a merge for a missing check as for a red one, and one that is red from the first push
would hold up all who wait for every check to be green. A commit status in yellow needs a workflow that may
write. The factory's scripts do not count it as CI.

**GitHub starts two events' runs in either order**, and goes by the last to start: once its event was from before
`review-pass`, and a merge was refused (#2153). So a run whose event does not have the label asks for the labels as they
are now, and is `factory` when it is on. Without an answer the check is not there yet, and nothing is red. Its job is
never left out: a skipped check counts as passed (`specs/tla/FactoryCheck.tla`).

`main`'s ruleset asks for it beside `gates` and `signed`, and has nobody who may pass it by.

## What it does not hold

The verdicts are comments of the Claude app, and GitHub does not say which agent wrote one: a session that posts a
verdict on its own work is not told from the reviewer. A pull request can also change the workflow that judges it, which
is why `.github/`, this script and `tools/factory/` are on the list that needs `Architecture: sound`. Lint levels in the
root `Cargo.toml` are not on it, because nearly every new dependency changes that file: the reviewer reads those.

## Tests

`xtask/src/factory_check_tests.rs`: labels, verdicts, reverts, and each question to GitHub that fails.
`xtask/src/factory_check_paths_tests.rs`: one path for each part of the list, asked of the check and of the merger.
`xtask/src/workflows_factory_tests.rs`: which run is the check. A change to a script alone runs them (`READ_BY_TESTS`).
