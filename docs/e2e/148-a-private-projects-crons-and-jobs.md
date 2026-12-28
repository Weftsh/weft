# 148. A private project's crons and jobs

A private project has no public address, but its production's crons run and its background jobs are delivered as any
production's are (decision 0167): the agent sends them through its router with the server's local key, and the router
matches a private project's names for those requests alone.

```sh
source tools/e2e/env.sh
$W access private shop on                       # acme/shop's vercel.json runs /api/tick every minute
r shop.weft.localhost /api/tick                 # 404 "No app is deployed at shop-<scope>.weft.localhost."
curl -H "Host: $(host shop.weft.localhost)" -H "x-weft-local-key: $(openssl rand -hex 32)" 127.0.0.1:8080/api/tick   # 404
$W logs shop | grep cron                        # "cron ... GET /api/tick answered 200", once a minute
$W jobs enqueue shop --path /api/email && $W jobs list shop    # done, 1 of 5
```

Last run 10 December 2026: see below.

## Last run

- Flow: A private project's crons and jobs (decision 0167): on `up.sh`'s stack restarted on this build, with acme/shop (whose vercel.json runs `/api/tick` every minute) private since flow 142, shop's names were in `routes.json`'s `private` alone, and a visitor's `/api/tick` (with no key, and with a made-up `x-weft-local-key`) answered 404 "No app is deployed at shop.weft.localhost."; `weft logs shop` held no cron line after 02:29, when it was last public, until this build, whose agent called it at 09:48 and 09:49 (`cron ... GET /api/tick answered 200`); `weft jobs enqueue shop --path /api/email` was delivered on its first attempt (200, `done`). The first call, at 09:47:33, answered 502: the agent ran that minute's cron in the second it started shop again after `up.sh`, while the router still held the ports of the run before
