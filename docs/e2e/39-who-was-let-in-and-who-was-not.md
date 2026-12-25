# 39. Who was let in, and who was not

The stack and shop of flow 38, with its bypass token, from 02:27:57 to 02:28:00 UTC:

```sh
node signin.cjs http://feature-who--shop.preview.weft.localhost/who octocat    # "octocat, checked, for 60 s"
node signin.cjs http://feature-who--shop.preview.weft.localhost/who monalisa   # the control plane's "Not allowed"
r feature-who--shop.preview.weft.localhost /who                                  # 401
r feature-who--shop.preview.weft.localhost /who -H 'x-weft-protection-bypass: wbt_not_ours'    # 401
r feature-who--shop.preview.weft.localhost "/who?token=wst_should_not_be_logged" -H "x-weft-protection-bypass: $BYPASS"   # 3 times
r shop.weft.localhost /who                                                       # "nobody"
$W logs shop | grep ' access '
```

`weft logs shop` had monalisa's line at once, from the control plane, which refused them before any grant (`refused
monalisa (GitHub) at feature-who--shop.preview.weft.localhost as they signed in: the project's policy keeps them out`).
The 02:27 minute came 6 s after it ended, from the router through the agent: `allowed octocat (GitHub) from 127.0.0.1
at feature-who--shop.preview.weft.localhost: 3 requests`, `sent a browser to sign in ...: 2 requests` (octocat's and
monalisa's) and `refused a request with no session or token ...: 1 request` (the check that the preview was up). The
02:28 minute came 3 s after it ended: `allowed a bypass token ...: 3 requests`, `refused a bypass token that does not
work ...: 1 request` and `refused a request with no session or token ...: 1 request`. No access line held a path or
`wst_` (the app's own `web` lines print its paths, which is the app's doing), production logged nothing, and
`data-a/access/` was empty after each.

With the agent stopped (`kill -STOP`) at 02:29:15 and five requests with no session, the router wrote
`access/1796351340000.json` at 02:30:01 (`refused a request with no session or token ...: 5 requests`); `kill -CONT`
sent it within a second and removed the file. `weft mcp`'s `get_logs` for shop answered the same 8 lines among the
rest. Signed in as octocat, the dashboard's Logs tab showed them beside the app's own lines at 1280 and 390 px wide,
nothing scrolling sideways. Each minute's lines carry the minute's start, so they follow lines printed after it. Last
run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: The access log: shop's preview signed into by octocat in Chromium, monalisa refused at sign-in, a program with no token, one with a bypass token that is not shop's and three with shop's (with `?token=` in the path); each minute in `weft logs shop` from `access` 3 to 6 s after it ended, a line per person or credential and address with its count, monalisa's from the control plane as it happened, no path and nothing for production; a minute kept on disk while the agent was paused and sent within a second of it going on, the file gone; the same lines through `weft mcp`'s `get_logs` and on the dashboard's Logs tab at 1280 and 390 px wide, nothing scrolling sideways
- Result: Pass (decision 0059)
