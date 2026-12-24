# 0244: One number covers every connection to the database, and a 503 says what failed

Date: 2026-12-22. Status: accepted. It amends 0086 and 0087 on which connections a team's lock is held on.

## Question

`WEFT_DATABASE_MAX_CONNECTIONS` sized the stores' pool alone. Teams' locks had two pools beside it, of 16 and 4, so a
control plane told to open 10 connections could want 30. Where the database, or the pooler in front of it, allows about
10, the pools fight over them: first locks had none, and after half an hour, as connections grew old, the stores had
none and calls were answered 503. Production did that after every start. How are the connections shared, and how does
the next such failure say what it is?

## Decision

- **There is one pool, and the setting is its size.** Nothing opens a connection outside it. `Shares`
  (`crates/adapters/postgres/src/shares.rs`) says how many of its connections locks may hold at once; whoever wants one
  past that waits in memory, holding none. What no lock holds is the stores'.
- **The shares.** For deploys to go live under: one in seven, one at least and four at most. For the locks held while
  Stripe or a cloud is asked: half of the rest, two at least and sixteen at most.

  | Connections | Teams' locks | Deploys' locks | Always left to the stores | Looks at edges at once |
  | --- | --- | --- | --- | --- |
  | 5 | 2 | 1 | 2 | 1 |
  | 6 | 2 | 1 | 3 | 1 |
  | 10 (the default) | 4 | 1 | 5 | 2 |
  | 30 | 13 | 4 | 13 | 7 |
  | 40 | 16 | 4 | 20 | 9 |

- **Five is the fewest.** One listens for changes for as long as the control plane runs, three are for locks, and one has
  to be left to answer with. Fewer is refused at start.
- **Looks at edges take nine sixteenths of the teams' locks** (`EdgePlaces` in `bins/control-plane/src/edge.rs`), as they
  did of sixteen, and never the last. Where there are places for all three clouds, one that hangs leaves the others
  theirs. With fewer than about fifteen connections it may not: a look then waits for the one that hangs, thirty seconds
  for each call to a provider. Choosing a new holder waits for no place.
- **A connection is pinged before use only after 30 seconds without any** (#400), so most reads are one trip, not two. A
  dead or silent one is then replaced, and its caller sees no error. One that dies sooner may fail one call, never two:
  each is pinged as it is given back. sqlx's own passes over idle connections would start the 30
  seconds again, so they are off, and one over 30 minutes old is closed as it is given back.
- **A quiet pool keeps open** what is always left to the stores, up to four.
- **A 5xx names its kind** to error tracking, as `cause`: `no_connection_free` (all were in use for as long as a call
  waits), `no_connection_given` (fewer were open than may be, and the database gave no other), `connection_refused`,
  `lock_not_had` or `other`. Never the error's own words, which can name a row or an address.

## Why

- **A pool for each use, sized to fit**, would keep the locks' connections from the stores while no lock is held, which
  is nearly always.
- What the pools apart were for still holds: a lock's holder asks the stores for a connection while it holds the lock, so
  locks may never hold them all.
- The kind is read from the error's words, because a store's error keeps nothing else of its cause, and forty stores make
  one. A test makes each kind happen on a real Postgres, so words that change are found there.
- `no_connection_given` is read from the pool as the call fails, when another call may have taken the place: look at
  `no_connection_free` too.

## Consequences

- A control plane opens at most what it is told, ten unless told otherwise, where it opened up to thirty. While one is
  replaced by another, both are open: the database has to allow twice the number then, or the new one waits.
- A control plane with many teams paying or in edge mode wants more than ten: thirty gives the locks about what they had.
