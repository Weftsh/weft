# 61. An offline server is told once, and its apps keep serving

Two control planes on one Postgres (a fresh database on a throwaway server, migrations run to 44), on :4790 (with the
dashboard) and :4791, a GitHub stand-in on :4793 for octocat's sign-in, an agent srv_p running apps in containers
with its data in `/tmp/wo` and calling :4790, and its router on :8090; acme/shop served from a file.

```sh
weft members add octocat; weft projects create shop --repo acme/shop; weft deploy shop
kill -STOP <the agent's pid>          # it calls no more; its app and router run on
weft activity; weft servers list; curl -H 'Host: shop.weft.localhost' http://127.0.0.1:8090/; weft deploy shop  # weft-bare-host: own control plane (#1554)
# in Chromium as octocat: the Servers page at 1280 and 390 wide
kill -CONT <the agent's pid>; weft activity; weft deployments list shop
```

Shop was built and served ("shop v1 greeting=undefined path=/", 200). 73 s after the agent stopped, the activity log
had, by weft, "srv_p went offline: its apps keep serving as they were, and deploys to it wait until it is back" with
"its agent has not called for 1 minute"; `weft servers list` said offline, last seen 1m ago, still holding shop; the
router still answered 200; Postgres held the agent's last call as `offline_since`. A deploy made then stayed building.
The Servers page showed srv_p offline, "last called 2 minutes ago", and under it "Its apps keep serving as they were;
deploys to it wait until it is back.", then its memory, shop, and Drain and Remove, with nothing scrolling sideways at
phone width. 20 s after the agent went on, the log had "srv_p is back online after 2 minutes" ("its agent is calling
again"), `offline_since` was empty, and the waiting deploy built and became production. After two more looks each
entry was there once: both were written by the plane on :4790, the one on :4791 wrote none. The log also had "shop's
production is down", from the uptime check: this stack did not set `WEFT_UPTIME_VIA` (as `tools/e2e/up.sh` does), so
the check looked up shop.weft.localhost, which does not resolve here. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: An offline server is told once: two control planes on one Postgres (migration 44), srv_p's agent stopped with SIGSTOP; the team told once in the activity log that it went offline, its app still served through the router, a deploy waiting, the Servers page saying what offline means at desktop and phone widths; the agent resumed, the team told once it is back, the waiting deploy built
- Result: Pass (decision 0074)
