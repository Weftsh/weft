# 121. A Hydrogen 2 storefront runs its Oxygen worker as on Vercel

A repository in Hydrogen 2's shape (`@shopify/remix-oxygen` among its dependencies, from a folder in the repository, as
the e2e stack has no registry): its build writes `dist/client/build/entry.js` and an Oxygen worker,
`dist/worker/index.js`, whose `fetch(request, env, context)` opens a cache with `caches.open`, calls
`context.waitUntil` and answers with `env.PUBLIC_STORE_DOMAIN`, `env.VERCEL_ENV` and whether it got a cache.

```sh
$W projects create hydro --repo acme/hydro && $W deploy hydro
ready hydro      # runs: Hydrogen's server, `node .weft/server-host.mjs dist/worker/index.js --oxygen`
r hydro.weft.localhost /products          # Storefront of mock.shop at /products in production, with no cache
r hydro.weft.localhost /build/entry.js    # client code
$W logs hydro | grep Warning              # Warning: "SESSION_SECRET" env var not set - using default value "foobar"
                                          # Warning: "PUBLIC_STORE_DOMAIN" env var not set - using default value "mock.shop"
$W env set hydro PUBLIC_STORE_DOMAIN shop.example.com      # deploys it again
r hydro.weft.localhost /                  # Storefront of shop.example.com at / in production, with no cache
$W logs hydro | grep Warning              # the new revision warns of SESSION_SECRET alone
```

Last run 8 December 2026: every answer above as written, the worker under the agent's runc, on the Node the agent
chose. Before the host gave `env` Vercel's defaults, the first run answered "Storefront of undefined", where Vercel's
builder gives `mock.shop`, and Hydrogen's template throws with no `SESSION_SECRET`.

## Last run

- Date: 2026-12-08
- Flow: A Hydrogen 2 storefront runs its Oxygen worker as on Vercel (decision 0143): acme/hydro, `@shopify/remix-oxygen` among its dependencies, served by its worker with no cache and Shopify's demo store, warning of both defaults; `PUBLIC_STORE_DOMAIN` set, it answers with that store and warns of `SESSION_SECRET` alone
- Result: Pass
