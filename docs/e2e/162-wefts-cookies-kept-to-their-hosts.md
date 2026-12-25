# 162. Weft's cookies kept to their hosts

Over HTTPS, Weft's own cookies carry the `__Host-` name, so a page on another host under the same domain can neither
set nor replace them, and a cookie planted under the plain name is never read (decision 0173). Start the stack with the
control plane on HTTPS, and srv_a's router serving it too, as a server with certificates does:

```sh
WEFT_PUBLIC_URL=https://localhost:4443 tools/e2e/up.sh && source tools/e2e/env.sh
node tools/e2e/https.mjs &                              # https://localhost:4443 to the control plane on :4700
grep 'previews at' /tmp/weft-e2e/cp.log                 # whether previews share a site with the apps or the dashboard
$W projects create shop --repo acme/shop && $W deploy shop --branch feature/login && ready shop
tools/e2e/cert.sh feature-login--shop.preview.weft.localhost && tools/e2e/cert.sh evil.preview.weft.localhost
pkill -x weft-router; cd /tmp/weft-e2e && WEFT_ROUTER_TLS_LISTEN=127.0.0.1:8443 WEFT_ROUTER_SCHEME=https \
  WEFT_ACME_DIRECTORY=http://127.0.0.1:9/directory WEFT_DATA_DIR=$PWD/data-a WEFT_ROUTER_LISTEN=127.0.0.1:8080 \
  nohup ~/weft/target/debug/weft-router >> router-a.log 2>&1 &
```

In Chrome (certificate errors allowed, as the stack's authority is its own): sign in to the dashboard at
https://localhost:4443 and read its cookie; open https://feature-login--shop.preview.weft.localhost:8443/, and read
each Cookie header Chrome sends it. In a second browser, open https://evil.preview.weft.localhost:8443/ and set
`document.cookie` to the first browser's preview session with `Domain=preview.weft.localhost`, under the plain name and
the `__Host-` one; then open the preview. Plant the dashboard's session as `weft_session` on `localhost` and open the
dashboard. Each planted cookie is sent and signs nobody in; Chrome refuses the `__Host-` one with a domain.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: Weft's cookies kept to their hosts over HTTPS (decision 0173): `up.sh`'s stack on this build with `WEFT_PUBLIC_URL=https://localhost:4443` behind `tools/e2e/https.mjs`, srv_a's router restarted with HTTPS on :8443 (`WEFT_ROUTER_SCHEME=https`) and the stack's certificates for `feature-login--shop.preview.weft.localhost` and `evil.preview.weft.localhost`. The control plane said as it started "previews at preview.weft.localhost share a site with weft.localhost, so a preview's script can set cookies weft.localhost is sent, and the other way round (Weft's own cookies stay with their hosts): give previews a domain of their own with WEFT_PREVIEWS_DOMAIN". A preview of feature/login opened with `curl`: 303 to sign-in with `__Host-weft_pending=...; Path=/; ...; Secure`. In Chrome as octocat: the dashboard's session was `__Host-weft_session`, host-only, `Path=/`, Secure, HttpOnly; the preview sent Chrome to sign in and back, Chrome sending it no cookie, then `__Host-weft_pending`, then `__Host-weft_preview` alone, and served the app. In a second browser, a page on the sibling host set octocat's preview session with `Domain=preview.weft.localhost`: Chrome kept it as `weft_preview` for the whole domain and refused it under the `__Host-` name; it sent `weft_preview` to the preview, which sent that browser to sign in. octocat's dashboard session planted as `weft_session` on `localhost` showed the sign-in page; the same value under `__Host-weft_session` was signed in. `weft login`'s page (`/v1/auth/cli`) over HTTPS: to sign-in when signed out, "Sign the weft command line in as octocat?" when signed in. Screens at 1280 and 390 px
- Result: Pass
