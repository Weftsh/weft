# 114. Functions in api/ beside a framework's own server

Decision 0137. acme/vnextapi is Next.js 15.5.4 (`next build`, started by `npm run start`) with a page at `/`, its own API
route `app/api/own/route.js`, `api/hello.js` importing `api/_lib/greet.js`, and `api/users/[id].js`. acme/vnitro and
acme/vnitrobun (flow 111) gained `api/hello.js` and `api/users/[id].ts` (a web handler exporting `GET`) beside Nitro's own
`/api/who`. acme/vkitapi is SvelteKit with `@sveltejs/adapter-node` (`node build`, which listens with `{port, host}`), its
own `src/routes/api/own/+server.js`, and `api/hello.js`.

```sh
$W projects create vnextapi --repo acme/vnextapi && $W deploy vnextapi && ready vnextapi
$W deployments list vnextapi   # runs: Next.js's server, `npm run start`; runs: the function api/users/[id]; runs: the function api/hello
r vnextapi.weft.localhost /api/own               # {"from":"Next.js","path":"/api/own","pid":21}: Next.js keeps its own API routes
r vnextapi.weft.localhost '/api/hello?name=Ada'  # Hello from a Vercel function beside Next.js, Ada (pid 21): the same process
r vnextapi.weft.localhost /api/hello.js          # the function
r vnextapi.weft.localhost /api/users/42.js       # {"id":"42","pid":21}
r vnextapi.weft.localhost /api/_lib/greet.js     # 404, Next.js's page: never a function, never its source
r vnextapi.weft.localhost /api/own -H 'x-weft-function: api/hello'   # Next.js's own route: a visitor's header is dropped
$W deploy vnitro && ready vnitro && $W deploy vnitrobun && ready vnitrobun
$W deployments list vnitrobun  # runs: Nitro's server, `bun .output/server/index.mjs`; ... runs on Node 26.14.0 with npm and Bun 1.4.5
r vnitro.weft.localhost '/api/hello?name=Ada'    # Hello from a Vercel function beside Nitro on Node, Ada (pid 8)
r vnitrobun.weft.localhost /api/users/7.ts       # {"id":"7","pid":8}, on Bun
r vnitro.weft.localhost /api/who                 # 404 Not found.: Nitro's own /api route, as on Vercel
r vnitro.weft.localhost / -H 'x-weft-function: api/hello'   # Hello from Nitro on Node v26.14.0
$W projects create vkitapi --repo acme/vkitapi && $W deploy vkitapi && ready vkitapi
r vkitapi.weft.localhost '/api/hello?name=Ada'   # Hello from a Vercel function beside SvelteKit, Ada (pid 8)
r vkitapi.weft.localhost /api/own                # 404 Not found.: SvelteKit's own /api route, as on Vercel
r main--vnextapi.preview.weft.localhost /api/hello   # 401
tr '\0' '\n' < /proc/<next-server's pid>/environ | grep -E '^(NODE_OPTIONS|BUN_OPTIONS)='   # --import="<build>/.weft/preload.mjs", --preload=<build>/.weft/preload.mjs
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written, `/` answering each
framework's own page, `/api/hello/` and `/api/users/42` the functions, and `/api/nothing` 404 beside all four. Next.js's
`sh -c next start` and `next-server` both carried the preload in `NODE_OPTIONS`, and the functions answered from the
process that answers Next.js's own route (pid 21 in its container). Astro was not run: it listens as Next.js and Nitro do.

## Last run

- Date: 2026-12-08
- Flow: Functions in `api/` beside a framework's own server (decision 0137): acme/vnextapi, Next.js 15.5.4 started by `npm run start`, whose own `/api/own` still answers; acme/vnitro and acme/vnitrobun, Nitro on Node and on Bun 1.4.5; acme/vkitapi, SvelteKit's adapter-node; each function answering its path from the framework's own process (one pid), with and without its extension, the rest of `/api` 404 beside Nitro and SvelteKit as on Vercel, a visitor's `x-weft-function` header dropped, the preview 401
- Result: Pass
