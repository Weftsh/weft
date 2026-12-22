# 0242: A merge waits for the factory's own check

Date: 2026-12-22. Status: accepted. It adds to 0110 and 0215.

## Question

Only the factory's merger merges (`docs/working/rules.md`), after QA used a change and the reviewer read it. Until now
only words held that: another session, or a button pressed too early, could merge whatever had green CI. The maintainer
asked for gates in GitHub, "so we need certain labels to merge". What does GitHub ask for?

## Decision

A check, `factory`, on every pull request (`.github/workflows/factory.yml`, `tools/factory-check.sh`). It is green when one
of these holds:

- **It went through the factory.** `review-pass` is on, `needs-lundin` is not, and the newest `TEST VERDICT` and the newest
  `VERDICT` are both a PASS that names the newest commit, each posted by an agent of ours.
- **The maintainer approved it.** They added `lundin-ok` after the branch moved to its newest commit. One added by an app
  or a bot of any kind does not count, and one older than the last push does not either.
- **It takes back the newest merge** (`claude/revert-*` with `review-pass`), and its tree is exactly what `main` held before.

The label is not enough by itself: it stays on when somebody pushes again, so what merges would not be what was read.

Two things are asked of GitHub because the nearer answer is wrong. Whether an author is one of ours is their permission in
the repository: `author_association` calls a member `CONTRIBUTOR` when a workflow asks. When a commit came is the newest
push of the pull request's branch: a commit's own check suites are older when it was on another branch before.

The check has its name only once `review-pass` or `lundin-ok` is on, or was just taken off. Before that the job is called
something else and does nothing. GitHub holds a merge for a check that is missing as for a red one, and a check that is red
from the first push would hold up every agent, and person, who waits for all of them to be green. It is no commit status
that waits in yellow, because that needs a workflow that may write. The factory's own scripts do not count it as CI.

`main`'s ruleset asks for it beside `gates` and `signed`, and has nobody who may pass it by.

## What it does not hold

Agents in the cloud act through the Claude app, which GitHub writes beside each label and comment. A session on the
maintainer's own computer uses their `gh`, and GitHub cannot tell it from them: it could add `lundin-ok`. A second account
for approvals would close that. A pull request can also change the workflow that judges it; the merger sends every change
under `.github/` and to this script to the maintainer.

## Tests

`xtask/src/factory_check_tests.rs`: a label without verdicts, a verdict on an older commit, one taken back, one from a
stranger, an approval by an agent, another app or a bot, one from before the push or before the branch moved to a commit
that was elsewhere already, and a revert that holds more than the merge it undoes. A change to the script alone runs them
(`READ_BY_TESTS` in `xtask/src/affected.rs`).
