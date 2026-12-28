# 70. Writes to local disk

The stack of flow 69 started again from this tree: a control plane in memory on :4790, srv_nx's agent running apps in
runc containers with its data in `/tmp/wn`, and its router on :8090. `acme/notes` is a bare repository the agent reads:
a Procfile and a Python server that opens `db.sqlite3` beside itself as it starts, and appends to
`data/guestbook/entries.txt` on each `GET /sign`.

```sh
weft projects create notes --repo acme/notes && weft deploy notes
weft deployments list notes        # "writes to its server's disk: 1 file, 8 KiB, in db.sqlite3", then where such
                                   # files belong: "a database or the team's bucket (`weft blobs`)"
curl -H 'Host: notes.weft.localhost' http://127.0.0.1:8090/sign  # weft-bare-host: own control plane (#1554); three times
weft deployments list notes        # 56 s later: "2 files, 9 KiB, in data/guestbook/ and db.sqlite3"
weft --json deployments list notes # "disk_writes": {"files": 2, "bytes": 8213, "places": [...]}
weft projects create jobsy --repo acme/jobsy && weft deploy jobsy   # writes nothing: no line, no disk_writes
```

`weft mcp`'s `list_deployments`, called for notes, answered the same `disk_writes`. `find -newer` the build's
`<revision>.deploy.json` listed the same two files the agent counted, and nothing in jobsy's folder. The first deploy
failed: the app could not open its database ("unable to open database file"). A build no command ran in stayed root's,
and the app runs as `nobody`, so its own folder was read-only to it, against decision 0047; the runtime now hands such
a build to `nobody` before the app starts, and the deploy after it was ready, its folder `nobody`'s.

In the dashboard (`weft members add octocat`, then signed in through the GitHub stand-in), notes' Deployments tab
warned on its row, under what it runs: "Writes to its server's disk: 2 files, 8.0 KB, in data/guestbook/ and
db.sqlite3.", then what is lost and where such files belong. jobsy's row said nothing of its disk. The servers page's
Storage section, with no bucket, said apps have nowhere but their server's disk to keep files. Looked at at 1280 and
390 px; nothing scrolled sideways. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Writes to local disk: acme/notes' SQLite file and guestbook counted by the agent and shown by the CLI, MCP's `list_deployments` and the dashboard's Deployments tab with where such files belong; jobsy saying nothing; the Storage section with no bucket
- Result: Pass, after a fix (a build no command ran in stayed root's, so the app could not write to its own folder)
