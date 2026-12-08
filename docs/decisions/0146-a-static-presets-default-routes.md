# 0146: A static site's preset routes it as Vercel's does

Date: 2026-12-08. Status: accepted.

## Question

With decision 0145, a static site is found, built and served from its framework's folder, as on Vercel. On Vercel,
though, many of those presets also route. A Create React App, Angular or Vue single-page app answers a deep link
such as `/settings/profile` with its `index.html`, with no `vercel.json`. Weft answered 404. Their hashed files also
carry long cache headers there. How does Weft route them?

## What Vercel does

- **The routes.** Each preset in `@vercel/frameworks` 3.35.1 may carry `defaultRoutes`, routes in the Build Output
  API's form.
- **When they apply.** `@vercel/static-build` 34.0.0 adds them (`getFrameworkRoutes`) only where the build left no
  `.vercel/output` and no routes of its own. Both packages were read from npm and never run.
- **How they merge with the project's routes.** `mergeRoutes` in `@vercel/routing-utils` does this (read in the
  `vercel` CLI 50.44.0). It works phase by phase: before the filesystem, then the filesystem, and so on. In each phase
  it puts the builder's `continue` routes first, then the project's own, then the rest of the builder's.
- **Phases in practice.** A preset's header routes come before anything of the project's. Its routes after
  `{ "handle": "filesystem" }` come after the project's rewrites, which are in that phase.
- **Matching.** `normalizeRoutes` anchors every `src` with `^` and `$`.

Three kinds of route occur in these presets:

- Headers for some paths, before the filesystem: long-lived caching of hashed files, and none for a service worker.
- After the filesystem, a fallback: every other path is a single-page app's `/index.html`. Preact, Dojo, Ember, Vue,
  Ionic Angular, Angular, Polymer, Svelte, Ionic React, Create React App, UmiJS, Stencil and Sanity have one.
- After the filesystem, a 404 with the build's `404.html`. Gatsby, Docusaurus 2 and Saber send every path there.
  Create React App and Ionic React send only `/static/`, so a missing script is not answered with the page.

## Decision

- The frameworks adapter carries each preset's `defaultRoutes` as Vercel writes them (`routes.rs`), Astro's included.
  The deploy spec keeps them as the build's `default_routes`. They are kept only where the deploy serves files: a
  Procfile's or a framework's server answers every path itself. Vercel applies them whatever folder the deploy file
  names, and so does Weft.
- The route table applies them where Vercel's merge puts them:
  - The preset's headers come first, and the deploy's own headers follow. The router sets each in turn, so a header
    of the same name in `vercel.json` replaces the preset's.
  - Redirects, files, the functions in `api/` (files to Vercel's filesystem) and the deploy's rewrites come before
    anything else of the preset's.
  - A path none of them took is left not found if the preset says so (Create React App's `/static/`). The router
    answers it with the build's `404.html`, as it already does for a miss. Otherwise the path is rewritten to the
    preset's fallback page, with the fallback's own headers.
- A route that sends every path to `404.html` is what Weft's router already does for a miss, so it needs nothing.
  Create React App's `/sockjs-node/(.*)` route sends a path to itself, for its development server, and changes
  nothing in a build: it is left out.
- Where the build leaves `.vercel/output`, its routes decide (decision 0023) and the preset's are not read, as on
  Vercel. A router from before ignores `default_routes` and serves the site as it did.

## Not yet

- Vercel builds Gatsby 4 and later with a plugin of its own (`@vercel/gatsby-plugin-vercel-builder`, injected by
  `@vercel/static-build`). That plugin writes `.vercel/output` with Gatsby's redirects and its server-rendered,
  deferred and API functions. Weft serves Gatsby's files with Gatsby's default routes. Its functions are the next
  change.
- Gatsby's older `gatsby-plugin-now` left its routes in `public/__now_routes_g4t5bY.json`, which Vercel reads in
  place of the defaults. Weft does not read that file.
- Vercel's `nuxtjs` preset falls back to `/200.html`. Weft runs Nuxt as its Node server (decision 0138), so that
  fallback never applies.
