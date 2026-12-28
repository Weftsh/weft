# 1292: A look of the autoscaler has its place before it sees how old its rows are

Date: 2026-12-28. Status: accepted. It adds the autoscaler to the loops of 1288, and to 1240 what a wait for a place does to
the age of rows. Issue #1292.

## Question

A pass of the autoscaler looks at 32 teams side by side. Where the clouds were slow each look read its rows again, and
together they had all ten connections. In the two places the loops share a look may wait long for one, and what it goes by
grows old meanwhile. When does it wait, and what does it go by then?

## Decision

- **A pass and each of its looks run in `in_places`** (1412), over the places of 1288. A look has a place from what it asks
  first until it asks a cloud or a bucket, or waits for a team's lock, each of which it does in `without_a_place`. `Cloud`
  does so for whoever asks one.
- **The wait is over before the age is looked at** (`Turns`, which `application` knows, and `have_a_place` behind it):
  before old rows are read again, so that the time they are from is that of the read; before an upkeep that has something to
  ask; and before the pool's decision is acted on. Rows that grew old in the wait are then read again, with the place in
  hand, and weighed anew, once. The autoscaler's own last entries are among them: by those from before the wait, a look would
  not cool down from a step another control plane took in it. A team with no cloud, whose productions are only spread, waits
  and reads again in the same way.
- **A look with fresh rows and nothing to do waits for no place.** Else all of them would wait where another loop is at
  work, find their rows old, and read them again for nothing.
- **What a look asks under its team's edge lock takes a place too** (`Places::under_locks_too`), given back before the cloud
  is asked. A claim asks without one there (1412), but a claim's locks are few, and these are the locks' whole share: four
  connections beside the two. No one who has a loop's place waits for a lock, so the holder's turn always comes. The lock's own
  connection is of the locks' share, as before.

`specs/tla/Autoscaler.tla` and `specs/tla/ServerLifecycle.tla` hold as they are: a place changes when a step runs, and every
compare-and-set in the store stays.

## Measured

32 teams with nothing to change, ten connections, the database 70 ms away. A cloud that is slow answers every six seconds.

| | Before | Since |
| --- | --- | --- |
| A pass, clouds that answer at once | 2.7 s | 4.7 s |
| A pass, slow clouds, every look reads again | 12.5 s | 25.2 s |
| `/v1/me` meanwhile, highest | 563 and 577 ms | 73 and 74 ms |

## Why not

- **Act on what was decided before the wait**: the store judges each step again, but not the cooldown. Two control planes
  that wait would each add a server, and both are billed.
- **Leave it to the next look**: while other loops are busy every look would wait as long, and no server ever be added.

## What is accepted

- After a cloud has answered, what a look writes may wait for a place again. The store judges that write, as after a slow cloud.
- A transaction's connection is back two pings after its place (1412), so a look that writes can have one more for that long.
