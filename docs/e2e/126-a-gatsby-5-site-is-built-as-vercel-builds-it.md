# 126. A Gatsby 5 site is built as Vercel builds it, with its pages rendered on request and its Functions

acme/vgatsby is a Gatsby 5 site, with no deploy file: `gatsby` ^5.13.7 and React 18 (fetched from the registry),
`engines.node` 20.x, `trailingSlash: 'always'`. It has:

- a home page and a `/new/` page, and its own 404 page;
- `/ssr/`, which `getServerData` renders on request with an `x-rendered-by` header;
- `/dsg/`, deferred (DSG);
- a Gatsby Function, `src/api/hello.js`;
- in gatsby-node: a permanent redirect `/old/` → `/new/`, a temporary one `/later/` → `/new/`, a 200 from `/docs/*`,
  and an `onPostBuild` of its own that writes `public/own.txt`.

```sh
$W projects create vgatsby --repo acme/vgatsby && $W deploy vgatsby && ready vgatsby
  # warning: `/docs/*` (a `*` with no parameter before it) is not a source Vercel's routing reads, so, as on
  #   Vercel, none of its redirects with status 200 (rewrites) are applied; the others are
  # runs: the functions api/hello, ssr/index.html, dsg/index.html and their page data
r vgatsby.weft.localhost /about -D -          # 308 to /about/ (Gatsby's trailing slash)
r vgatsby.weft.localhost /old/ -D -           # 308 to /new/;  /later/ 307 to /new/
r vgatsby.weft.localhost /new/                # 200, <h1>The new page</h1>
r vgatsby.weft.localhost /own.txt             # 200, the site's own onPostBuild (it ran before Weft's hook)
r vgatsby.weft.localhost '/ssr/?name=weft' -D -   # 200, x-rendered-by: getServerData, <h1>Rendered for weft</h1>
r vgatsby.weft.localhost /page-data/ssr/page-data.json -D -   # 200, its page data, a strong ETag
r vgatsby.weft.localhost /dsg/ -i            # 200, <h1>Deferred page</h1>, rendered by Gatsby's engine:
                                              #   x-vercel-cache: MISS, then HIT (decision 0148), its page
                                              #   data the same; /ssr/ is rendered every time, with none
r vgatsby.weft.localhost '/api/hello/?name=weft'   # 200, {"hello":"weft","method":"GET"}
r vgatsby.weft.localhost /missing/ -D -       # 404, Gatsby's own 404 page;  /docs/x/ the same
```

Last run 8 December 2026: every answer above as written. The build ran `npm install` and `npm run build` (Gatsby
5.16.1, as `^5.13.7` resolved) on Node 20.20.2, fetched from nodejs.org, under the agent's runc, with the hook put
in place first. A second deploy, on the build cache's `node_modules`, answered the same. The router was this commit's.
Again on 8 December 2026 with the router that keeps prerendered answers: no warning but `/docs/*`'s, `/dsg/` and
`/page-data/dsg/page-data.json` each MISS then HIT, `/ssr/` with no `x-vercel-cache`.
