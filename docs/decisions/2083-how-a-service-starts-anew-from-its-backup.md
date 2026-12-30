# 2083: How a service starts anew from its backup

Date: 2026-12-30. Status: accepted. Adds to 0214, 2051 and 2074.

## Question

Some services read a backup only as they start, on an empty data folder (`RestoreBy::StartAnew`). So a restore has to give
the service another folder, and at some point that one is its data. When is the old one given up, and what does an agent
that starts in the middle go by?

## Decision

1. **The new folder is `data.next`, beside `data`, and takes its place only once the service listens on it.** Two renames, each
   on the disk before the next: `data` to `data.before`, then `data.next` to `data`. All of the new folder is on the disk
   before the first.
2. **The names say which folder holds the data, and nothing else does**: `data`, or `data.before` where there is no `data`. An
   agent that finds two folders settles that before it does anything else for the service. Where the new one has its place, the
   old one goes and the restore is done. Else the service stops, goes back to the data it had, and the restore has failed.
3. **The service is not started once more after the renames.** Its container is shown the folder itself, whatever that is
   called, so it runs on.
4. **The id of the restore whose folder took the place stays in the service's folder** (`restored`), so an agent that restarts
   before the control plane heard of it says that it is done.
5. **A template names a path in the service's data folder, or a file in its folder for dumps** (`/var/lib/weft-dumps`). It is
   shown no other folder of the server's, and any other path fails the restore before the service is stopped.
6. **The service is stopped 90 seconds before the end of such a restore**, as it may take a minute to stop.

## Not chosen

- **Swapping the two in one step** (`RENAME_EXCHANGE`): not every filesystem has it, and the names then no longer say which
  is which.
- **A file that says how far the restore is**: it and the folders could then disagree.
- **Stopping the service before the renames**: a second start, which could fail with the old data already gone.
