# 0147: A Gatsby site is built as Vercel builds it

Date: 2026-12-08. Status: accepted.

## Question

Decision 0146 serves a Gatsby site's `public` folder with Gatsby's preset routes. On Vercel, a site on Gatsby 4 or later
does more. Its redirects (`createRedirect`) answer. Its trailing slash and path prefix are kept. Its pages rendered on
request (SSR) or on their first request (DSG) render. Its Gatsby Functions answer under `/api/`. On Weft, none of these
worked: a redirect fell through to a 404, and a page Gatsby renders on request was missing. How does Weft build such a
site?

## What Vercel does

Read from `@vercel/static-build` 34.0.0 and `@vercel/gatsby-plugin-vercel-builder` 2.2.95, both from npm and never run.

- **When.** For the `gatsby` preset, static-build reads the range `package.json` gives `gatsby`, takes the first
  version in it (`semver.coerce`), and goes on only for 4.0.0 and later.
- **gatsby-node.** It looks for `gatsby-node.ts`, `.mjs`, then `.js`. It moves the first one found to
  `gatsby-node.<ext>.__vercel_builder_backup__.<ext>` and writes in its place a file that runs the site's own
  `onPostBuild`, then the plugin's. Where there is none, it writes a `gatsby-node.js` that is the plugin's. It puts
  the files back when the build ends.
- **onPostBuild.** The plugin reads Gatsby's store and writes `.vercel/output`:
  - Every file of `public`, linked into `static/<pathPrefix>`.
  - A Node function for each Gatsby Function at `api/<pathPrefix>/<route>`, bundled from its source with esbuild.
    One that fails to build is left out.
  - For each SSR or DSG page, a function at `<pathPrefix>/<path>/index.html` and at its page data,
    `<pathPrefix>/page-data/<path>/page-data.json`. Each runs Gatsby's engines from the build's `.cache`. It copies the
    datastore to `/tmp` once, then makes a GraphQL engine per request and calls `getData`, then `renderHTML` or
    `renderPageData`. It sends `getServerData`'s headers and status, and gives page data the `etag` package's ETag.
    A DSG page's function has a `prerender-config.json` that keeps what it rendered for 600 seconds.
  - `config.json`'s routes come from `@vercel/routing-utils`' `getTransformedRoutes`. Gatsby's trailing slash
    (`always` or `never`) comes first, then its redirects: a 200 is a rewrite, anything else a redirect, 308 or 307 by
    `isPermanent`. Then `{ "handle": "error" }`, then a 404 to `<pathPrefix>/404.html` for every path outside `/api`
    when there is a prefix, then to `404.html`.
- **Error routes.** Vercel's router takes only the first error route that matches; `vercel dev` (CLI 50.44.0) does the
  same. So a site with a prefix answers a miss with its prefix's `404.html` alone.

## Decision

- **Detecting the hook.** The frameworks adapter marks a Gatsby site whose range for `gatsby` starts at 4 or later with
  a build hook (`BuildHook::Gatsby` on the deploy spec). Like Vercel, it reads the range as written: `file:./gatsby-5`
  reads as 5, `latest` as none.
- **Putting the hook in place.** Before the build's commands run, the agent puts Weft's hook in place.
  - It writes `.weft/gatsby-hook.cjs` and `.weft/gatsby-ssr.cjs`.
  - It wraps gatsby-node as Vercel does, in its three shapes, with the backup named `__weft_backup__`.
  - Each file is written within the build through no link, as the function hosts are. A gatsby-node that is a link is
    moved as itself.
  - A build retried in the same folder keeps the site's own gatsby-node and never wraps the wrapper.
  - A builder that cannot put the hook in place fails the build and says why, rather than serve the site without its
    routes.
- **What the hook writes.** It does what the plugin does in `.vercel/output`, and leaves Gatsby's redirects, trailing
  slash and path prefix in `.weft/gatsby.json`.
- **The routes.** The domain turns `.weft/gatsby.json` into the routes `getTransformedRoutes` would, after the build.
  This is `vercel_routes.rs`, a port of routing-utils' redirects, rewrites and trailing slash over Weft's own route
  patterns. The routes go first in the build output's.
  - A source routing-utils' path-to-regexp refuses ends the routes there, as `getTransformedRoutes` returns what it
    made before the error. Weft warns about it.
  - The error routes follow Vercel's: the first one that matches decides.
- **The filesystem.** It now finds a function at a path or at the path's `index.html`, as Vercel's does, so
  `/about/` finds `about/index.html.func`. Every header a route sets has what its source captured filled in, as
  Vercel fills it. A trailing slash's `Location: /$1/` was sent unfilled before.

## Where Weft differs

- **Gatsby Functions.** Each one runs the code Gatsby compiled for it in `.cache/functions`, not an esbuild bundle of
  its source. Weft runs no bundler of its own.
- **Engines and datastore.** Pages run Gatsby's engines in place in the build, which the server keeps whole, rather than
  copies in each function. Each process copies the datastore into a folder of its own under the app's `/tmp` and keeps
  one GraphQL engine for its life, where Vercel makes one per request.
- **gatsby-node is not put back** after the build. The build's folder is the deployment's own, never committed.
- **Which range is read.** Weft reads `dependencies` before `devDependencies`. Vercel reads whichever its regular
  expression finds first in the file.
- **Sources with `{}` groups.** A redirect whose source uses path-to-regexp's `{}` groups is refused by Weft's route
  patterns and warned about.

## Not yet

- **DSG caching.** A DSG page's function writes the same `prerender-config.json`, but Weft's router did not keep
  prerendered function output then: such a page rendered on every request, and the deploy's warnings said so. Decision
  0148 keeps it, for 600 seconds, with its page data in the same group.
- **Build cache.** Vercel keeps Gatsby's `.cache` and `public` between builds. Weft's build cache does not keep them
  yet.
