# 0143: A Hydrogen 2 storefront is served as Vercel's Remix builder serves it

Date: 2026-12-08. Status: accepted.

## Question

The conformance corpus (decision 0131) holds two Hydrogen 2 storefronts, Shopify's Remix storefronts, and neither
deployed: Weft took them for Remix apps and ran `remix-serve`, which cannot load what their build leaves. A Hydrogen 2
build leaves an Oxygen worker, a module whose default export is `{ fetch(request, env, context) }` as Shopify's own
hosting runs it, and the client's files beside it. How does Weft serve one?

## What Vercel does

Vercel's `hydrogen` preset is Hydrogen 1's (a `hydrogen.config.js`). A Hydrogen 2 storefront is found as Remix, and
Vercel's Remix builder (`@vercel/remix-builder` 38.0.0, read from npm and never run) sees it by
`@shopify/remix-oxygen` among its dependencies (`isHydrogen2` in `src/build-legacy.ts`). It then rewrites the server
entry (`patchHydrogenServer` in `src/hydrogen.ts`): the worker's `fetch` loses its `env` argument, and an `env` of the
same names read from `process.env` takes its place, with `SESSION_SECRET` set to `"foobar"` and `PUBLIC_STORE_DOMAIN` to
`"mock.shop"` (Shopify's demo store) when they are not set, each said in the log as `Warning: "SESSION_SECRET" env var
not set - using default value "foobar"`; and every `caches.open(...)` becomes `undefined`, a storefront with no cache.
The server build is deployed as an edge function, and the client's files as static files.

## Decision

- A repository with `@shopify/remix-oxygen` among its dependencies is a Hydrogen storefront (`hydrogen`), found before
  Remix. It builds with its `build` script, or `shopify hydrogen build`, as every preset does.
- Its worker is `dist/worker/index.js`, where Shopify's classic compiler puts it, or `dist/server/index.js` beside a
  `vite.config`, where Hydrogen's Vite build does. It runs through the host Weft serves Vercel's servers with
  (decision 0133), told `--oxygen`, and the files in `dist/client` are served before it, as Vercel serves them.
- With `--oxygen` the host gives the worker's `fetch` the app's variables as `env`, with Vercel's two defaults for
  those left unset and Vercel's words in the log, and a `caches.open` that answers `undefined`, so the storefront runs
  with no cache, as on Vercel. Its `context.waitUntil` is the host's, as for any `fetch` it serves.

To Vercel it is a Remix app, so it keeps Remix's rules: `api/` is left to it (Remix's preset keeps it from functions,
decision 0135), and its build sees Vercel's variables under no prefix (decision 0140). Vercel's own `hydrogen`, which
copies them under `PUBLIC_`, is Hydrogen 1's preset, found by its `hydrogen.config.js` or `@shopify/hydrogen` in a list
where Remix comes first: a Hydrogen 2 storefront, which has `@remix-run/dev` too, is found as Remix before it.

The worker runs on Node, where Vercel runs it on its edge runtime: an edge function runs under Node until workerd does
(decision 0027), and so does this one.

## Consequences

A storefront that sets neither variable runs against Shopify's demo store with its sessions signed by a key everyone
knows, as on Vercel; the log says so at every start. A storefront meant for its own customers sets both, with `weft
env set`, and the defaults never apply. A worker that reads its cache some other way than `caches.open` finds no
`caches` beyond `open`, as on Vercel, where nothing else is rewritten either.
