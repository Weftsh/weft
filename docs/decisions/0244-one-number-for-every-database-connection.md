# 0244: One number covers every connection to the database, and a 503 says what failed

Date: 2026-12-22. Status: accepted. It amends 0086 and 0087 on which connections a team's lock is held on.

## Question

`WEFT_DATABASE_MAX_CONNECTIONS` sized the stores' pool alone. Teams' locks had two more, of 16 and 4, so a control plane
told to open 10 could want 30. Where the database allows about 10, the stores had none half an hour after every start,
and calls got 503. How are they shared, and how does the next failure say what it is?

## Decision

- **There is one pool, and the setting is its size**. `Shares` (`crates/adapters/postgres/src/shares.rs`) says
  how many of its connections locks may hold at once; whoever wants one past that waits in memory, holding none. What no
  lock holds is the stores'.
- **The shares.** For deploys to go live under: one in seven, one at least and four at most. For the locks held while
  Stripe or a cloud is asked: half of the rest, two at least and sixteen at most.

  | Connections | Teams' locks | Deploys' locks | Always left to the stores | Looks at edges at once |
  | --- | --- | --- | --- | --- |
  | 5 | 2 | 1 | 2 | 1 |
  | 10 (the default) | 4 | 1 | 5 | 2 |
  | 30 | 13 | 4 | 13 | 7 |
  | 40 | 16 | 4 | 20 | 9 |

- **Five is the fewest**: one listens for changes, three are for locks, and one answers. Fewer is refused at start.
- **Looks at edges take 9/16 of the teams' locks** (`EdgePlaces` in `edge.rs`), and never the last. From about
  fifteen connections on, one that hangs leaves the others theirs. Below, looks may wait, 30 seconds each.
  Choosing a holder, or a read after a move (0210), needs none.
- **A connection is pinged before use only after 30 seconds without any** (#400). A dead or silent one is then replaced,
  unseen by its caller. One that dies or falls silent sooner may fail one call, never two: each is pinged as it is
  given back, for 2.5 seconds at most, then closed, and the pool opens another, up to what it keeps.
- **A statement by itself holds its connection for two trips** (#1059): itself, and sqlx's ping, once its caller is
  answered. That ping cannot be turned off and has no limit: `Connections::give_back` sets it. After a transaction there
  are two: the adapter's, with the limit, then sqlx's.
- **Its first answer has a limit**: `Connections`, the stores' only way to the pool, gives a `BEGIN` 10
  seconds and a lone statement 12.5, past the 10 a lock may take; one refused so may still be done. What the listener
  is given is always pinged first, since it waits without a limit.
- **A statement that carries much has time for its size too** (#869), as its answer comes after all of it: a second more
  for each 512 KB, 200 for the largest folder. Only a folder's archive has it (`Connections::carrying`). One gone silent
  ends only then.
- **sqlx's own passes over idle connections are off**, or each starts the 30 seconds again. One past 30 minutes is
  closed as it is given back: 0268.
- **A quiet pool keeps open** what is always left to the stores, up to four.
- **A 5xx names its kind** to error tracking, as `cause`: `no_connection_free` (all stayed in use),
  `no_connection_given` (the database gave no other), `connection_refused`, `lock_not_had` or `other`. Never the error's
  own words, which can name a row or an address.

## Why

- **A pool for each use** would keep the locks' connections from the stores while no lock is held.
- A lock's holder asks the stores while it holds the lock, so locks may never hold them all.
- The kind is read from the error's words, all a store's error keeps of its cause. A test makes each kind happen.
- `no_connection_given` is read as the call fails, when another may have the place: look at `no_connection_free` too.

## Consequences

- While one control plane replaces another, the database must allow twice the number, or the new one waits.
- One with many teams paying or in edge mode wants more: thirty gives the locks about what they had.
