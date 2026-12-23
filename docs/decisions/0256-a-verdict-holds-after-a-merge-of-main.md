# 0256: A verdict holds after a merge of main

Date: 2026-12-23. Status: accepted. It adds to 0242.

## Question

The check `factory` (0242) wanted both verdicts to name the newest commit itself. The merger had a wider rule. So after it
brought `main` in, the check stayed red and asked for a second test and a second review of a commit with no new work in
it. When does a verdict on an earlier commit still count?

## Decision

It counts when each commit after it is a merge with two parents: first the commit the verdict names, or one that already
counts, and second a commit that `main` itself has been at. The tree of the merge is what git makes of the two by itself.
`CHANGELOG.md`, `skills/weft/reference.md` and `docs/openapi.json` may differ, because CI compares them.

Such a merge holds nothing that nobody looked at: the change was read, `main` was read, and CI runs on the two together.
Everything else makes a verdict older, as before:

- A commit that reached `main` only inside another branch is half of that branch, and `main` never stood at it.
- A conflict settled by hand is new work, however small.
- What cannot be found out does not count: GitHub or git does not answer, or not within 45 seconds, or a commit is
  missing. Neither does what lies more than eleven merges back.
- A pull request with a data migration needs both verdicts on its newest commit. A migration runs on what `main` has by
  then, so the merger sends it back to QA after every merge of `main`, and the check refuses it too.

The newest verdict is still the only one that is looked at. A BLOCK on an earlier commit refuses, and an older PASS never
stands in for a newer verdict.

`Architecture: sound` is part of its verdict and carries over with it. Whether it is asked for is read from the files the
pull request changes now: when `main` moved a file into `xtask/`, a change to that file is one to a rule after the merge.

**One function holds the rule**, `only_main_after` in `tools/factory/merge.py`, and the merger and the check both ask it. A
second copy in shell would have come apart from the first one day, which is the fault this mends. The history is fetched
only when a verdict is on an earlier commit, and without the contents of files: about 6 seconds in place of 2.

## Tests

`xtask/src/factory_check_history_tests.rs`: the check over real git histories, one test for each line above.
`tools/factory/merge_history_test.py` has more ways a merge goes wrong, through the merger.
