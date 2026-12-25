# 184. Browsers are told to use HTTPS alone

Every answer the router gives a visitor over HTTPS carries `Strict-Transport-Security: max-age=63072000`, as Vercel's
does for a custom domain, unless the deploy's headers or the app set their own; plain HTTP carries none. The control
plane carries it when its public address is HTTPS (decision 0183). A router on flow 179's site, whose deploy sets its own
header on `/own(.*)`:

```sh
WEFT_DATA_DIR=/tmp/w184 WEFT_ROUTER_LISTEN=127.0.0.1:18280 WEFT_ROUTER_TLS_LISTEN=127.0.0.1:18543 weft-router &
curl -sI --cacert chain.pem --resolve sl.weft.test:18543:127.0.0.1 https://sl.weft.test:18543/          # max-age=63072000
curl -sI --cacert chain.pem --resolve sl.weft.test:18543:127.0.0.1 https://sl.weft.test:18543/own/page  # the deploy's alone
curl -sI --resolve sl.weft.test:18280:127.0.0.1 http://sl.weft.test:18280/cart                       # 308, none
WEFT_LISTEN=127.0.0.1:4793 WEFT_PUBLIC_URL=https://cp.weft.test weft-control-plane &                    # max-age=63072000
WEFT_LISTEN=127.0.0.1:4793 WEFT_PUBLIC_URL=http://127.0.0.1:4793 weft-control-plane &                   # none
```

Last run 11 December 2026: see below.

## Last run

- Flow: Browsers are told to use HTTPS alone (decision 0183): this build's router on a copy of flow 179's site (`sl.weft.test`, its self-signed certificate), whose deploy sets `Strict-Transport-Security: max-age=31536000; includeSubDomains` on `/own(.*)`, HTTPS on 127.0.0.1:18543 and plain HTTP on :18280. Over HTTPS `/` answered 200 with `strict-transport-security: max-age=63072000`; `/own/page` answered 404 with the deploy's own value alone, one header; a name nothing serves (`nothing.weft.test`) answered 404 with `max-age=63072000`. Plain HTTP to `/cart` answered 308 to `https://sl.weft.test/cart` with none. The e2e stack's router, the build before (started 14:06), answered a preview over HTTPS with none. This build's control plane with `WEFT_PUBLIC_URL=https://cp.weft.test`: `/` 200, `/v1/auth/cli` 400, `/v1/openapi.json` 200, `/v1/projects` 401 without a token and 200 with one, each with `max-age=63072000` beside `nosniff`; restarted with `WEFT_PUBLIC_URL=http://127.0.0.1:4793`, `/` and `/v1/projects` carried `nosniff` and no `strict-transport-security`
- Result: Pass
