# 1240: A pass of the autoscaler reads once for every team

Date: 2026-12-27. Status: accepted. Adds to 0025 (the autoscaler), 0041 (a pool is a team's) and 0111 (teams are looked
at side by side).

## Question

Every half minute the autoscaler looks at each team's servers, and each look read all it goes by for its one team: 153
trips to the database for ten teams that need nothing. The pass can read for all of them at once (#1239). But it decides
which servers are destroyed: how old may a row be when a look goes by it, and whom does a read that fails cost?

## Decision

- **A look never goes by old rows.** At most 32 teams are looked at side by side and a cloud may be slow, so a team's turn
  can come long after the pass read. Rows five seconds old or older are read again, for that team alone, by the same
  function. This is asked as the look begins, and again before the pool is weighed, since the upkeep between the two asks
  clouds. Where reading again fails, that team alone goes without: it has no look, or its pool is not weighed and what the
  upkeep wrote stays. The second time, the autoscaler's last entries are kept as the upkeep left them (#1244): it takes out
  of them what still stands on a server, and with that back on top the pool's own last entry would be written, and mailed,
  again. What #1241, #1242, #1243 and #1245 add to `PoolRows` and the upkeep changes is kept in the same way.
- **A read for all teams that fails skips the pass**, with one line in the log, and the next pass tries again. A database
  that fails one of these seldom answers the next, and a look with a part missing could remove a server that is in use.
  The read of which teams have a bucket is the exception (#1244): where it fails, each look goes on as one that cannot tell
  and moves and spreads no app whose only build may be on its server, as before, and the log says it once.
- **One team's row that does not read back never stops another team's look.** A list leaves the row out and says so in the
  log, as before. Where "there is none" would be a wrong and dangerous answer (a team's edge, its bucket, its plan), the
  read for many teams says of each whether its row read back, and only that team goes without.
- **The order of the reads stays**: what a cloud has made before the servers' records, and spreads, then placements, then
  moves. Retired servers are among the records: without its record, a server made in a cloud reads as one that never
  called in.

`PoolRows` (`crates/application/src/autoscale_reads.rs`) holds what a pass read, when, and one team's part. Servers,
those made in a cloud, cloud accounts, the autoscaler's last entries, buckets and where apps are (#1241) are read so now;
#1242, #1243 and #1245 bring the rest. The spreads come first, and the age of all rows is counted from there. An app is a
team's by its project or by its server.

`specs/tla/Autoscaler.tla` and `specs/tla/ServerLifecycle.tla` hold as they are: a decision may be applied later than it was
made, because the store judges it again, and a pass settles and destroys only its own team's.

## What is accepted

- A look can go by rows up to five seconds old, or older where one cloud after another is slow within the upkeep, as
  before. Every change is still a compare-and-set in the store.
- The cooldown is no compare-and-set. It goes by the last entries, which are up to five seconds old as the look begins,
  and older after a slow upkeep. So of two control planes, the second can miss the server the first has just added, and
  its entry, and add another that is billed. The account's limit still holds: the store counts it as the server is made.
- Reading again where one team's apps are lists that team's projects, and reads every team's spreads, placements and
  moves, as each look did before. The look itself keeps its own team's part of whatever it is handed (`tick_on`), so no
  read can give it another team's apps.
- Such a skipped pass costs every team half a minute, where one failed read cost one team its look before.
