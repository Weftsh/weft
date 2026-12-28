# 138. Functions in `api/` on Bun

A site's functions in `api/` that ask for Bun (`bunVersion` in vercel.json, or `engines.bun` in package.json) run on
Bun, fetched beside the package manager, in Weft's function host started by `bun` (decision 0159). The Bun is the newest
on the npm registry (`@oven/bun-linux-x64`), through this sandbox's proxy as a server reaches it.

```sh
# acme/vbunfn: index.html, vercel.json { "bunVersion": "1.x" }, api/hello.ts and api/users/[id].ts (TypeScript, reading
#   Bun.version), api/echo.ts (answers the JSON body it was sent), api/_lib/greet.ts; no package.json
# acme/vbunfnpkg: package.json { "engines": { "bun": "1.x" } }, api/who.js
# acme/vbunsite: index.html and vercel.json { "bunVersion": "1.x" }, nothing else
source tools/e2e/env.sh
$W projects create vbunfn --repo acme/vbunfn && $W deploy vbunfn && $W deployments list vbunfn
r vbunfn.weft.localhost '/api/hello?name=Ada' && r vbunfn.weft.localhost /api/users/7 && r vbunfn.weft.localhost /
r vbunfn.weft.localhost /api/hello.ts && r vbunfn.weft.localhost /api/_lib/greet.ts
curl -s --noproxy '*' -H "Host: $(host vbunfn.weft.localhost)" -H 'content-type: application/json' -d '{"items":2}' \
  http://127.0.0.1:8080/api/echo                 # and a body cut short: 400
$W projects create vbunfnpkg --repo acme/vbunfnpkg && $W deploy vbunfnpkg && r vbunfnpkg.weft.localhost /api/who
$W projects create vbunsite --repo acme/vbunsite && $W deploy vbunsite && $W deployments list vbunsite
ps -eo user,args | grep function-host
```

Last run 9 December 2026. vbunfn said "runs on Node 26.14.0 with npm and Bun 1.4.5" and ran the functions
api/users/[id], api/echo and api/hello, with no warning. `/api/hello?name=Ada` answered "Hello, Ada, from Bun 1.4.5",
`/api/users/7` `{"id":"7","bun":"1.4.5","pid":7,"runtime":"node"}` (Bun names itself `node` in `process.release`),
`/` the site's `<h1>Functions on Bun</h1>`, `/api/hello.ts` the function ("Hello, stranger, from Bun 1.4.5"), not its
source, and `/api/_lib/greet.ts` "Not found.". `/api/echo` answered `{"got":{"items":2},"on":"Bun 1.4.5"}`, and 400 for
a body cut short. vbunfnpkg's `/api/who` answered `{"bun":"1.4.5","node":"26.3.0"}`, with Bun 1.4.5 in its running line.
vbunsite served `<h1>Only files</h1>` with the warning "Weft runs a server made for Vercel, Nitro's, or the functions in
api/ on Bun; this app serves its files". `ps` showed `nobody bun .weft/function-host.mjs` for both function deploys.

## Last run

- Date: 2026-12-09
- Flow: Functions in `api/` on Bun (decision 0159): acme/vbunfn, a site whose TypeScript functions in `api/` use `Bun.version` and whose vercel.json says `bunVersion`, with no `package.json`, runs them in `bun .weft/function-host.mjs` as nobody, with Bun fetched beside npm, a function's source never served and a JSON body parsed; acme/vbunfnpkg asks with `engines.bun`; acme/vbunsite, files with `bunVersion`, says nothing of it runs on Bun
- Result: Pass
