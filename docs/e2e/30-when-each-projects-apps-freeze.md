# 30. When each project's apps freeze

`$W projects get shop` says "freeze  previews after 15 idle minutes (default); production stays on (default)".
`$W projects update shop --freeze-previews 1 --freeze-production 2` says "previews after 1 idle minute; production
after 2 idle minutes", and the router's `routes.json` gives shop's preview names 60 and its production 120 within a
second. shop's production never froze: its `vercel.json` has a cron each minute, and a cron's request keeps it
busy, as it should. edge (a web process, no cron) with `--freeze-production 1` did not freeze either, the first
time: its production build also answers at its branch's preview name, which carried the preview default of 900 s,
and the router freezes an app only after the longest limit of its hosts. Fixed (decision 0051): every host of
production's build carries production's limit. Run again, edge's production was in `frozen.json` 75 s later, and
`r edge.weft.localhost /` woke it and was answered 200 in 0.17 s. `--freeze-previews never` gives every preview
of shop no limit; `--freeze-production default` gives production none. Through `weft mcp`, `update_project` with
`freeze_previews: "5"` answered the project with `"previews_after_minutes": 5`, and `freeze_production:
"forever"` was an error saying "`forever` is not a number of idle minutes from 1 to 10080, `never` or `default`".
`projects update` says when what it changed applies: "Updated edge: from now" for a freeze, "from its next deploy"
for a root directory.

In the dashboard (a member added with `$W members add monalisa`, removed afterwards), edge's Settings tab has a
"Freezes" line saying "Previews freeze after 15 idle minutes; production after 45 idle minutes." (set from the CLI
just before). Change opens a choice for previews (Weft's default: after 15 idle minutes, Always on, Freeze after…)
and for production (Always on, Freeze after…), each with its minutes when chosen. Previews at 5, saved: "Saved: from
now, previews freeze after 5 idle minutes; production after 45 idle minutes.", and the line says the same at once.
The router's table follows a change in 0.21 s: edge's production build at 2700 s under both its names (its own and
`next-matcher--edge`, the branch it was built from) and the `main` preview at 300 s. Nothing scrolls sideways at
390 px. edge was put back to `default` for both afterwards.
Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: When each project's apps freeze: `projects update --freeze-previews/--freeze-production` from the CLI and MCP, shown by `projects get`; production allowed to freeze after a minute froze in 75 s and a visitor woke it (200 in 0.17 s); a production with a cron each minute stays on; `never` and `default` reach the router's table; the dashboard's Settings tab says it and changes it, and routers follow in 0.21 s
- Result: Pass (decision 0051), after one fix
