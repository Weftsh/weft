# 111. A Nitro server

Vercel's `nitro-bun` example answered 404 at the root in the conformance corpus: Weft had no Nitro preset, read a plain
project and served nothing. acme/vnitro has `nitropack` 2.14.0, a `build` script of `nitro build`, a `nitro.config.ts`,
`routes/index.ts` and `routes/api/who.ts`, and `public/hello.txt`; no lockfile, so npm installs it. acme/vnitrobun is the
same with a `vercel.json` of `{ "bunVersion": "1.x" }`.

```sh
for n in vnitro vnitrobun; do $W projects create $n --repo acme/$n && $W deploy $n; done
for n in vnitro vnitrobun; do ready $n; done
$W deployments list vnitro      # runs: Nitro's server, `node .output/server/index.mjs`; runs on Node 26.14.0 with npm
$W deployments list vnitrobun   # runs: Nitro's server, `bun .output/server/index.mjs`; runs on Node 26.14.0 with npm and Bun 1.4.5
$W logs vnitrobun | grep nitro  # > nitro build; Building Nitro Server (preset: node-server ...); Nitro Server built
r vnitro.weft.localhost /             # Hello from Nitro on Node v26.14.0
r vnitrobun.weft.localhost /          # Hello from Nitro on Bun 1.4.5
r vnitrobun.weft.localhost /api/who   # {"path":"/api/who","bun":"1.4.5","port":"23626"}
r vnitrobun.weft.localhost /hello.txt # from Nitro's public folder
ps -eo user,args | grep '.output/server'   # nobody node .output/server/index.mjs; nobody bun .output/server/index.mjs
```

Last run 8 December 2026, on the stack restarted on this build, with nitropack from the npm registry: each built in about
12 s, the preview of each answered 401, and flows 109 and 110's apps still answered.

## Last run

- Date: 2026-12-08
- Flow: A Nitro server (decision 0134): acme/vnitro, `nitropack` 2.14.0 and its own `nitro.config.ts`, no deploy config, built by its `nitro build` script and run as Nitro's server on Node; acme/vnitrobun, the same with `bunVersion` `1.x`, run as `bun .output/server/index.mjs` on Bun 1.4.5; each answering its routes, its `public` file and Weft's port through the router, its preview 401
- Result: Pass
