# `BackgroundJobs.tla`

## What it models

One background job delivered to its app (decision 0057; `crates/domain/src/background_job.rs`): agents claiming it once
it is due, POSTing it to the app and reporting the answer; failures and leases that run out putting it back to wait out
a backoff; the last attempt's failure making it dead; agents crashing, losing the network and answering long after;
production moving between servers; a slow app answering a delivery its successor already replaced

## What was checked

**Yes**, every CI run that touches a spec: every state of `BackgroundJobsMC` (881 of them: two agents, three attempts),
with every job settling. Three naive control planes must break: one that takes a report from any delivery still under
way, one that retries for ever, and one that hands a job out before its backoff has passed

## What `BackgroundJobs` claims

- `AttemptsWithinLimit`: a job is never delivered more often than it allows.
- `DecidedOnce`: its outcome, done or dead, is decided once.
- `DecidedByLastAttempt`: by the last attempt made, never by a delivery its successor replaced. The store takes a
  report only for the attempt it holds (`BackgroundJob::report`), and still takes it after the lease ran out while
  no successor has been handed the job, so a slow answer spares a second delivery.
  `BackgroundJobsMC.must-fail.cfg` takes any delivery's word.
- `DoneMeansAnswered`: done only when the app answered 2xx.
- `NeverEarly`: a job is handed out only once its backoff has passed (`BackgroundJobsMC.must-fail-early.cfg` hands it
  out at once).
- `SettledStays`, `EveryJobSettles`: done or dead stays so, and every job gets there. Retrying without a limit
  never ends for a broken handler (`BackgroundJobsMC.must-fail-endless.cfg`).

What it does not claim: that the app sees a job once. A delivery whose lease ran out is not stopped, so a slow
handler can run beside its successor; deliveries are at least once, and each carries the job's id for the app to
notice a repeat.
