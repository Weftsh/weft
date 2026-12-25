# 112. Functions in api/

A project made for Vercel keeps its server code in `api/` (decision 0135). Before this, acme/vapi (`index.html` and
`api/hello.js`) deployed as files: `/api/hello` answered 404 and `/api/hello.js` answered the function's source. acme/vapi
now also has `api/users/[id].ts` importing `api/_lib/shout.ts`, `api/cookie.js` (cookies, `res.status`, `res.redirect`),
`api/echo.mjs` (`req.body`), `api/web.mjs` (`GET` and `POST` exports), `api/slow.js` (never answers) and a `vercel.json`
with a rewrite `/u/:id` to `/api/users/:id?from=u` and `maxDuration: 1` for `api/slow.js`. acme/vviteapi is a Vite site
(`vite build`) whose page fetches `api/time.ts`; acme/vexpapi is an Express server made for Vercel (`src/index.ts`) with
`api/hello.js` beside it.

```sh
r vapi.weft.localhost /api/hello.js   # before the deploy, its old build, on the new router: 404 Not found.
$W deploy vapi && ready vapi          # runs: the router, serving the build's files; runs: the function api/users/[id] ...
r vapi.weft.localhost '/api/hello?name=Ada'      # {"hello":"Ada"}
r vapi.weft.localhost /api/hello.js              # {"hello":"world"}: the function, not its source
r vapi.weft.localhost '/api/users/42?tab=x'      # {"id":"42!","from":null,"path":"/api/users/42?tab=x&id=42"}
r vapi.weft.localhost /u/7                       # {"id":"7!","from":"u","path":"/u/7?from=u&id=7"}
r vapi.weft.localhost /api/cookie -H 'Cookie: name=ada%20l'   # 201 cookie name=ada l
r vapi.weft.localhost '/api/cookie?go=1'         # 307 to /api/hello
r vapi.weft.localhost /api/echo -X POST -H 'content-type: application/json' --data '{"items":2}'  # {"got":{"items":2},...}
r vapi.weft.localhost /api/echo -X POST -H 'content-type: application/json' --data '{"items":'    # 400
r vapi.weft.localhost /api/web -X POST           # 202 posted; DELETE: 405
r vapi.weft.localhost /api/slow                  # 504 The function ran past its 1s time limit.
r vapi.weft.localhost /api/_lib/shout.ts         # 404 Not found. (and /api/users/%5Bid%5D.ts is the function, id=[id])
$W deploy vviteapi && ready vviteapi  # runs: the router, serving the files in `dist`; runs: the function api/time
r vviteapi.weft.localhost /api/time   # {"at":"the function in api/time.ts"}; /package.json and /src/main.js: 404
$W deploy vexpapi && ready vexpapi    # warning: api/: (whole folder): not run: ...; runs: a web process, `node .weft/server-host.mjs src/index.ts`
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written, on Node 26.14.0 (the
TypeScript functions by Node's own type stripping), and Chromium opening `http://vviteapi.weft.localhost:8080/` at
desktop and phone widths read "Built by Vite, asked the function in api/time.ts" from the page's own fetch.

## Last run

- Date: 2026-12-08
- Flow: Functions in `api/` (decision 0135): acme/vapi's Node functions at their paths, with and without their extension, a dynamic segment, a rewrite to one, Vercel's helpers, web handlers and a time limit, `/api/_lib` and every function's source answered 404 (the old build's too, on the new router); acme/vviteapi's Vite page fetching its function, in Chromium at desktop and phone widths
- Result: Pass
