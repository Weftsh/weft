# `Idempotency.tla`

## What it models

Writes sent with an idempotency key (`bins/control-plane/src/idempotency.rs`, decision 0031): several requests with one
key from one caller, at once or one after another, some with another body; each takes the key, runs, and records its
answer; a run that fails before its write gives the key back, one that fails after it began does not; the control plane
crashing mid-request

## What was checked

**Yes**, every CI run that touches a spec: every state of `IdempotencyMC` (1,624 of them: three requests, two bodies),
with every request answered unless a crash cut it off. Three naive designs must break: checking for the key and taking
it in a second step, giving a crashed request's key back, and giving the key back after any failure

## What `Idempotency` claims

- `AtMostOnce`: however many requests carry one key, and however they interleave, it changes something once at
  most. Taking the key must be one atomic insert-if-absent; `IdempotencyMC.must-fail.cfg` checks first and
  takes later, and two requests both run. `Take` is one step though Postgres may refuse its statement for a deadlock
  with the sweep: a refused statement left nothing and is asked again, so all another request can see is the run that
  went through.
- `FreshIsTheRun`, `ReplayIsTheRun`: a fresh answer is a run that changed something, and a replay is that
  run's answer, for the same request.
- `MismatchNeverRuns`: a different request under a used key never runs.
- `EveryRequestSettles`: every request is answered unless a crash cut it off. A cut-off request keeps its key
  in flight; `IdempotencyMC.must-fail-expiring.cfg` gives it back and the retry writes a second time. So does the key
  of a request that failed after its write began (its answer could not be read back, say):
  `IdempotencyMC.must-fail-forgiving.cfg` gives that one back, and production is rolled back twice.
