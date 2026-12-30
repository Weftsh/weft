# 2406: The agent does not start while it cannot read what the agent before it left

Date: 2026-12-30. Status: accepted. Adds to 0034. Beside 0069, 0074, 0167 and 0185.

## Question

As it starts, the agent reads what the one before it wrote down. A file that was there and could not be read counted as one
that was never written, and the next save wrote over it. Output was then sent twice, frozen and stopped apps were started,
running apps were left out of what the router is sent, and ports were given again. What does the agent do instead?

## Decision

**It does not start.** It ends with an error before it has written, started or stopped anything, and systemd starts it again
every two seconds, so it takes over by itself once the file can be read. This is what 0034 has it do when its runtime cannot
say what runs.

- **The files**, in the data folder: `apps.json`, `frozen.json`, `filled-disk.json`, `callers.json`, `service-ports.json` and
  `service-ports-given.json`.
- **"Cannot be read"** is any error but the file not being there. One that is missing or does not parse says nothing, as
  before: a new server has none of them, and starts.
- **The error**, which the journal keeps, holds the file's path, the reason and what a person can do: mend the file, or remove
  it to start as if it had never been written.
- **The process runtime's records** (`run/<id>.pid`) go by the same rule: all are read before any is acted on, and one that
  cannot be read stays. It was removed, and its process ran on with nobody knowing of it. That runtime is made after the six
  files are read and the router's addresses that answer nothing are left out, so those are done by then.
- **A type holds it**: `Left` (`bins/agent/src/left.rs`) can only be had from a read that answers its error, and the agent's
  apps are only made from a `Left`. A new file to take over from goes in there.

## The price

While such a file cannot be read, that server takes no builds and no deploys, wakes and freezes no app, runs no cron, and
starts no crashed app again. It is shown as offline. Running apps go on answering through the router, so failover leaves them
where they are (0074). A release on trial that meets such a file goes back after three starts, as for anything else that keeps
it from starting (0069).

## Not chosen

- **Carrying on with a guess for each file.** `apps.json` alone would need every process's port learned again, and a wrong
  guess is written over what was there.
- **Waiting inside the process.** systemd does that already, and an agent that waits looks like one that works.
