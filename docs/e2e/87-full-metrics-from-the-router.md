# 87. Full metrics from the router

The stack of flow 1 (`tools/e2e/up.sh`, with `WEFT_E2E_HTTPS=1`) on this tree, restarted so its router is this tree's.
`shop6` is the `acme/shop` app of flow 85, deployed on srv_a.

```sh
r shop6.weft.localhost /orders/1234                       # three times
r shop6.weft.localhost '/orders/98?token=hunter2'         # twice
r shop6.weft.localhost /users/550e8400-e29b-41d4-a716-446655440000
r shop6.weft.localhost /assets/0123456789abcdef0123/app.js
WEFT_LINKS_VIA=http://127.0.0.1:8080 $W metrics shop6 --full          # and --minutes 20160, and --json
r shop6.weft.localhost '/.weft/metrics?grant=<the link's>&minutes=60' -D -   # then HEAD, POST, changed, other hosts
tools/e2e/down.sh && tools/e2e/up.sh && WEFT_LINKS_VIA=... $W metrics shop6 --full
weft mcp                                                  # get_full_metrics for shop6, then for nosuch
```

`weft metrics shop6 --full` said "shop6, the last 60 minutes, from 1 server: 8 requests (8 2xx, ...), 443 B sent",
then its busiest routes, `/orders/:id` 5, `/`, `/assets/:id/app.js` and `/users/:id` 1 each, and its slowest
requests, `GET /orders/1234` first at 7.3 ms, with `GET /orders/98` and no query; `--minutes 20160` said "the last 14
days". `--json` held one link, srv_a's, `https://shop6.weft.localhost/.weft/metrics?grant=…`, good for 300 s, and the
same counts; "hunter2" was nowhere in it. Through the router the link answered 200 `application/json` (1,409 bytes)
with `no-store`, `nosniff`, `no-referrer`, `access-control-allow-origin: *` and `noindex`; HEAD 200; POST 405; a grant
with one character changed, no grant, the link asked on shop's, storefront's, plain's or site2's host, and the whole
log's grant on the metrics path, 404 "No such metrics here." (the whole log's grant still opened the log, and the
metrics grant did not). At 00:31 the router wrote the 00:29 minute to `data-a/metrics/<shop6's id>/<day>.jsonl`
(0600, one line, no "hunter2"); after the whole stack was stopped and started again, `--full` read the same 8 requests
from it. A project no server routes: "no server routes an app of quietfm, so none keeps its metrics", exit 5, and
`--json` an empty list. Without `WEFT_LINKS_VIA` the CLI named `srv_a: ...` (the proxy refused the name), printed
nothing of what was counted and exited 7. `weft mcp` listed `get_full_metrics`, which gave the same kind of link, and
an error for a project that does not exist.

The dashboard, after `tools/e2e/cert.sh shop6.weft.localhost` gave shop6 a certificate from the stack's authority (what
the router's ACME client does on a server): a Playwright script opened shop6's Metrics tab at 1 hour, then 14 days, in
Chromium launched with `--host-resolver-rules="MAP *.weft.localhost 127.0.0.1:8443"`, signed in as octocat at 1280
and 390 px, and noted each answer to a `/.weft/metrics` link with its grant masked. The browser fetched srv_a's link itself, over TLS, `&minutes=60` for the hour and `&minutes=20160` for 14 days, and
each answered 200 with `access-control-allow-origin: *`. Under the hour's charts (the control plane's minutes, with
memory) "Busiest routes" listed `/` 21, `/api/tick` 18, `/orders/:id` 14, `/users/:id` 3, `/assets/:id/app.js` 1 and
`/status/:id` 1, and "Slowest requests" `GET /api/tick` at 118 ms first, `GET /orders/1234` among them, no query
anywhere and no "hunter2" on the page. "14 days" drew three figures (no memory, which only the control plane keeps),
"Requests per 4 hours" with the bar Mon 7 Dec 00:00–04:00, the same two tables and "Every hour". Nothing scrolled
sideways at either width; at 390 px a path breaks only after a slash. Before the certificate, the page named the
server instead: "Left out of the busiest routes and slowest requests: srv_a (its router did not answer)". Comparing the
hour minute by minute with the control plane's showed the control plane had lost two minutes the router kept (00:51's
15 requests read 0, with its CPU): the agent sent them again without their requests once the router restarted. That is
fixed in the next commit. Last run 7 December 2026.

The fix, on a stack started again on its binaries: a script sent shop6 one request over TLS every 0.2 s for 270 s,
counting by the minute what was answered, and restarted only the router (`tools/e2e/router.sh`) at 01:26:53, 01:28:08
and 01:29:13. `weft metrics shop6` then read 240, 258, 251, 249 and 143 requests for 01:26 to 01:30, where the
router had answered 241, 258, 252, 250 and 143 (the script's, the uptime check's one a minute, and 01:26's three 502s
as the app started): a restart lost the one request of the router's last second. Before the fix, the same run with
restarts at 01:16:34, 01:17:49 and 01:18:54 read 196, 218 and 196 for minutes the router answered 252, 254 and 253 in.

## Last run

- Date: 2026-12-07
- Flow: Full metrics from the router: shop6's requests counted by srv_a's router, ids made `:id` and a token in a query never kept; `weft metrics --full` in text and `--json`, the link through the router (GET, HEAD, POST, CORS) and every grant it must refuse; the minutes written to the server's disk and read back after a restart; MCP's `get_full_metrics`; the dashboard's 7 and 14 days, busiest routes and slowest requests, read from the router by the browser over TLS
- Result: Pass
