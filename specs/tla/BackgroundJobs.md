# `BackgroundJobs.tla`

## What it models

One background job delivered to its app (decision 0057; `crates/domain/src/background_job.rs`): agents claiming it once
it is due, POSTing it to the app and reporting the answer; failures and leases that run out putting it back to wait out
a backoff; the last attempt's failure making it dead; agents crashing, losing the network and answering long after;
production moving between servers; a slow app answering a delivery its successor already replaced; the app stopped by its
team and started again (decision 1829), or taken down and put back (0089), or not live yet as the job is queued, and each
server reading the routing table that says so some time after, also after it claimed a job: the delivery waits for the table
(`bins/agent/src/deliveries.rs`), for a while that ends inside its lease

## What was checked

**Yes**, every CI run that touches a spec: every state of `BackgroundJobsMC` (48,236 of them: two agents, three
attempts, one stop), with every job settling. Three naive control planes must break: one that takes a report from any
delivery still under way, one that retries for ever, and one that hands a job out before its backoff has passed. So must
two naive agents: one that sends whatever its table routes, and one that waits for its table without an end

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
- `NoneWhileStopped`: the job of an app that is stopped, or not live yet, is handed to nobody.
- `NeverSentUnrouted`: no delivery is sent while its server's table does not route the app, where the router would answer
  in the app's place and use up the attempt (`BackgroundJobsMC.must-fail-unrouted.cfg` sends at once, as the agent did
  before #1898).
- `SentUnderItsLease`: none is sent after its lease, beside its successor (`BackgroundJobsMC.must-fail-patient.cfg` waits
  for as long as the table takes).
- `WaitUsesNoAttempt`: a delivery that waits keeps its attempt until its wait is over.
- `SettledStays`, `EveryJobSettles`: done or dead stays so, and every job gets there. Retrying without a limit
  never ends for a broken handler (`BackgroundJobsMC.must-fail-endless.cfg`).

What it does not claim: that a stop costs no attempt. A delivery that is under way as the app is stopped, or that was
claimed in that instant and waits in vain, uses its attempt up (decision 1829, choice 6). Nor that a server reads its
table in time, or that the app sees a job once. A delivery whose lease ran out is not stopped, so a slow
handler can run beside its successor; deliveries are at least once, and each carries the job's id for the app to
notice a repeat.
