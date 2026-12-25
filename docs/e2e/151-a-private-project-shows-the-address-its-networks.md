# 151. A private project shows the address its networks reach

The stack of flow 150, on this build, shop private since flow 142, `weft members add octocat` once.

```sh
$W projects list               # shop: http://shop.internal
$W projects get shop --json    # "url": "http://shop.internal", "private": true
$W deployments list shop       # each row's URL: http://shop.internal
$W uptime shop                 # says it is private, and nothing checks it from outside
```

Then in Chrome at 127.0.0.1:4700, signed in with the GitHub stand-in as octocat, at 1280 and 390 wide: the projects
list, shop's page, its Deployments and its Domains tab.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A private project shows the address its networks reach (decision 0167): on `up.sh`'s stack on this build, `weft projects list` and `weft projects get shop` gave shop's URL as `http://shop.internal` (every public project's stayed `https://<name>.weft.localhost`), `--json` with `"private": true`; `weft deployments list shop` gave each deployment `http://shop.internal`; `weft uptime shop` said "shop is private: it has no public address, so nothing checks it from outside" where flow 150 still listed its old checks, while `weft uptime site` read 396 of 396. In Chrome, signed in as octocat at 1280 and 390 wide: the list, shop's page and its deployments showed "Private" and `http://shop.internal` as words, no link to it on the page, and the Domains tab said why shop can have no domain, with no form to add one; no sideways scroll at either width
- Result: Pass
