# `DiskReports.tla`

## What it models

One server's report of what its apps wrote to disk, sent twice at once (decision 0082;
`crates/adapters/postgres/src/disk_writes.rs`): each kept in one transaction of two statements, the first holding the
rows it names and taking back those with nothing written, the second writing the others

## What was checked

20,982 states, whatever the two reports say of three rows and whichever were there before, with both kept in the end.
Two naive versions must break: one that takes the rows in the order each report has them, and one whose first statement
holds only the rows it takes back

## What `DiskReports` claims

- `NeverBothWait`: of two reports of one server kept at once, neither waits for a row the other holds while the other
  waits for one of its own, which Postgres ends with "deadlock detected".
- `EveryReportIsKept`: both are kept in the end.
- `Whole`, `LastWrites`: what is left is what the report committed last says, not some rows of each.

`DiskReportsMC.must-fail-as-named.cfg` takes the rows in the order each report has them.
`DiskReportsMC.must-fail-only-gone.cfg` takes them in one order, but its first statement holds only those it takes back:
each report then holds a row the other goes on to write. So the first statement holds the rows the second writes too.

One thing `Whole` leaves out: a row that is new and of which the two reports say different things may stay though the last
took it back, until the next full report, five minutes later. Left out too: a third report at the same moment, a
project's deletion, and two servers, which share no row.
