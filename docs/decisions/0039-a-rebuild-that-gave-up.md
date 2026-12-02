# 0039: A rebuild that gave up is asked for again

Date: 2026-12-02. Status: accepted.

## Question

Decision 0036 keyed a rebuild by revision, server and data folder, so that asking again from the same folder
is the same job. `specs/tla/Rebuild.tla` found what that costs: a rebuild that fails (the repository
unreachable for a minute, a full disk) gives up, and every later ask from that folder gets the same failed job.
Nothing builds it again while the folder lasts, and the app answers 503 on that server for good, or until
someone deploys again. How is a rebuild that gave up tried again, without building one twice?

## Decision

- **The key names a round.** A rebuild's key is its revision, server, folder and the ten-minute round of the
  clock it was asked in (`REBUILD_ROUND`, `Rebuild::round_at`). In the round it gave up in, asking again gets
  the failed job; in the next, a new one is queued.
- **Never two at once.** A rebuild also has a pending key, its revision, server and folder without the round
  (`JobKind::pending_key`). The queue holds at most one queued or running job per pending key, whatever its
  round: asking while one waits or runs gets that one. Postgres holds it with a unique index over the jobs not
  yet finished (`jobs_one_pending`, migration 0020); the memory queue checks the same, and the `JobQueue`
  contract holds both to it.
- **A deploy's build is unchanged.** It has no round and no pending key: its revision alone is its work.

## Why

- The clock keeps a broken rebuild from looping: at most one new job each ten minutes, each with its usual
  attempts, while the agent asks every few seconds. A failure that clears (a network blip, disk freed) is
  rebuilt within ten minutes, and nobody has to deploy again.
- A server with many apps to rebuild works through them one at a time, and some wait in the queue for more than
  a round. A key with a round alone would queue each of those again beside itself; the pending key stops that,
  and a unique index does it in one statement, so two control planes asking at once cannot both insert. The
  model's `must-fail-twice` is that design, and it breaks `OneAtATime`.
- A round known to the key, rather than a count of failures looked up first, costs no extra query on a path the
  agent calls every few seconds.

## What the model claims

`specs/tla/Rebuild.tla` (`specs/README.md`): the build counts only in the folder it landed in, the agent never
builds for a folder it lacks, no folder's rebuild is queued or running twice at once, and the server ends up
with its build whatever failed and however often its folder was lost. Keyed by folder alone
(`must-fail-noretry`), it never does.
