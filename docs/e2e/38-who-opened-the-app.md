# 38. Who opened the app

With `up.sh`'s stack, shop's app answering `/who` with what it makes of the header (`tools/e2e/repos.sh`: Node's own
`crypto.verify` with the JWK in `WEFT_IDENTITY_KEY`, then `iss`, `aud` and the minute), pushed to main and to
`feature/who`, octocat a member, previews open to the team's members and production to everyone:

```sh
$W deploy shop --branch feature/who; ready shop; $W deploy shop; ready shop
r feature-who--shop.preview.weft.localhost /who        # 401: "open to people who sign in with GitHub ..."
r shop.weft.localhost /who                             # "nobody"
r shop.weft.localhost /who -H "x-weft-identity: $FORGED"                     # "nobody"
r shop.weft.localhost /who -H "x-weft-identity: $FORGED" -H "X-Weft-Identity: $FORGED"   # "nobody"
r feature-who--shop.preview.weft.localhost /who -H "x-weft-protection-bypass: $BYPASS" -H "x-weft-identity: $FORGED"   # "nobody"
```

`$FORGED` named `admin` for the right host and minute, signed by nothing the server holds. Then Chromium (Playwright,
`--host-rules=MAP *.weft.localhost 127.0.0.1:8080`) opened `http://feature-who--shop.preview.weft.localhost/who`: sent
to the GitHub stand-in, `octocat` typed in, back through the control plane to the preview, which read "octocat, checked,
for 60 s", and a `fetch` of the same page from it, a fresh header, read the same. `monalisa` got the control plane's "Not
allowed: monalisa is not allowed to open this preview ...", so no grant ever reached the router. Inside the preview's
container, `env` held `WEFT_IDENTITY_KEY={"crv":"Ed25519","kid":"1ee5b98c18aa4c80","kty":"OKP","x":"..."}` and the data
directory held only `builds/<shop>/<its revision>`: no `identity-key`, which on the server is `600 root`. No log of the
stack held an identity header.

Shop's firewall from flow 35 was taken off first (`weft firewall remove`, `weft firewall limit shop off`): it refused
this machine. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Who opened the app: shop's preview signed into by octocat in Chromium through the GitHub stand-in, the app checking the router's `x-weft-identity` with the `WEFT_IDENTITY_KEY` it was given and Node's own crypto ("octocat, checked, for 60 s", again on the next request); monalisa refused by the control plane before any grant; a bypass token with a forged header, and production with one and with two, all "nobody"; the key 0600 in the data directory, the JWK alone in the app's environment and nothing of the data directory but its own build inside its container; no log holding a header
- Result: Pass (decision 0059)
