# 1253: An edge address that is where its record says is looked at with no lock

Date: 2026-12-27. Status: accepted. Changes 0086 (edge mode).

## Question

Every half minute each team's edge address is brought to its record under the team's edge lock: 8 statements a team, and
a connection to the database held for as long as the provider takes to answer. Nearly always the address is where the
record says, and nothing is written. The lock keeps an address from being destroyed with its machine. What may be done
without it?

## Decision

- **A look that writes nothing and asks for no move takes no lock.** For each cloud a pass reads the edges, their teams'
  accounts and their servers there, one statement each (`EdgeRead`). It then asks the provider where each address is that
  *rests*: the edge is on, its region is known, and the record says that the address was last read at its holder and may
  be nowhere else (`EdgeRecord::rests_at`). Found at the holder's machine, that is all.
- **Everything else goes the way it went**, all of it under the lock with the record read again there: an edge that does
  not rest, with no question asked first; an address found elsewhere or refused by the provider; an account that is
  missing or whose token does not open. The look decides nothing but whether to go that way.
- **A provider that is unavailable is not asked a second time in that pass.** The team's line in the log says so, as before.
- **The accounts or the servers of a cloud that cannot be read** cost its edges that pass, said in one line that names no
  team. Addresses asked for that no edge holds are looked at all the same.

What a pass read may be old by the time a provider answers, since a few teams are looked at at once and a provider may be
slow. Where the look finds nothing to do, the next pass reads again. Where it finds something, the reads under the lock
decide. A token replaced meanwhile is refused, and the way with the lock reads the new one.

`specs/tla/EdgeAddress.tla` has the look as two steps, with other control planes and servers free to act in between, and
every property holds. Being at the holder is not enough by itself: a record that still names a second server would name it
for ever, and that server would keep its part in the edge (`EdgeAddressToldMC.must-fail-glanced`).

## What is accepted

- An address that is not where its record says is asked about twice in one pass: by the look, and under the lock.
- Every team's sealed token for that cloud is in memory for the length of a pass. Each is opened only for its own team's
  look, as before.
