# 109. A server made for Vercel, with no start script

The conformance corpus answered 404 at the root of Vercel's server examples (run 48047012552: `starter/fastify`, `elysia`,
`express-bun`, `hono-bun`): with no `start` script Weft read a plain Node project and had nothing to serve. Weft now
runs the first entry that imports the framework through its server host (decision 0133). acme/vexpress depends on
Express 5 and has `src/index.ts`, which exports its app, with `public/logo.txt` beside it; acme/vhono's `src/index.ts`
exports a Hono app; acme/vlisten's `index.js` calls `app.listen(3000)` and exports nothing; acme/vplain has no
dependencies and a `server.js` that listens on 3000. None has a `start` script, a lockfile or a config file.
acme/vlink is Express with `.weft` committed as a link to `/tmp/weft-symlink-probe/hostdir`, an empty folder.

```sh
for n in vexpress vhono vlisten vplain; do $W projects create $n --repo acme/$n && $W deploy $n; done
for n in vexpress vhono vlisten vplain; do ready $n; done
# runs: a web process, `node .weft/server-host.mjs src/index.ts` (vexpress, vhono), `... index.js` (vlisten), `... server.js` (vplain)
r vexpress.weft.localhost /          # Hello from Express in TypeScript
r vexpress.weft.localhost /logo.txt  # a file from public
r vexpress.weft.localhost /api/who   # {"path":"/api/who","port":"27470","since":true}: the app sees the port Weft gave it
r vhono.weft.localhost /api/weft     # {"hello":"weft"}
r vlisten.weft.localhost /           # Hello from an Express app that listens on 3000
r vplain.weft.localhost /some/path   # Hello from a plain server at /some/path
$W projects create vlink --repo acme/vlink && $W deploy vlink && ready vlink
# failed: built, but could not write the server host: .weft/server-host.mjs: a part of it is a link or a file
ls -A /tmp/weft-symlink-probe/hostdir   # nothing: the host was not written where the link led
```

Last run 8 December 2026, on Node 26 from nodejs.org and Express and Hono from the npm registry, the agent given 8192 MB
(the stack's 4096 MB was full of earlier flows' productions).

## Last run

- Date: 2026-12-08
- Flow: A server made for Vercel, with no start script (decision 0133): acme/vexpress (Express 5, `src/index.ts` exporting its app, `public/logo.txt`), acme/vhono, acme/vlisten (an `index.js` that only calls `listen(3000)`) and acme/vplain (a `server.js` with no dependencies), none with a `start` script, a lockfile or a config file, each run as `node .weft/server-host.mjs <entry>` and answering through the router, on the port Weft gave it; acme/vlink, whose `.weft` is a link out of the build, failed with what was refused and nothing written where it led
- Result: Pass, after a fix
