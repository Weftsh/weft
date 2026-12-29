# `FactoryCheck.tla`

## What it models

The check `factory` of one pull request (`.github/workflows/factory.yml`, `tools/factory-check.sh`, decision 0242) while it
is pushed to and labels go on and off it: an event for each, which holds the labels as they were when it was sent; GitHub
starting a run for each, some time later and in any order; the job `look`, which asks for the labels as they are now and
may get no answer; the job `gate`, which is called `factory` or not; and the script, which asks for itself. GitHub holds a
merge by the newest commit's run that started last

## What was checked

**Yes**, every CI run that touches a spec: every state of `FactoryCheckMC` (240,434 of them: one push, `review-pass` on
and off again, one other label), with liveness. Four naive versions must break: the workflow as it was, a question that ends
red, an answer that is in the name alone, and a check that is there from the first push on

## What `FactoryCheck` claims

- `GreenIsJudged`: no check called `factory` is green unless the script ran, and it runs in no other.
- `NotThereBefore`: until `review-pass` was on once, no check is called `factory`.
- `NoAnswerIsNotRed`: a question GitHub does not answer ends no job red.
- `AsksOnlyWithout`: a run whose event has `review-pass`, or took it off, asks nothing before its check.
- `Settles`: once labels and commits stay as they are, with `review-pass` on the pull request may merge, unless GitHub did
  not answer the newest run's question; with it off, it may not.

`FactoryCheckMC.must-fail.cfg` is the workflow as it was, and breaks as #2153 did: the run of `review-pass` starts first,
that of the label before it last, and nothing merges. `FactoryCheckMC.must-fail-strict.cfg` ends the unanswered question
red, which `ci()` in `tools/factory/merge.py` takes for a CI that failed. `FactoryCheckMC.must-fail-unjudged.cfg` has the
answer in the job's name and not in `THROUGH`: a green `factory` whose script did not run.
`FactoryCheckMC.must-fail-always.cfg` has the check from the first push on.

Taken from GitHub: it goes by the run that started last, as on #2153. Taken as given: QA and the reviewer passed the newest
commit (`xtask/src/factory_check_tests.rs` has what the script says of verdicts). Not modelled: a run that is cancelled or
started again by hand; that `gate` is never left out is held by `xtask/src/workflows_factory_tests.rs`.
