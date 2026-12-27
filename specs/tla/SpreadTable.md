# `SpreadTable.tla`

## What it models

One server's routing table built while the store changes (decision 0178; `TeamReading::read` in
`bins/control-plane/src/http/routing_read.rs`), which `Spreads` reads in one step: where the app is placed and where it
spreads read one after the other, as `bins/control-plane/src/routing_reads.rs` reads the stores in memory (Postgres is
asked for both in one statement, `crates/adapters/postgres/src/routing_look.rs`), as moves switch, spreads start, serve,
leave and go, and a failover makes a serving spread the home in one transaction

## What was checked

**Yes**, every CI run that touches a spec: every state of `SpreadTableMC` (44 of them: one app and one server). Reading
the placements first must break

## What `SpreadTable` claims

- `LeftOutOnlyWhenGone`: a table that leaves an app out of a server was right at some moment while it was built, so the
  server's agent never stops a copy the store has it run all along. `SpreadTableMC.must-fail-placements.cfg` reads where
  apps are placed first, as `table_for` did: a failover that lands before the spreads are read makes the spread's server
  the home, the table names that server as neither, and its agent stops the only copy left. The Rust rule pack's
  `spreads-read-after-placements` holds every reader of the two to this order.
