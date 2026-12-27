# `RunOnceMC` (of `JobLease.tla`)

## What it models

A one-off command's job (decision 0083): the job lease with one attempt, as `JobKind::Run` is queued

## What was checked

**Yes**, every CI run that touches a spec: every state of `RunOnceMC` (163 of them: two agents, one attempt, two
renewals), with every run settling and never two servers at work on it. A run tried as often as a build must break

## What `RunOnceMC` claims

- `NeverRunTwice`: never two servers at work on one run. A build that loses its server is tried again elsewhere,
  while the quiet server may still be building; a migration run twice that way is worse than one not run, so a run
  allows one attempt (`Runs::start`), and one whose server goes quiet fails.
- `EveryJobSettles`, `AcceptedOnce` and `FinishedStays` hold for a run as for a build.

`RunOnceMC.must-fail.cfg` keeps a run tried three times, as a build is: an agent cut off past its lease is still at
work when another agent claims the run.
