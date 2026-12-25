# 67. What's running

The stack of flow 66, built again from this tree, with its data in `/tmp/wn` started empty, and acme/jobsy: a Python
web process, a worker `emails` that waits, and a cron, all in its `platform.json`; a branch `broken` whose
`platform.json` gives `processes.web` a number.

```sh
weft projects create jobsy --repo acme/jobsy; weft deploy jobsy
weft deployments list jobsy; weft --json deployments list jobsy
weft deploy jobsy --branch broken; weft deployments list jobsy
weft mcp     # initialize, then tools/call list_deployments {"name":"jobsy"}
```

The ready build listed three lines under it: "runs: a web process, `python3 server.py`", "runs: the worker emails,
`python3 emails.py`" and "runs: a cron calling /api/nightly at 0 3 * * *"; `--json` gave the same as `running`
(`site` of kind `server` with its command, one worker, one cron). The router answered at `jobsy.weft.localhost` and
`ps` showed `python3 server.py` and `python3 emails.py`, one each. The broken branch's build failed with
"platform.json: `processes.web` must be a string" and listed no `runs:` line, and its JSON had no `running`. The MCP
tool `list_deployments` gave the ready deployment's `running` and none for the failed one.

Then the dashboard: the control plane started again with the dashboard built (`WEFT_DASHBOARD_DIR`) and signing in
through the GitHub stand-in, octocat added with `weft members add`, jobsy made and deployed again, and a job queued
with `weft jobs enqueue jobsy --path /api/send`. Signed in as octocat, production's row on the project page said
"Runs a web process, 1 worker, 1 cron job and background jobs"; opened, it listed the web process and the worker with
their commands, the cron with its path and schedule, and "Background jobs the app queues, to `/api/send`" with a link
to the Jobs tab. At a phone's width the schedule first broke across two lines inside its code; it is held on one line
now, and both widths were looked at again. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: What's running: acme/jobsy's web process, worker and cron, from its `platform.json`, listed under its build by the CLI, `--json` and MCP's `list_deployments`, and on the dashboard's production row with its background jobs; a branch whose `platform.json` gives `processes.web` a number failing its build in words
- Result: Pass, after a fix found by looking (a cron's schedule broke across two lines on a phone)
