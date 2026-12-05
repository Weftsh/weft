# 0082: Writes to local disk

Date: 2026-12-05. Status: accepted.

## Question

The PRD's "Rules" say "Apps must be stateless: sessions and files go to the database or S3, and the dashboard warns
when an app writes to local disk." A file an app keeps on its server is lost when the app moves to another server
(decision 0071) or a new deploy replaces it, and its replicas on other servers never see it. Nothing told a team that
their app did this. What counts as writing to local disk, who measures it, and where is it said?

## Decision

- **What counts**: the files in an app's own folder on its server (its build, the one folder of the server's disk its
  container may change, decision 0047; for an app from a Dockerfile, its image's root, decision 0077) that changed
  after its build was kept there (its `<revision>.deploy.json`, written before its processes start). Its `/tmp` is in
  memory, not on disk, and its output goes to its logs.
- **Not counted**: caches a runtime fills again by itself wherever it runs: any folder named `.next` (Next.js's ISR
  and image caches, decision 0075), `node_modules` or `__pycache__`; and in an image's root, the folders every system
  writes as it runs: `run`, `tmp`, `var/run`, `var/log`, `var/cache` and `var/tmp`. A database's files under
  `var/lib` count: they are what the rule is about.
- **The agent measures it** (`weft_domain::DiskWrites`): each routed revision's folder, at most once a minute, frozen
  ones included (their files are still on the disk), walking no link and at most 200,000 entries. It says how many
  files, how many bytes, and where: each file's folder cut to two levels (`data/uploads/`), or the file itself at the
  app's root (`db.sqlite3`), five at most. It sends what changed, and every five minutes all of it, on its own route
  (`POST /v1/agent/disk`), as from its own server and only for its team's deployments.
- **The control plane keeps each server's last measure** of each deployment (`DiskWriteStore`, in memory or in
  Postgres, migration 46), and forgets a measure with nothing in it. A deployment reads the measures sent in the last
  ten minutes, summed across servers: an app that moved away or stopped, whose server no longer says, says nothing.
- **Every surface says it**: `disk_writes` on each deployment in the API (`deployments.list`), and so in the MCP tools;
  `weft deployments list` prints a `writes to its server's disk:` line under it; the dashboard warns on its row, with
  what is lost and where such files belong instead, and its servers page, while the team has no bucket, says apps
  have nowhere but their server's disk to keep files.

## Why

- Only the server sees its disk, and the build's own file marks the moment the app's writing begins without a second
  record. A walk once a minute costs a few milliseconds for an app's folder; a cap bounds a large image's root.
- Caches a runtime makes again cost nothing when lost; warning of them would teach people to ignore the warning.
- Naming the folder is what lets a person fix it: `uploads/` says which code to move to the team's bucket.

## Consequences

- A file written and removed again between two walks is not seen; one rewritten in place is, by its time.
- An app that writes into `node_modules` or `.next` at run time is not warned of.
- The measure comes from the server: a server that is offline keeps its last word for ten minutes, then says nothing.
