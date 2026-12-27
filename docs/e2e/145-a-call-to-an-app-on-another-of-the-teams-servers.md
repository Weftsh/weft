# 145. A call to an app on another of the team's servers

A call between a team's apps on two servers goes from the caller's router to the router of the server the called app
runs on, over TLS 1.3 at that router's HTTPS port, each router proving itself with its own key, which the routing
table names (decision 0167). The router that takes the call decides it again from its own table.

On `up.sh`'s stack, srv_a's router restarted with `WEFT_E2E_HTTPS=1`'s settings (HTTPS on 127.0.0.1:8443), and a
second agent, srv_b, started as `up.sh` starts srv_a but with its own data folder (`/tmp/wb-d`), `WEFT_MEMORY_MB=8192`
(so a new project lands on it), `WEFT_PUBLIC_ADDRESS=127.0.0.2` and `WEFT_ROUTER_URL=http://127.0.0.2:8080`, beside its
router on 127.0.0.2:8080 and 127.0.0.2:8443 with the same HTTPS settings.

```sh
source tools/e2e/env.sh
$W projects create billing --repo acme/shop && $W deploy billing && ready billing   # placed on srv_b
r front.weft.localhost /call/billing/caller          # 403: front shares no network with billing (decided on srv_a)
$W networks add shop billing && r front.weft.localhost /call/billing/caller   # 200, crossed to srv_b
openssl s_client -connect 127.0.0.2:8443 -servername hop.weft.internal -tls1_3   # no certificate: refused
curl -H "Host: $(host billing.weft.localhost)" -H 'x-weft-hop-caller: <front's revision>' http://127.0.0.2:8080/caller
                                                     # "called by no app": a visitor's header never reaches it
kill <srv_b's router> && r front.weft.localhost /call/billing/caller   # 503, at once; 200 once it is back
$W networks remove shop billing && r front.weft.localhost /call/billing/caller   # 403 within 2 s
$W logs billing | grep 'a call from'                 # srv_b's access log: "allowed a call from front's production ..."
```

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A call to an app on another of the team's servers (decision 0167): `up.sh`'s stack with srv_a's router serving HTTPS on 127.0.0.1:8443, and a second root agent, srv_b (8192 MB, `WEFT_PUBLIC_ADDRESS=127.0.0.2`), with its router on 127.0.0.2:8080 and :8443; `billing` (acme/shop) placed on srv_b, and the routing table's `calls.servers` naming both servers with their routers' keys; front, on srv_a, calling `billing.internal` got 403 "front shares no network with billing.", decided on srv_a; within 2 s of `weft networks add shop billing`, 200 "called by team:team_default:project:front:environment:production, checked", signed by srv_b's router and checked with srv_b's `WEFT_IDENTITY_KEY`; billing's access log on srv_b read "allowed a call from front's production (a private network) from 127.0.0.1 at billing.weft.localhost: 22 requests"; srv_b's channel refused a TLS client with no certificate ("certificate required"), one with an Ed25519 key its table does not list ("access denied") and TLS 1.2 ("protocol version"); a visitor at srv_b sending `x-weft-hop-caller` and `x-weft-caller` got "called by no app"; with srv_b's router stopped, front's call answered 503 "billing runs on another of the team's servers, which cannot be reached right now." in 13 ms, and 200 once it started again; a call across took 8 ms through front, as one to shop on srv_a did; billing taken out of the network, 403 within 2 s
- Result: Pass

- Date: 2026-12-24
- Flow: The same from a spread (decisions 0167 and 0178; `specs/tla/SpreadCallers.tla`): `up.sh`'s stack with HTTPS and srv_b at 127.0.0.2 as above, apps as plain processes, so srv_b's `callers.json` was written by hand with front's revision; `front` and `shop` both home on srv_a in one network. Before the spread, front's call from srv_b answered 502 "The server this app runs on did not take the call"; a spread of front on srv_b put in the store (as the autoscaler ends a quiet app's, within minutes), both tables named srv_b in front's `also_on` and listed its key, and the call answered 200 "called by team:team_default:project:front:environment:production, checked", serving and leaving alike; srv_b naming shop, which it does not run, got 403 "The server that sent this call does not run the app it names."; the spread gone, 502 again
- Result: Pass

- Date: 2026-12-25
- Flow: The same while the app called moves (decisions 0167 and 0071; `specs/tla/CallMoves.tla`): `stack.sh up` with HTTPS and srv_b at 127.0.0.2 as above, apps as plain processes, so both servers' `callers.json` were written by hand with `web`'s revision; `web` (acme/front) and `api` (acme/shop) on srv_a in one network, `http://api.internal/caller` asked every 50 ms from `web`'s port on srv_a while `weft servers drain srv_a` moved both: 821 of 821 calls answered 200, the longest held 10.2 s. Then `pay` (acme/shop) on srv_a, moving to srv_b where `web` ran by then: from srv_b, 200 while its table said it was arriving and srv_a still ran it, 503 "pay is moving between the team's servers. Try again in a moment." for the 10 s of the switch (a call that crosses to a server the app leaves goes no further), 200 after; from srv_a, 359 of 359 answered 200
- Result: Pass

- Date: 2026-12-25
- Flow: The same from the servers an app does not leave (decisions 0167 and 0071; `specs/tla/CallsAcross.tla`): `stack.sh up` with HTTPS, srv_b at 127.0.0.2 and srv_c at 127.0.0.3 as above, apps as plain processes, so the `callers.json` of srv_b and srv_c were written by hand; `api` (acme/shop) on srv_a in one network with an app on srv_b and one on srv_c, and `http://api.internal/caller` asked every 100 ms from the ports of both, a `GET` and a `POST` of 300 KB in turn, while `weft servers drain srv_a` moved `api` to srv_b: 544 of 544 calls from each answered 200, before, during and after the 10 s of the switch, the longest held 10.4 s, and no answer carried `x-weft-hop-moved`
- Result: Pass
