# 144. A team's apps call each other by name

An app calls another of its team's projects at `http://<project>.internal` (decision 0167): the agent gives each running
revision a caller port the router listens on, forwards the app's port 80 to it, and shows the app a hosts file naming
the team's projects. The router lets a call in only within one of the team's networks, and tells the target who called.

```sh
$W projects create front --repo acme/front && $W deploy front && ready front    # acme/front: /call/<project>/<path>
cat /tmp/weft-e2e/data-a/callers.json /tmp/weft-e2e/data-a/callers-held.json   # a port per revision, held by the router
r front.weft.localhost /hosts                    # the server's hosts, then <project>.internal for each of the team's
r front.weft.localhost /call/shop/caller         # 403 until front is in a network with shop
$W networks add shop front && r front.weft.localhost /call/shop/caller   # "called by team:...:project:front:..., checked"
r front.weft.localhost /call/billing/            # ENOTFOUND: no project of the team
$W access private shop on && r front.weft.localhost /call/shop/caller    # still 200; visitors get 404
$W deploy front --branch feature                 # its own port; its call 503 without shop's preview of feature
$W networks remove shop front && r front.weft.localhost /call/shop/caller   # 403, and once its minute ends:
$W logs shop | grep 'refused a call'             # "refused a call from front's production (front is in none of ...)"
```

acme/shop answers `/caller` with whom the router's `x-weft-caller` names, checked with the key the agent gave it, as
`/who` checks `x-weft-identity` (`tools/e2e/repos.sh`). Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A team's apps call each other by name (decision 0167), the agent's part included: acme/front deployed beside acme/shop and acme/site; the agent gave front's and shop's revisions a caller port each in `callers.json`, the router held both, and front's container read the team's three projects as `<project>.internal` in its `/etc/hosts`; front, in no network, got shop's 403 "This app is in none of its team's networks."; added to the network `shop`, within 1 s shop answered 200 "called by team:team_default:project:front:environment:production, checked", its `x-weft-caller` checked against its own `WEFT_IDENTITY_KEY`; `billing.internal` did not resolve (ENOTFOUND) and `site.internal` served site; with shop private, visitors got 404 at shop.weft.localhost and as `shop.internal` at :8080, and front's call 200; front taken out, 403 within 1 s; front's preview of `feature` got its own port, and its call 503 "shop has no preview of feature, and shop keeps previews from production."; the stack restarted, `callers.json` came back unchanged and the call answered at once; shop's access log read "allowed a call from front's production (a private network) from 127.0.0.1 at shop.weft.localhost"; with a router that counts refusals, front taken out of every network and then put in `edge` alone, shop's log read "refused a call from front's production (front is in none of the team's networks)" and "... (front shares no network with shop) from 127.0.0.1 at shop.weft.localhost: 2 requests", and front's call to `billing.internal` counted nowhere
- Result: Pass
