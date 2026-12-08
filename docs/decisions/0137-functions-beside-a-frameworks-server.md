# 0137: Functions in `api/` run inside the Node server of Next.js, Nuxt, Nitro, SvelteKit and Astro

Date: 2026-12-08. Status: accepted.

## Question

Vercel runs a project's functions in `api/` (decision 0135) beside Next.js, Nuxt, Nitro, SvelteKit and Astro, none of
which lists `@vercel/node` in `ignoreRuntimes` (`@vercel/frameworks`, read from the npm package, never run). Weft runs
each of them as its own Node server, started by its own command (`npm run start` or `next start`, `node
.output/server/index.mjs`, `node build`, `node ./dist/server/entry.mjs`), and named `api/` in a warning, so every function
answered whatever the framework answers for its path. Decision 0136 runs functions beside a server Weft hosts, but these
servers are not started through Weft's host: Next.js is a script that starts a child process, and Nitro's entry is its
own. How do the functions run beside them, which answers what, and what does a router or agent from before this release
make of such a deploy?

## Decision

- **Routes as Vercel makes them** (`getRouteResult` in `detect-builders.js` of `@vercel/fs-detectors`, and `mergeRoutes`
  in `@vercel/routing-utils`, read the same way). With functions in `api/`, Vercel adds the functions' dynamic paths and
  `{src: "^/api(/.*)?$", status: 404}` to the routes it rewrites with, but only when the framework is not Next.js
  (`!isNextjs`). `mergeRoutes` puts those routes ahead of each builder's own, so beside Nuxt, Nitro, SvelteKit and Astro
  the rest of `/api` is 404 before the framework sees it, and their own routes under `/api` are not reached; beside
  Next.js, a path under `/api` no function takes goes to Next.js, whose own API routes answer it. Weft routes them the same
  way: the deploy's `api_in_server` says `rest_to_app` beside Next.js alone, and the router sends such a path to the app
  where it would answer 404.
- **Loaded into the framework's own process before it starts.** The agent writes, beside 0136's manifest, helpers and
  time limits, `.weft/preload.mjs` and the `beside.mjs` it shares with Weft's server host, and gives the web process
  `NODE_OPTIONS=--import="<build>/.weft/preload.mjs"` and `BUN_OPTIONS=--preload=<build>/.weft/preload.mjs`, before the
  app's own options. Both are inherited through `npm run start`, `sh -c` and Next.js's child process, so the preload runs
  in whichever process listens. It wraps only the `node:http` server that listens on the app's port (given as a number, a
  string or `{port}`, as SvelteKit's adapter-node gives it), or the `Bun.serve` on it, exactly as 0136's host does: a
  request whose `x-weft-function` names a function goes to the functions, every other to the framework. Any other server
  the app opens, and a process that never listens on the port (a build, Next.js's parent), is left alone. The functions
  load on the first request for one, from the folder the process started in, so a framework that changes its working
  folder still finds them, and a framework's start costs nothing more.
- **What Node and Bun accept.** `--import` in `NODE_OPTIONS` needs Node 18.18 or 20.6 and later; for an older Node the agent
  starts the server as it is and logs why the functions do not run. Bun reads `BUN_OPTIONS` but does not take a quoted
  path, so a build whose path holds a space or a quote has the functions on Node only, and the agent says so.
- **One process, as 0136.** The functions share the framework's memory, modules and port; the agent runs, replicates,
  freezes, snapshots, moves and balances one web process.
- **Old routers and agents.** The deploy names these functions in `api_in_server`, which a router from before 0136 does not
  read: it routes every path to the framework, which serves no source. An agent from before this release does not write
  the preload or set `NODE_OPTIONS`, so the framework answers every path alone, as it did, and the next build has them.

## Consequences

- Next.js, Nuxt, Nitro, SvelteKit (adapter-node) and Astro (`@astrojs/node`) projects with functions in `api/` deploy with
  no edits, each function answering its path from the framework's own process
  (`specs/features/api-functions.feature`, e2e flow 114). Next.js 15.5.4, Nitro on Node and on Bun, and SvelteKit were run
  by hand; Astro listens as Next.js and Nitro do and was not.
- Beside Nuxt, Nitro, SvelteKit and Astro, a route of the framework's own under `/api` answers 404 while `api/` has
  functions, as on Vercel. The guide says so.
- The deploy's preload is one more file the framework's process imports; a framework that clears `NODE_OPTIONS` for its
  server would lose the functions, and none of the five does.
