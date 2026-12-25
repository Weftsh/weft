# 110. A server made for Vercel that asks for Bun

Decision 0134. acme/vbun is Elysia with `src/index.ts`, which only calls `.listen(3000)` (Elysia's `listen` is
`Bun.serve`), a `vercel.json` of `{ "bunVersion": "1.x" }`, and no lockfile, so npm installs it. acme/vbunnode is
Express with `engines.node` `22.x` in its `package.json` and the same `vercel.json`.

```sh
$W projects create vbun --repo acme/vbun && $W deploy vbun && ready vbun
$W deployments list vbun
# runs: a web process, `bun .weft/server-host.mjs src/index.ts`
# runs on Node 26.14.0 with npm and Bun 1.4.5
r vbun.weft.localhost /          # Hello from Elysia on Bun 1.4.5
r vbun.weft.localhost /api/who   # {"path":"/api/who","bun":"1.4.5","port":"25123"}: it listens on Weft's port, not 3000
ls /tmp/weft-e2e/data-a/toolchains/bun   # 1.4.5, fetched from the npm registry and kept
ps -eo user,args | grep 'bun .weft'      # nobody bun .weft/server-host.mjs src/index.ts
$W projects create vbunnode --repo acme/vbunnode && $W deploy vbunnode && ready vbunnode
$W deployments list vbunnode
# warning: vercel.json: bunVersion: `engines.node` in package.json names Node, so the app runs on Node, as on Vercel
# runs on Node 22.23.5 with npm
r vbunnode.weft.localhost /      # Hello from Express on Node v22.23.5
```

Last run 8 December 2026, on the stack restarted on this build, with Bun from the npm registry (`@oven/bun-linux-x64`,
checked against its integrity); the four apps of flow 109 still answered as before.

## Last run

- Date: 2026-12-08
- Flow: A server made for Vercel that asks for Bun (decision 0134): acme/vbun, Elysia that only calls `listen`, with `bunVersion` `1.x` and npm, run as `bun .weft/server-host.mjs src/index.ts` on Bun 1.4.5 fetched from the npm registry beside npm, answering on Weft's port as `nobody`; acme/vbunnode, Express with `engines.node` `22.x`, kept on Node 22 with the warning on `bunVersion`
- Result: Pass
