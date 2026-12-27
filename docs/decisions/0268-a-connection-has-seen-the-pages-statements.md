# 0268: A connection has the dashboard's statements prepared before anyone is handed it

Date: 2026-12-24. Status: accepted. Issue #411, of epic #398. It adds to 0244 and 0265.

## Question

The first time a connection sees a statement, it is prepared, which is one more trip to the database. The pool hands its
connections out in turn and replaces each after 30 minutes, so with few visitors many calls met one that had not seen
theirs, and three trips became six. How is a call on a connection just opened as fast as any other?

## Decision

- **What the dashboard's most asked calls run is prepared as a connection is opened** (`AHEAD` in
  `crates/adapters/postgres/src/prepared.rs`): the sign-in check, `servers.list`, `projects.list`, `projects.get` and
  `deployments.list`. What is prepared and what is run is one constant. The count of trips (`FRESH` in
  `bins/control-plane/src/http/database_trips_tests.rs`) finds one that is missing.
- **So are the two writes of a promote and a rollback** (#1425): the alias, and the activity log's entry, which every
  call that writes makes. Their reads are those of `projects.list` and `deployments.list`. `FRESH_WRITES` in
  `database_trips_writes_fresh_tests.rs` beside it holds them to it.
- **At start, the connection that migrates is readied after it did**, and every other waits for that schema. The ones the
  pool keeps are opened while it migrates, so all are ready at about the same time, and only once it is there: where the
  database allows few connections, they would have them all and wait for one that is never let in.
- **A statement that cannot be prepared** is said in the log and left to its own call. The others are prepared and the
  connection is used. While a table is locked, a new connection waits half a second for it and not ten.
- **They are prepared again as a connection with 100 statements is given back**, after the caller has its answer: sqlx
  keeps the 100 used last, and the stores have several hundred. Where all are there it takes no trip, and they count as
  used.
- **Each idle connection is given back anew every 30 seconds**, one at a time. So it is pinged, and one past its 30
  minutes is replaced while nobody waits. sqlx's own passes stay off: they start the 30 seconds of 0244 again without a
  word from the connection.
- **A call that finds none idle takes whichever is first**: one given back, or the one it has opened, which goes on in a
  task of its own and is there for the next call.

## Why

- **Every statement kept prepared** would hold several hundred on each connection, in the database's memory.
- **Every statement prepared at opening** would be several hundred trips.
- Without the pass, old connections were replaced as a visitor's first calls gave them back, and the next calls waited
  for new ones.

## Consequences

- Opening a connection takes nine trips more, seven before #1425. Under load, when none is given back sooner, a call
  waits for them. So only what a visitor waits for goes into `AHEAD`.
