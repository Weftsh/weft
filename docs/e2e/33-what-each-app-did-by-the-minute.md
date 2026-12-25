# 33. What each app did, by the minute

With `counter`'s `main` in production (in a container, the agent root) and nothing else asked of it:

```sh
for i in $(seq 1 12); do r counter.weft.localhost / -o /dev/null; done; r counter.weft.localhost /missing -o /dev/null
r main--counter.preview.weft.localhost / -o /dev/null     # 401: no sign-in
r nobody.weft.localhost / -o /dev/null                    # 404: no app here
python3 -c "import json; print(json.load(open('$E/data-a/load.json'))['minutes'])"   # the router's minutes
sleep 25                                                  # the agent's next turn
$W metrics counter --minutes 5
$W metrics counter --minutes 5 --json
$W metrics counter --deployment rev_<main> ; $W metrics counter --deployment rev_<a failed one>
```

The router's `load.json` held one minute for counter's revision within a second, and none for `nobody`. After the
agent's turn, `weft metrics counter` said "counter, the last 5 minutes: 18 requests (16 2xx, 0 3xx, 2 4xx, 0 5xx),
395 B sent", then a row a minute: 13 requests at p50 655 µs and p95 1.5 ms, 9.0 ms of CPU and 36 MB (the
container's cgroup, its page cache included); the preview's two refusals counted as 4xx; a minute with no
requests still showed the app's CPU and memory. `--json` gave the same minutes with `cpu_ms` and `memory_mb`;
`--deployment` narrowed to one deployment, and a failed one said "Nothing counted for counter in the last 3
minutes". `weft mcp`'s `tools/call` of `get_metrics` answered the same minutes.

With the dashboard built, four minutes of traffic (2 to 9 requests a second to `counter.weft.localhost`, and now and
then one to its preview, refused 401), then `counter`'s Metrics tab signed in as octocat: 731 requests, 41 KB sent,
server errors "none" (28 4xx, the preview's refusals), the slowest minute's p95 42 ms (an earlier run's), 39 MB and
587 ms of CPU from the container's cgroup; the chart's bars matched `weft metrics counter` minute by minute
(pointing at 20:08 said "196 requests, 9 4xx · p95 1.1 ms", as the CLI did), the table listed every minute with
its CPU and memory, and 6 and 24 hours drew 72 and 96 bars. Looked at at desktop and phone widths, light and dark;
at 24 hours a phone's bars were a pixel wide until the gaps between them narrowed there. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: What each app did, by the minute: requests through the router counted in its `load.json` within a second, none for a host no app answers; after the agent's turn, `weft metrics` showing them by status class (a preview's refusals as 4xx), p50 and p95, bytes, and the container's CPU and memory, in a minute with no requests too; `--json`, `--deployment` and the MCP tool `get_metrics`; the dashboard's Metrics tab over an hour, six and 24, its bars and table matching the CLI
- Result: Pass (decision 0054), after a fix (bars a pixel wide on a phone)
