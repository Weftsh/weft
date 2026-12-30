# 2074: What a stopped restore left is removed by its own command

Date: 2026-12-30. Status: accepted. Adds to 0214, 2050 and 2063.

## Question

A restore fills a database beside the old one and swaps the two in one step, so one that is stopped at any point leaves the
data whole. It also leaves what it had made: half a database, on a disk that may have been full. A command that was killed
at its end, or whose agent died, cannot tidy after itself. Who does, and how is it known to be done?

## Decision

1. **A template's restore command, run with no dump at its path, removes what an earlier restore left and exits with 66**
   (`NOTHING_TO_RESTORE`; `EX_NOINPUT` of `sysexits.h`). No other end says that all of it is gone.
2. **The agent keeps the command's words in the service's folder from right before it begins until nothing of it is left**, and
   after each restore that did not end well removes the dump and runs them once more. Where that does not end with 66, as
   while Postgres starts again after the kernel killed a part of it, it tries again after 1, 2, 4 seconds and so on.
3. **The restore is said to have failed after the first try, whether or not that worked.** The data is whole by then, and the
   next restore begins by removing the same.
4. **It first ends the sessions of the restore before it, and waits for them.** Postgres goes on with a statement whose
   client is gone, and a database that is being made then is in no list yet.

## Not chosen

- **A second command in the catalog and the contract**: one more thing for each template to say, and for an older agent to
  not know.
- **The agent dropping the database**: nothing about Postgres is in the agent.
- **Any end but a success counting as done**: then a Postgres that was starting again would keep half a database for good.
