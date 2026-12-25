# 113. Functions in api/ beside a server made for Vercel

Decision 0136. acme/vexpapi (flow 112) is Express in TypeScript, `src/index.ts` exporting its app with routes `/`,
`/hi` and `/api/express`, now with `api/users/[id].ts` beside `api/hello.js`, and `public/logo.txt`. acme/vbunapi is
Elysia on Bun (`bunVersion` `1.x`), whose `src/index.ts` only calls `.listen(3000)`, with `api/hello.ts` importing
`api/_lib/greet.ts`, `api/users/[id].ts` exporting `GET`, and `public/logo.txt`.

```sh
$W deploy vexpapi && ready vexpapi
$W deployments list vexpapi   # runs: a web process, `node .weft/server-host.mjs src/index.ts`; runs: the function api/users/[id]; runs: the function api/hello
r vexpapi.weft.localhost /hi              # Express at /hi, pid 8
r vexpapi.weft.localhost /api/users/42    # {"id":"42","from":"a TypeScript function","pid":8}: the same process
r vexpapi.weft.localhost /api/users/42.ts # the same, as Vercel's rewrite of a function's extension reads it
r vexpapi.weft.localhost /api/hello.js    # a function beside a server
r vexpapi.weft.localhost /api/express     # 404 Not found.: on Vercel too, the rest of /api is 404 before the server
r vexpapi.weft.localhost /logo.txt        # a file from public
r vexpapi.weft.localhost /src/index.ts    # 404 from Express: nothing of the checkout is served, nor /package.json or /.weft
$W projects create vbunapi --repo acme/vbunapi && $W deploy vbunapi && ready vbunapi
$W deployments list vbunapi   # runs: a web process, `bun .weft/server-host.mjs src/index.ts`; ... runs on Node 26.14.0 with npm and Bun 1.4.5
r vbunapi.weft.localhost /hi                   # Elysia at /hi, pid 8
r vbunapi.weft.localhost '/api/hello?name=Ada' # Hello, Ada, from Bun 1.4.5
r vbunapi.weft.localhost /api/users/7          # {"id":"7","pid":8,"bun":"1.4.5"}
r vbunapi.weft.localhost /api/_lib/greet.ts    # 404 Not found.
r vbunapi.weft.localhost /hi -H 'x-weft-function: api/hello'   # Elysia at /hi, pid 8: a visitor's header is dropped
r main--vbunapi.preview.weft.localhost /api/hello              # 401
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written. The first deploy of
acme/vbunapi answered every function with Elysia's `NOT_FOUND`: Elysia calls `server.reload` with its own `fetch` once its
modules are in, which replaced the host's. The host now treats what `reload` is given as it treats `Bun.serve`'s options,
and a route of the server's own that a function's path could reach (a `/api/*` or a `/*`); seven shapes (`Bun.serve`
with routes and a reload, with and without a `/api/*` route; routes alone with a `/*`; a plain `Bun.serve`; a `fetch`
export; a `node:http` server; a Node handler) then answered each function on Bun 1.4.4 by hand, and the agent built on it answered as above.

## Last run

- Date: 2026-12-08
- Flow: Functions in `api/` beside a server made for Vercel (decision 0136): acme/vexpapi, Express in TypeScript on Node, and acme/vbunapi, Elysia on Bun 1.4.5 (which reloads its `Bun.serve` with its own `fetch`), each function answering its path from the server's own process (one pid), the server every other path, its own `/api` route 404 as on Vercel, `public/` served and no source; a visitor's `x-weft-function` header dropped; the preview 401
- Result: Pass, after a fix (Elysia's reload took the functions' requests)
