# 124. A static site is found, built and served by Vercel's preset for it

acme/veleventy has an `index.md` and `@11ty/eleventy` 3.1.2 (fetched from the registry), and no build script.
acme/vangular names `@angular/cli` and has a `vercel.json` whose `installCommand` is `true`; its `build` script stands in
for `ng build`, writing `dist/vangular/browser/index.html` and `dist/vangular/server/server.mjs`. acme/vstorybook's
`build` script fails, and its `storybook` is a package in the repository whose program writes
`storybook-static/index.html` with the words it was given.

```sh
$W projects create veleventy --repo acme/veleventy && $W deploy veleventy && ready veleventy
                                       # runs: the router, serving the files in `_site`
r veleventy.weft.localhost /           # <h1>Hello from Eleventy</h1>: `npx @11ty/eleventy` ran, as Vercel's preset says
$W deploy vangular && ready vangular   # runs: the router, serving the files in `dist/vangular/browser`
r vangular.weft.localhost /            # <h1>Angular browser build</h1>
r vangular.weft.localhost /server/server.mjs   # 404: only the browser folder is served
$W deploy vstorybook && ready vstorybook       # runs: the router, serving the files in `storybook-static`
r vstorybook.weft.localhost /          # <h1>Storybook: build</h1>: `storybook build` ran, not the build script
```

Last run 8 December 2026: every answer above as written, each build under the agent's runc.
