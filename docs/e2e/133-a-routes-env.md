# 133. A route's `env`

acme/vplain (flow 132) gains a rewrite of `/sec/:p` to `/$SECTION/:p?not=$OTHER` that lists `SECTION` in its `env`, and a
redirect of `/go/:p` to `$SITE_URL/:p` that lists `SITE_URL`. acme/visr (flow 131's build output) gains a route for
`^/named$` that lists `SITE_NAME`, sends the request to `/fn?name=$SITE_NAME&other=$OTHER`, sets `x-site: $SITE_NAME`
and `x-other: $OTHER`, and has a `response.headers` transform setting `x-tagged` to `$SITE_NAME-$OTHER` that lists
`SITE_NAME` too. Each project is given the variables, `OTHER` among them, before its deploy.

```sh
git -C /tmp/weft-e2e/work/vplain push -q /tmp/weft-e2e/git/acme/vplain.git HEAD:main   # 83d1da8
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git HEAD:main       # e27f199
$W env set vplain SECTION docs && $W env set vplain SITE_URL https://example.org && $W env set vplain OTHER never-filled
$W deploy vplain && ready vplain
$W projects create visr --repo acme/visr
$W env set visr SITE_NAME acme && $W env set visr OTHER never-filled
$W deploy visr && ready visr
r vplain.weft.localhost /sec/x             # Hello from a plain server at /docs/x?not=$OTHER
r vplain.weft.localhost /go/start -I       # 307, location: https://example.org/start
r vplain.weft.localhost /v1/a              # ... at /api/a?from=v1: flow 132's rules as they were
r visr.weft.localhost /named -i            # x-site: acme, x-other: $OTHER, x-tagged: acme-$OTHER,
                                           # Rendered by the function at /named?name=acme&other=$OTHER
stat -c %a /tmp/weft-e2e/data-a/builds/prj_*/rev_*.route-env.json   # 600 for each revision
```

Last run 9 December 2026: every answer as written beside it. vplain's file held `SECTION` and `SITE_URL`, visr's
`SITE_NAME`, and the revision deployed before vplain's rules an empty map; none of the agent's, router's or control
plane's logs held a filled value.

## Last run

- Date: 2026-12-09
- Flow: A route's `env` (decision 0154): acme/vplain's rewrite of `/sec/:p` to `/$SECTION/:p?not=$OTHER` listing `SECTION` reaches the app as `/docs/x?not=$OTHER`, its redirect of `/go/:p` to `$SITE_URL/:p` answers 307 to `https://example.org/start`; acme/visr's build output route fills `$SITE_NAME` in its `dest`, its headers and its transform's `args`, never the unlisted `$OTHER`; the router's file of each revision is mode 600 and holds only the names its routes list
- Result: Pass
