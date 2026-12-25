# 143. A call between a team's apps through the router

## Last run

- Date: 2026-12-10
- Flow: A call between a team's apps through the router (decision 0167), with the agent's part (layer 6) stood in by hand: on the stack with acme/site and acme/shop in the network `shop`, `callers.json` listing port 21901 for site's production revision; the router wrote it back in `callers-held.json` within 0.4 s; `curl -H 'Host: shop.internal' 127.0.0.1:21901` answered shop's own 200 ("shop v1 greeting=hello"), `billing.internal` a 404 "billing is no project of this team." and `shop.weft.localhost` a 404 that says how an app names another; with shop private, visitors got 404 for shop.weft.localhost and shop.internal at :8080 while the caller port still answered 200; with site taken out of the network, 403 "This app is in none of its team's networks.", and 200 again once it was back; shop's access log read "allowed a call from site's production (a private network) from 127.0.0.1"; the port left out of `callers.json` was let go within a second (connection refused)
- Result: Pass
