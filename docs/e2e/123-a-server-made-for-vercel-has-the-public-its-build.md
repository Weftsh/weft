# 123. A server made for Vercel has the `public` its build writes served before it

acme/vpubbuilt depends on Express 5 (fetched from the registry) and has an `index.js` exporting an app that answers
`/hi`, and a `build` script, `node build.js`, which writes `public/logo.txt`; the checkout has no `public` folder.

```sh
$W projects create vpubbuilt --repo acme/vpubbuilt && $W deploy vpubbuilt && ready vpubbuilt
                                   # runs: a web process, `node .weft/server-host.mjs index.js`
r vpubbuilt.weft.localhost /logo.txt   # 200 text/plain: a file the build wrote
r vpubbuilt.weft.localhost /hi         # Hello from Express at /hi
$W deploy vhono && ready vhono         # src/index.ts exports a Hono app; no public folder at all
r vhono.weft.localhost /               # 200: Hello from Hono
r vhono.weft.localhost /api/world      # {"hello":"world"}
r vexpress.weft.localhost /logo.txt    # a file from public: committed, as before
```

Last run 8 December 2026: every answer above as written, each app under the agent's runc.

## Last run

- Date: 2026-12-08
- Flow: A server made for Vercel has the `public` its build writes served before it (decision 0133): acme/vpubbuilt, Express 5 from the registry, `index.js` exporting its app and no `public` in the checkout, its build writing `public/logo.txt`; the router served the file and the app answered `/hi`; acme/vhono, with no `public` at all, deployed again and answered `/` and `/api/world` through its app; acme/vexpress's committed `public/logo.txt` still served
- Result: Pass
