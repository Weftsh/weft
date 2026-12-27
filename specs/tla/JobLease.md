# `JobLease.tla`

## What it models

One job handed to agents under leases (`crates/domain/src/job.rs`): agents claiming, renewing, finishing, crashing, and
losing the network and coming back after their lease ran out; leases ticking down; the last attempt expiring

## What was checked

**Yes**, every CI run that touches a spec: every state of `JobLeaseMC` (991 of them: two agents, three attempts, two
renewals per attempt), with every job settling. Accepting a report from any agent that was working on the job must
break, and so must a finished job taking one of the same outcome from any of them

## What `JobLease` claims

- `AttemptsWithinLimit`: a job is never tried more often than allowed.
- `AcceptedOnce`: a job's outcome is accepted once. An agent that lost its lease cannot report over its
  successor; the control plane accepts a report only from the agent holding a live lease (`Lease::finish`).
- `OneServersWord`: what is known of a finished job is the word of the one server it ended under, whose report may
  come twice (its answer lost). `JobLeaseMC.must-fail-finished.cfg` keeps the version that took a matching report from
  any server that had worked on it.
- `FinishedStays`: a finished job stays finished.
- `EveryJobSettles`: every job ends, succeeded or failed after its attempts ran out.

Two things the model taught. Renewals are capped per attempt (`max_renewals`, a job's time limit): without
the cap a hung agent renews for ever and `EveryJobSettles` fails (checked by removing it). And claiming needs
strong fairness: an agent whose network keeps flapping makes a job claimable only now and then.
`JobLeaseMC.must-fail.cfg` keeps the naive control plane that takes any working agent's word.
