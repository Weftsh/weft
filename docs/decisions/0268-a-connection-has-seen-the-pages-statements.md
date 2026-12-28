# 0268: A connection has the dashboard's statements prepared before anyone is handed it

Date: 2026-12-24. Status: accepted. Issue #411, of epic #398. It adds to 0244 and 0265. Changed 2026-12-28 (#1628
to #1631, #1843): "At rest".

## Question

The first time a connection sees a statement, it is prepared: one more trip to the database. The pool hands connections
out in turn and replaces each after 30 minutes, so with few visitors three trips often became six. How is a call on a
connection just opened as fast as any other?

## As it opens

- **What the dashboard's most asked calls run is prepared** (`AHEAD` in `crates/adapters/postgres/src/prepared.rs`), and
  a promote's and a rollback's two writes (#1425), with the two of the `Idempotency-Key` they come with (#1623). What is
  prepared and what is run is one constant. `FRESH` and `FRESH_WRITES`, which count trips, find one that is missing.
- A call may wait for it: opening takes eleven trips more. So only what a visitor waits for goes into `AHEAD`. The
  key's two are worth theirs: every write from the dashboard has a key, and each cost it a trip more on a new connection,
  while a call waits for a connection to open only where none is idle.
- **At start** the connection that migrates is readied after it did. The others wait for that schema, and are opened only
  once that one is there: where the database allows few, they would have them all.
- **A statement that cannot be prepared** is logged and left to its own call. A locked table is waited for half a second.
- **`AHEAD` is prepared again as a full connection is given back**: sqlx keeps the statements used last.
- **Each idle connection is given back anew every 30 seconds**, so an old one is replaced while nobody waits. sqlx's own
  passes stay off (0244).
- **A call that finds none idle takes whichever is first**: one given back, or the one it has opened.

Not chosen: every statement, several hundred a connection, in trips and the database's memory.

## At rest

After a start, deploys took 9.7 to 11.2 s, and 5.1 to 5.5 s once nearly all was prepared (#1431).

- **A deploy on a new connection is to be as fast as on an old one.** `AHEAD` cannot grow, so its statements are prepared
  while the connection is idle: `AT_REST` in `prepared_at_rest.rs`, held by `database_trips_writes_rested_tests.rs`.
- **So is what its server then asks and says**: the claim that is handed the build and its lease renewed (#1629), log
  lines, a build's report, the routing table (#1630), what its apps do (#1631). A deploy's own come first.
- **As people run it**: the tests' control plane has a secret key and a GitHub App, or a claim's four for those are
  missed.
- **Half of the idle connections at once**, rounded up, ten trips at most each with its ping: a call finds
  another, or waits for less than opening one takes. 70 ms a trip away, one at a time had 57 to 60% of the statements a
  minute after a start; now all after 28 s.
- **Right after a start, then in rounds**, soon 30 seconds apart: one opened later has them within a minute. Where all
  are there, only the ping is a trip.
- **Room:** a connection keeps 100 statements and the length of `AT_REST`, so other work has the room it had. A
  `statement-cache-capacity` in `WEFT_DATABASE_URL` stands; with no room for both lists nothing is prepared at rest.
- **What cannot be prepared** is logged once for a connection and tried again each round. A locked table is waited for a
  fifth of a second, and the turn is over.
- **The program starts it**, not `PgStores::connect`: tests count calls alone.
- **Memory**, measured for #1629 (`pg_backend_memory_contexts`, Postgres 16): ten connections take 32.3 MiB with `AHEAD`,
  55.3 with `AT_REST` too, 60.0 when full. The claim's four since: 0.5 more.

Not chosen: a pool of our own that hands out prepared connections first (sqlx's queue is first in, first out), and
copying from a connection that saw them (the first deploys after each release stay slow).
