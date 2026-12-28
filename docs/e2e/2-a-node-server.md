# 2. A Node server

```sh
source tools/e2e/env.sh
$W projects create shop --repo acme/shop && $W env set shop GREETING hello && $W deploy shop && ready shop
r shop.weft.localhost /cart                # "shop v1 greeting=hello path=/cart"
sleep 70 && $W logs shop                   # "GET /cart" under web; "GET /api/tick answered 200" under cron
node tools/e2e/ws.mjs $(host shop.weft.localhost) /live ping "and again"
```

`tools/e2e/ws.mjs` is a WebSocket client as a browser speaks it (a checked handshake, masked text frames) over a raw socket to
the router at 127.0.0.1:8080, since `*.weft.localhost` does not resolve here and a browser's WebSocket cannot set
`Host`: "HTTP/1.1 101 Switching Protocols (accept checks out)", then "shop v1 heard: ping" and "shop v1 heard: and
again", and `$W logs shop` has "socket opened at /live". The shop app answers WebSockets with plain `http` and
`crypto` (`tools/e2e/repos.sh`). Before this the router dropped `Upgrade` as a hop-by-hop header, so no WebSocket
reached an app. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: A Node server: variables, logs, a cron, a WebSocket
- Result: Pass, in containers
