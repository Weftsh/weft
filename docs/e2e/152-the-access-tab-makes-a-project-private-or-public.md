# 152. The Access tab makes a project private or public

The stack of flow 151, on this build, shop private and storefront with the custom domain `www.storefront.example`. In
Chrome at 127.0.0.1:4700, signed in with the GitHub stand-in as octocat, at 1280 and 390 wide, open shop's Access tab
and, between each step, ask the router for shop as a visitor:

```sh
source tools/e2e/env.sh
curl -s -o /dev/null -w '%{http_code}\n' -H "Host: $(host shop.weft.localhost)" http://127.0.0.1:8080/   # 404 while private
```

Press "Make public" (marked for a person to confirm), read the row and the header, ask the router (200); press "Make
private", read them again, ask the router (404). Then press "Make private" on storefront's Access tab: it is refused,
with why.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: The Access tab makes a project private or public (decision 0167): on `up.sh`'s stack of flow 151, in Chrome signed in as octocat at 1280 and 390 wide, shop's Access tab began "Private: visitors are answered 404, and only the projects in its networks reach it, at http://shop.internal. The rows below hold once it is public again." with "Make public" marked for a person to confirm, while the router answered `Host: shop.weft.localhost` 404; "Make public" turned the row to "Public: visitors reach shop at its own address", the header linked `https://shop.weft.localhost` again and the router answered 200; "Make private" put the row, the Private mark and `http://shop.internal` back, and the router answered 404 again. storefront, which answers on `www.storefront.example`, was refused with "storefront answers on www.storefront.example: remove its custom domains first, as a private project has no public address"; no sideways scroll at either width
- Result: Pass
