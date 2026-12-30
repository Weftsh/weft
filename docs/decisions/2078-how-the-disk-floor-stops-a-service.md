# 2078: How the disk floor stops a service, and starts it again

Date: 2026-12-30. Status: accepted. Builds point 6 of 2051. Adds to 0185.

## Question

2051 says that the disk floor counts what a service writes, stops it last, never removes its data, and starts it again above
twice the floor. What counts as written, what goes before it, and who stops one while the control plane is away?

## Decision

- **What counts** is all of its data and its folder for dumps, what changed in its filesystem since that was fetched, and
  its output. By "changed since", as for an app, a page written in place in a file of 1 GB would count as 1 GB.
- **A look at which any of that cannot be read is no measure** (2356): the service is left out of it, not counted as 0 bytes,
  or all it holds would read as growth at the next look. It is judged again by the next two looks that work.
- **A backup or a restore in hand is stopped first**, also a dump on its way to the bucket, and its dump removed. The floor
  waits ten looks for that at most: what is to stop it may not answer, and the disk goes on filling.
- **An app that grew at all goes first**, a service only where no app grew. So where a database fills the disk, an app that
  writes a little between two looks is stopped before it, and the next one a look later. An app keeps its files and
  starts again with a deploy; a stopped database takes every app linked to it down.
- **It is written down in the service's folder, then stopped**, also by an agent that was told nothing yet. Its stop may take
  a minute and has a thread of its own, so that the floor goes on looking. It is said to be `stopped` at once, with
  how full the disk was, that its data is kept and what to do, and the stop counts as no end of its own.
- **It starts again by itself above twice the floor.** One that never listened is not given up for the wait.
- No service starts, and no backup or restore begins, under the floor, whoever stopped it.

## How it is kept

`specs/tla/DiskFloor.tla` (`StartsWithRoom`, `ServiceIsStopped`, `ServiceRunsAgain`) and
`bins/agent/src/services/filling_tests.rs`.

## What this leaves

- With `WEFT_DISK_FLOOR` at 50, twice the floor is the whole disk, which is never free: such a server starts a stopped
  service again only once its floor is set lower.
- The service stays stopped until somebody makes room: its own files are never what goes.
