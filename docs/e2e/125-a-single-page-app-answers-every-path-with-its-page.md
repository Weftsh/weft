# 125. A single-page app answers every path with its page, as Vercel's preset routes it

acme/vcra is a Create React App, with no deploy file: `react-scripts` 5.0.1, React 18 (fetched from the registry),
`engines.node` 20.x, a `public/index.html` titled "CRA on Weft" and a `src/index.js` that renders a heading.

```sh
$W projects create vcra --repo acme/vcra && $W deploy vcra && ready vcra
                                         # runs: the router, serving the files in `build`
r vcra.weft.localhost /settings/profile -D -   # 200, the page (<title>CRA on Weft</title>), cache-control: s-maxage=0
r vcra.weft.localhost /static/js/main.<hash>.js -D -   # 200, cache-control: s-maxage=31536000, immutable
r vcra.weft.localhost /static/js/gone.js -D -   # 404: a missing script is not answered with the page
r vcra.weft.localhost / -D -                    # 200, the file itself: public, max-age=0, must-revalidate
```

Last run 8 December 2026: every answer above as written; the build ran `npm install` and `npm run build` on Node
20.20.2, fetched from nodejs.org, under the agent's runc, and the router was this commit's.
