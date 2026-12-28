# 84. Which apps run, idle and sleep, and how many more fit

A control plane on :4790 with data in memory, one real agent with its router (srv_as1, router on 127.0.0.41:8093,
`WEFT_MEMORY_MB=4096`) under `umask 022`, running builds and apps in runc, and the real CLI. The app is flow 83's
folder.

```sh
$W projects create shop --repo acme/shop && $W projects update shop --freeze-previews 3
$W deploy shop --folder . && $W deploy shop --folder . --branch feature/login
curl --noproxy '*' -H 'Host: feature-login--shop.preview.weft.localhost' -H "x-weft-protection-bypass: <token>" http://127.0.0.41:8093/  # weft-bare-host: own control plane (#1554)
$W deployments list shop          # again over the next minutes; and --json, and MCP's list_deployments
$W servers list
kill <the agent>                  # then, three minutes later, both again
```

Both deployments read `running` once built, and `weft servers list` said "shop previews, shop; 2 running; room for 6
more productions or 13 more projects' previews" (4,096 MB less the 768 its two apps set aside). The router's
`load.json` held each app's mode and last visit. A minute after the preview was opened it read `idle`, with "idle for
1 minute: freezes in 2 unless someone opens it" under it; `--json` and MCP gave its `app` as `idle` on srv_as1 with
`freeze_after_seconds: 180` and `freezes_in_seconds` counting down, and production's as `running` with nothing about
freezing. Three minutes after the visit it read `frozen` ("frozen: the next visit wakes it") and the server "1 running,
1 frozen". Opening it again answered 200 in 0.12 s, and it read `running` 18 s later. With the agent stopped, three
minutes on, neither deployment carried an `app` and the server, offline, listed no states.

The dashboard on the e2e stack (`tools/e2e/up.sh` on these binaries, shop's previews set to freeze after 2 minutes),
signed in as octocat at 1280 and 390 px wide: shop's preview, opened with a bypass token, read "Idle" (a ring) with
"Idle for 1 minute: freezes within a minute unless someone opens it." under it, and production "Running"; srv_a's row
said "1,024 MB of 2,048 MB set aside · room for 2 more productions or 4 more projects' previews" and, beside its
apps, "1 running, 1 idle, 1 frozen". Once frozen, the row read "Frozen" with "Frozen: the next visit wakes it." and
the server "1 running, 2 frozen". Nothing scrolled sideways; the only failed responses were `/v1/me` and
`/v1/projects` before signing in. Last run 6 December 2026.

## Last run

- Date: 2026-12-06
- Flow: Which apps run, idle and sleep, and how many more fit: a production and a preview deployed from a folder to one real agent and router, the preview set to freeze after 3 idle minutes; the preview, opened once, read running, then "idle for 1 minute: freezes in 2 unless someone opens it", then "frozen: the next visit wakes it", and running again once opened, in `weft deployments list`, `--json` and MCP; `weft servers list` said "1 running, 1 frozen; room for 6 more productions or 13 more projects' previews"; three minutes after its agent stopped, neither said anything of the apps; the dashboard's rows said the same
- Result: Pass (decision 0097)
