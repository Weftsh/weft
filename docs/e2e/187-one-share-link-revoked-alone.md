# 187. One share link revoked alone

Each share link made since decision 0186 carries an id inside what is signed, and the routing table names a project's
revoked links, so routers refuse one alone, in a browser that already opened it too, and let the project's others in.
The project's logs name the link each visitor came in by. A data folder on a small disk of its own, and shop's
`review` branch deployed:

```sh
weft share shop --branch review                     # exit 6 while share links are off
weft access allow shop share-links
weft share shop --branch review --days 2            # the link, and `weft share-links revoke shop shl_…`
weft --json share shop --branch review > a.json; weft --json share shop --branch review > b.json
curl -H "Host: <a.json's host>" "http://127.0.0.1:18780/.weft/share?link=…"   # 303 and a cookie; then / answers 200
weft share-links list shop                          # each link: branch, made by, runs out
weft share-links revoke shop <a.json's id>          # a's browser refused within seconds; b's still let in
weft share-links revoke shop <a.json's id>          # "already revoked ...: nothing changed."
weft share-links revoke shop shl_nothing            # exit 5
kill <router>; weft-router &                        # a still refused, b let in
weft logs shop | grep access                        # "allowed share link shl_… from ...", before and after the restart
```

Last run 12 December 2026: see below.

## Last run

- Date: 12 December 2026
- Flow: One share link revoked alone (decision 0186): this build's control plane in memory on 127.0.0.1:4790, a server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18780) keep their data on a 256 MB tmpfs (this sandbox's disk is under the agent's floor, decision 0185), and shop's `review` branch deployed. `weft share` while share links were off exited 6, "share links are off for shop: turn them on with `weft access allow shop share-links`". Once on, it printed the link and "Revoke it alone with `weft share-links revoke shop shl_…`; stop every link at once with `weft access deny shop share-links`." Two more links, A and B: with no link the preview answered 401; browser a opened A and browser b opened B, each 303 then 200, "shop review". `weft share-links list shop` showed all three, "made by the operator's token 0s ago, runs out in 2 days". `weft share-links revoke shop <A>` said "routers refuse it from their next refresh, within seconds, in browsers that already opened it too"; browser a, holding A's cookie, was refused 10 ms later (401, sent to sign in), browser b was still answered 200, A opened afresh in a new browser was refused (401, "This share link does not work: it ran out, it was revoked, ...") and B opened afresh was let in. The router's `routes.json` named A's id under shop's access. Revoking A again said "already revoked by the operator's token: nothing changed.", exit 0; an unknown id exited 5, "shop has no share link shl_nothing: its links are listed by `weft share-links list shop`". The list then said "; revoked by the operator's token 0s ago" beside A, and `weft activity` showed `share_links.revoke` (twice) and `share.create` (three times). An agent token reaching shop's previews alone listed the links (exit 0) and was refused revoking B (exit 4, "this token reaches the previews of shop only: this changes or reads production..."); b was still let in. The router restarted (SIGTERM): a 401, b 200, A opened afresh 401. `weft access deny shop share-links`: b 401; allowed again: b 200, a still 401. `weft logs shop` named each link by its id: "allowed share link shl_agrh… from 127.0.0.1 at review--shop.preview.weft.localhost: 2 requests", B's 6 before the restart and 2 after, beside "refused a request with no session or token" (3 and 3) and "refused a share link that does not work" (1 and 1). The run before, on the build without the fix here, found the router restart had lost every access line of the minute it stopped in (only the second router's three lines were logged): a router now keeps that minute's lines as it stops, and the next router's join them.
