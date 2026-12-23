# 0242: A merge waits for the factory's own check

Date: 2026-12-22. Status: accepted. It adds to 0110 and 0215; see 0256.

## Question

Only the factory's merger merges (`docs/working/rules.md`), after QA used a change and the reviewer read it. Until now
only words held that: another session, or a button pressed too early, could merge whatever had green CI. The maintainer
asked for gates in GitHub, "so we need certain labels to merge". What does GitHub ask for?

## Decision

A check, `factory`, on every pull request (`.github/workflows/factory.yml`, `tools/factory-check.sh`). It is green when
`review-pass` is on and the newest `TEST VERDICT` and the newest `VERDICT` are both a PASS that names the newest commit,
each posted by an agent of ours. On top of that:

- **A change to the rules, the checks or the pipeline** also needs the line `Architecture: sound` in that `VERDICT`. The
  script holds the list of paths; a file moved away from one counts, and so does a list of files that GitHub cut short.
- **What takes back the newest merge** (`claude/revert-*` with `review-pass`) needs no verdicts when its tree is exactly what
  `main` held before. This only adds a way in: a revert that holds more, that comes after another merge, or that cannot
  be told to be exact goes by the two verdicts like any other change. So does one that takes back a change to the
  database, because the database has run it already.

**No person is waited for.** What fails gets fixed, and what is unclear is settled by the agent that has the pull request
and written down (the maintainer, 22 December 2026: "nothing waits for a person before a merge"). An earlier form of this
check let the maintainer approve a commit with a label, `lundin-ok`, and held one that had `needs-lundin`; it now reads
neither. The one exception is a pull request from a stranger's fork: no agent runs its code before the maintainer let it
in. The check needs no rule for that, because until then there are no verdicts.

**What GitHub does not answer lets nothing in.** The script asks GitHub itself and stops at the first question that fails.
In the workflow, where they stood first, no test ran them, and two reads that failed alike passed for an exact revert.

The label is not enough by itself: it stays on when somebody pushes again, so what merges would not be what was read.

Whether an author is one of ours is their permission in the repository, because `author_association` calls a member
`CONTRIBUTOR` when a workflow asks.

The check has its name only once `review-pass` is on, or was just taken off. Before that the job is called something
else and does nothing. GitHub holds a merge for a check that is missing as for a red one, and a check that is red
from the first push would hold up every agent, and person, who waits for all of them to be green. It is no commit status
that waits in yellow, because that needs a workflow that may write. The factory's own scripts do not count it as CI.

`main`'s ruleset asks for it beside `gates` and `signed`, and has nobody who may pass it by.

## What it does not hold

The verdicts are comments of the Claude app, and GitHub does not say which agent wrote one: a session that posts a
verdict on its own work is not told from the reviewer. A pull request can also change the workflow that judges it, which
is why `.github/` and this script are on the list that needs `Architecture: sound`. Lint levels in the root `Cargo.toml` are
not on it, because nearly every new dependency changes that file: the reviewer reads those.

## Tests

`xtask/src/factory_check_tests.rs`: a label without verdicts, a verdict on an older commit, one taken back, one from a
stranger, `needs-lundin` that holds nothing and `lundin-ok` that lets nothing in, a changed rule not called sound, a
revert that is not exact, with and without verdicts, one of the database, and each question to GitHub that fails. A
change to the script alone runs them (`READ_BY_TESTS` in `xtask/src/affected.rs`).
