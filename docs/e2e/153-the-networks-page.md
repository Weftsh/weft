# 153. The Networks page

The stack of flow 152, on this build, front, shop and site in the network `shop`. In Chrome at 127.0.0.1:4700/networks/,
signed in with the GitHub stand-in as octocat, at 1280 and 390 wide, change the networks on the page and, after each
change, have front call shop through the router (acme/front's `/call/<project>/<path>`, flow 144):

```sh
source tools/e2e/env.sh
curl -s -H "Host: $(host front.weft.localhost)" http://127.0.0.1:8080/call/shop/caller   # "shop answered 200: called by ..." or 403
```

Take front out of `shop` (403); make `pair` with "New network", put front and shop in it (200); let its previews reach
production; delete it, typing its name (403); put front back in `shop` (200). Then read front's Access tab, follow "See
networks", and find the link to the page under the list of projects.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: The Networks page (decision 0167): on `up.sh`'s stack, in Chrome signed in as octocat at 1280 and 390 wide, with front's `/call/shop/caller` asked through the router after each change made on the page: the card `shop` read "shop holds front, shop and site: each reaches the others at http://<project>.internal." and front's call reached shop (200, "called by team:team_default:project:front:environment:production, checked"); "Take out" on front made shop answer it 403 "front shares no network with shop."; "New network" made `pair` ("Made the network pair: put projects in it below."), "Put in" front and then shop, the select back at "Pick one" each time, and the call reached shop again; "Let previews reach production" turned pair's line to "Previews reach the same branch's previews, and production where a project has none."; deleting pair, its name typed in a dialog centred over the page, made shop answer 403 again, and putting front back in shop 200. Each answer had changed by the first call after the page showed the change (3 to 15 ms). front's Access tab read "In shop, with shop and site: each reaches the others at http://<project>.internal." with "See networks" leading to the page, and the list of projects linked `/networks/`; no sideways scroll at either width. The first screenshots showed every confirm dialog at the window's top left, its title above it: fixed here (see Known fixes)
- Result: Pass
