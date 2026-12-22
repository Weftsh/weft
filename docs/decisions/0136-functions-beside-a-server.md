# 0136: Functions in `api/` run beside a server made for Vercel, in its own process

Date: 2026-12-08. Status: accepted.

## Question

A server made for Vercel (an Express or Hono app, decision 0133) may keep some of its routes as functions in `api/`
(decision 0135): `index.js` exports the app, and `api/hello.js` answers `/api/hello`. Vercel runs both, side by side.
Weft ran the server alone and named `api/` in a warning, so every function answered whatever the server answers for its
path, usually 404. How do the functions run beside the server, which of them answers which path, and what does a
router from before this release make of such a deploy?

## Decision

- **Which frameworks, as Vercel says** (`@vercel/frameworks`, read from the npm package, never run). A framework that
  leaves Node's functions to itself lists `@vercel/node` in `ignoreRuntimes`: Remix, React Router, RedwoodJS, Storybook,
  and the Bun and Node presets, for which Weft keeps 0135's warning. Express, Hono, Fastify, Koa, H3, Elysia and NestJS
  list nothing, so their `api/` runs beside them. A plain `server.js` with no framework is Vercel's Node preset, which
  leaves `api/` to it, and so does Weft.
- **Routes as Vercel makes them** (`detect-builders.js` in `@vercel/fs-detectors`, and `mergeRoutes` in
  `@vercel/routing-utils`, read the same way). Vercel builds the functions first, then `public/` as files, then the
  server, whose own routes are a filesystem check and a catch-all, `/(.*)`. Its routes put the functions' dynamic
  paths, and a 404 for anything else under `/api`, in the filesystem phase, ahead of that catch-all. So Weft routes such
  a deploy as it routes 0135's: the deploy's redirects, the files in `public/`, each function at its path, the deploy's
  rewrites, the dynamic paths, 404 for the rest of `/api`, and the server for every other path. Nothing of the checkout
  is served as a file.
- **In the server's own process.** The agent writes the functions' manifest, their helpers and their time limits
  beside Weft's server host (decision 0133), and no function host. The host loads them before the server's entry. The
  router names the function a request is for in `x-weft-function`, which it drops from any visitor's request first. For
  a server on `node:http` (Express, Koa, Fastify), the host wraps the first listening server's
  `emit`, so a request that names a function goes to the functions and every other to the server's own handlers; Node
  and Bun both hand a request to its server through `emit`. For a server on `Bun.serve` (a `fetch` export on Bun, or an
  entry that calls `Bun.serve`, as Elysia's `listen` does), the host wraps its `fetch`, every route of its own a
  function's path could reach (one under `/api`, or one that starts with a parameter or `*`), which Bun answers before
  `fetch`, and what its `reload` is given, as Elysia reloads with its own `fetch` once its modules are in; a request
  that names a function goes to a `node:http` server of the functions' own on a loopback port of the same process. A function is called as 0135 says, held to its
  `maxDuration`, and runs on whatever the server runs on, Bun included. A pattern in vercel.json's `functions` that
  names no function is a warning that the server has no time limit per request.
- **One process, not two.** An app has one web process: the agent runs, replicates, freezes, snapshots, moves and
  balances it as one, and the router sends it requests on one port. A second process for `api/` would double the app's
  memory and need its own port, health check and replicas. In one process, the functions share the server's memory and
  modules, as a request handler would.
- **Kept apart from 0135's functions in what a deploy says.** A router from before this release reads a deploy's `api`
  as a site of files with functions, and would serve the server's checkout as files (its source included, `never_served`
  aside). The deploy names these functions in `api_in_server`, which such a router does not read: it sees the server
  alone, which answers every path, so a rollback serves the server and never its source.

## Consequences

- An Express or Hono server with functions in `api/` deploys with no edits, its functions answer their paths and the
  server every other (`specs/features/api-functions.feature`, e2e flow 113). Under Bun it is checked by hand, as Bun
  servers are (decision 0134): CI's runners have no Bun.
- A deploy built before this release keeps its warning and runs the server alone until it is built again.
- Next.js, Nuxt, Nitro, SvelteKit and Astro servers, which Vercel also runs beside their `api/`, are started with their
  own commands, not through this host: decision 0137 loads the same functions into them before they start.

Changed 21 December 2026: on Bun, an upload that does not arrive whole ends its own request alone. Nothing listened for a
body cut off between `Bun.serve` and the functions' own server, and Bun takes an error nobody listens for as the end of
the process. The hosts' tests hold it on Node, where a stand-in for `Bun.serve` hands on a body the same way, and on
Bun where the machine has one.
