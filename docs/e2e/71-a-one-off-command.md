# 71. A one-off command

The stack of flow 62 rebuilt from this tree: a control plane in memory on :4790, agent srv_nx (root, so builds and
apps run in runc containers) with its data in `/tmp/wn`, its router on :8090, and `acme/notes` (a Procfile and a
Python server) from a bare repository the agent reads (`WEFT_GIT_BASE=file://...`).

```sh
weft projects create notes --repo acme/notes
weft env set notes DATABASE_URL postgres://db.internal/notes && weft env set notes STRIPE_KEY sk_live_...
weft deploy notes
weft run notes 'printenv DATABASE_URL >/dev/null && echo migrated 3 tables; ls; id -un; echo key=$STRIPE_KEY port=${PORT:-none}; pwd'
weft run notes 'ls -a /tmp/wn /tmp/wn/runs; ls /tmp/wn/builds; touch /usr/x; echo $HOME'
weft run notes 'echo nothing to migrate; exit 3'; echo $?
weft run notes 'rm server.py Procfile' && weft run notes 'ls server.py'
curl -H 'Host: notes.weft.localhost' http://127.0.0.1:8090/  # weft-bare-host: own control plane (#1554)
weft logs notes
weft --json run notes 'echo seeded'
weft run notes 'sleep 2; echo later' --detach && weft runs get notes <id>
weft mcp                                     # run_command, then get_run until it ends
WEFT_TOKEN=<a token made with --project notes> weft run notes ls
weft run notes 'sleep 45' --detach; kill -STOP <agent>; weft runs get notes <id>; kill -CONT <agent>
```

The first run answered in 0.5 s: "migrated 3 tables" (its variable was there), the build's `Procfile`, `db.sqlite3` and
`server.py`, `nobody`, `key=[redacted] port=none`, and `/tmp/wn/runs/<id>`, a copy of the build mounted at its own path.
In it `/tmp/wn` held only `runs`, and `runs` only its own copy: no `builds`, no identity key, no other run;
`/usr` was read-only and `HOME` was `/tmp`. `exit 3` came back to the shell as 3, after "nothing to migrate". A run
that removed `server.py` and `Procfile` succeeded, the next run still found `server.py`, and the router still
answered "notes: ok": each run has a copy of its own. `/tmp/wn/runs` was empty after every run (the copy and its log
removed once sent). `weft logs notes` showed each run's lines as `run:<id>` beside the deployment's. `--json` printed
the run (`succeeded`, exit code 0, srv_nx, production) and its two lines; `--detach` said the run's id and how to read
it, and `weft runs get` read "running", then "succeeded" with "later". Through `weft mcp`, `run_command` queued a run
of `echo from an agent; exit 4` and `get_run` read it "failed", exit code 4, "the command exited with code 4", with its
lines. A token for notes' previews was refused with exit 4 ("this token reaches the previews of notes only"). With the
agent paused by SIGSTOP while `sleep 45` ran, `weft runs get` read "running" until 31 s later, when it read "failed: the
server stopped responding on every attempt": read once its lease had run out, with no other server to claim work
(found by the scenario, fixed before this run). Resumed, the agent logged the run as not reported (its lease lost),
the run stayed failed, and the next run succeeded.

Then against `acme/box` (flow 64's app: `node:22-alpine`, `WORKDIR /app`, built by the same agent with buildah), with
`GREETING`, `DATABASE_URL` and `API_SECRET` set:

```sh
weft run box 'pwd; ls; cat built.txt; id; head -1 /etc/os-release; node --version; echo db=$DATABASE_URL port=${PORT:-none} home=$HOME; echo $PATH'
weft run box 'touch /app/x /x; rm server.js; ls /; ls /tmp/wn; ls /etc/weft'
weft run box 'ls server.js /x; wget -qO- --header "Host: box.weft.localhost" http://127.0.0.1:8090/; node -e "process.exit(5)"'; echo $?  # weft-bare-host: own control plane (#1554)
weft --json run box 'echo seeded from the image'
weft mcp                                     # run_command and get_run on box: exit 4
```

The first answered in 1.0 s, in `/app` with the image's files (`Dockerfile`, `built.txt`, `server.js`), as `nobody`, on
the image's Alpine with its node (v22.23.5), the variables redacted (`built with GREETING=[redacted]` too), no `PORT`,
`HOME` `/tmp` and the image's `PATH`. The second changed its copy freely (`/x` made, `server.js` removed) and its `/`
was the image's (`app bin dev etc ... x`): no `/tmp/wn`, no `/etc/weft`. The third found `server.js` back and no
`/x`, reached the app through the router (the server's network, the server's `resolv.conf`), and its exit code 5 came
back to the shell; the app went on answering. `--json` read `succeeded`, exit code 0; MCP's `get_run` read `failed`,
exit code 4, its line naming Alpine. A run against notes still saw its build as `nobody`. `/tmp/wn/runs` was empty
after each. The stack's data folder, made under `umask 077`, first kept box from starting ("/tmp/wn is closed to the
app's user"), as flow 64 found; `chmod o+x /tmp/wn` let it through. An image with no `/bin/sh` fails its run saying so
(the agent's tests and `runs.feature`). Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: A one-off command: `weft run` against acme/notes in production on srv_nx, in a runc container seeing only a throwaway copy of the build (no other build, key or run of the agent's), as `nobody`, with the app's variables redacted and no `PORT`; its own exit code (3) back to the shell; `rm` in a run leaving the app serving and the next run's copy whole; lines in `weft logs` as `run:<id>`; `--json`, `--detach`, `weft runs get`, MCP's `run_command` and `get_run`; a previews token refused (exit 4); the agent paused with SIGSTOP mid-run, the run read as failed 31 s later, its late report refused; then against acme/box, built from its Dockerfile: in `/app` in a copy of its image (its Alpine and node, its `PATH`), as `nobody`, changing its copy freely with none of the server's folders, exit 5 back, the app still serving
- Result: Pass (decision 0083)
