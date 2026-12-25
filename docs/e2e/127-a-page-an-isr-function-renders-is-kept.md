# 127. A page an ISR function renders is kept, each page of its route apart, and goes to the bucket and back

acme/visr writes what SvelteKit's Vercel adapter (7.0.5) writes for a route with `isr`: `functions/blog/[slug].func`
a link to `render.func`, whose function counts its renders and says which page `__pathname` names, its
`.prerender-config.json` (`expiration` 20, `allowQuery: ["__pathname"]`, `passQuery`, a test `bypassToken`), and the
route `^(/blog/[^/]+?)$` → `/blog/[slug]?__pathname=$1` after the filesystem. With moto on :5056 and the stack
started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`:

```sh
$W projects create visr --repo acme/visr && $W deploy visr && ready visr   # no warning
r visr.weft.localhost /blog/hello -i          # MISS, "Render 1 of /blog/hello"
r visr.weft.localhost /blog/hello -i          # HIT, the same render, Age 0
r visr.weft.localhost /blog/other -i          # MISS, "Render 2 of /blog/other": kept apart by the route's query
r visr.weft.localhost '/blog/hello?utm=mail' -i   # HIT, render 1: utm is not an allowed parameter
# 22 s later, past its expiration:
r visr.weft.localhost /blog/hello -i          # STALE, render 1, Age 28; then HIT, render 3, rendered behind it
r visr.weft.localhost /blog/hello -i -H 'cookie: __prerender_bypass=<the token>'   # BYPASS, render 4
r visr.weft.localhost /blog/hello -i -H 'cookie: __prerender_bypass=<another>'     # HIT, render 3
r visr.weft.localhost /blog/hello -i -H 'x-prerender-revalidate: <the token>'      # REVALIDATED, render 5
r visr.weft.localhost /blog/hello -i          # HIT, render 5
r visr.weft.localhost '/blog/hello?__pathname=/blog/other' -i   # HIT, render 2: a visitor's __pathname wins until
                                              #   route transforms apply (decision 0148)
echo x | $W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket e2e-weft --access-key-id x
# a minute later: weft/isr/<project>/<revision>/router/<sha256 of each key> and its manifest.json in the bucket
```

Last run 8 December 2026: every answer above as written, each kept page one line of JSON (its key, status, headers
and when it was rendered) and its body. The stack restarted with the router and agent
of this commit served `/blog/hello` from the kept file (STALE, Age 58) and rendered it again behind. A second deploy,
with the bucket connected, kept two pages and sent them and its build to the bucket; with the agent stopped and that
revision's build and kept pages removed from the server, the agent started again took both from the bucket:
`/blog/hello` and `/blog/two` answered their first renders (STALE, Age 67), and a new page rendered.

## Last run

- Date: 2026-12-08
- Flow: A page an ISR function renders is kept as on Vercel (decision 0148): acme/visr, SvelteKit's adapter's shape, `/blog/[slug]` one function kept by the `__pathname` its route adds; MISS, HIT, each page apart, an unlisted parameter a HIT, STALE then rendered behind, the bypass cookie and the revalidate header; kept across a router restart, sent to a moto bucket and taken back by an agent that lost them; and Gatsby's deferred page MISS then HIT (flow 126)
- Result: Pass
