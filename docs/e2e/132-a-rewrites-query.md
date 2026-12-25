# 132. A rewrite's query

acme/vapi (flow 112's functions) gains `api/q.js`, which answers its URL and query, and rewrites of `/blog/:slug` to
`/api/q` and `/find` to `/api/q?mode=fast&from=find` beside its `/u/:id` to `/api/users/:id?from=u`. acme/vplain (flow 109's plain
Node server, which answers the URL it was asked for) gains a vercel.json with rewrites of `/v1/:path*` to
`/api/:path*?from=v1`, `/p/:id` to `/item` and `/t/:id` to `/item?tab=info#top`.

```sh
git -C /tmp/weft-e2e/work/vapi push -q /tmp/weft-e2e/git/acme/vapi.git HEAD:main       # f5fa8b3
git -C /tmp/weft-e2e/work/vplain push -q /tmp/weft-e2e/git/acme/vplain.git HEAD:main   # 6bf31d6
$W projects create vapi --repo acme/vapi && $W deploy vapi && ready vapi
$W projects create vplain --repo acme/vplain && $W deploy vplain && ready vplain
r vapi.weft.localhost /blog/hello          # {"url":"/blog/hello?slug=hello","query":{"slug":"hello"}}
r vapi.weft.localhost '/blog/hello?slug=x' # ...{"slug":"x"}: the visitor's value
r vapi.weft.localhost '/blog/a%23b'        # {"url":"/blog/a%23b?slug=a%23b","query":{"slug":"a#b"}}
r vapi.weft.localhost '/find?mode=slow'    # ...{"mode":"slow","from":"find"}
r vapi.weft.localhost '/u/7?from=me'       # {"id":"7!","from":"me",...}
r vplain.weft.localhost '/v1/users?from=me&page=2'   # Hello from a plain server at /api/users?from=me&page=2
r vplain.weft.localhost '/p/7'             # ... at /item?id=7
r vplain.weft.localhost '/p/7?id=9'        # ... at /item?id=9
r vplain.weft.localhost '/t/7'             # ... at /item?tab=info&id=7
r vplain.weft.localhost '/t/7?tab=x'       # ... at /item?id=7&tab=x
```

Last run 9 December 2026: every answer as written beside it. The first run found `/t/7?tab=x` reaching the app as
`/item?id=7`: the destination's fragment stayed in, the visitor's query was joined after it, and the request target cut
everything from the `#`. The destination is now asked for without its fragment; the tests of it
(`a_rewrite_whose_fragment_says_a_parameter_adds_none_and_asks_for_no_fragment`, and the router's
`follows_the_deploys_routes_before_the_app`) failed before that change, as did the tests of the rest.

## Last run

- Date: 2026-12-09
- Flow: A rewrite's query (decision 0153): acme/vapi's `/blog/:slug` to `/api/q` hands the function `slug`, `/find` to `/api/q?mode=fast&from=find` keeps a visitor's `mode` over the destination's, and `/u/:id` to `/api/users/:id?from=u` a visitor's `from`; acme/vplain's app hears `/v1/:path*` to `/api/:path*?from=v1` with the visitor's query over `from=v1`, `/p/:id` to `/item` as `/item?id=7`, and `/t/:id` to `/item?tab=info#top` without its fragment, the visitor's `tab` kept
- Result: Pass
