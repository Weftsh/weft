# 122. A deploy file's `env` is the running app's, and its `build.env` the build's

A Node server (`npm run start`) whose `vercel.json` is
`{ "env": { "GREETING": "hello from vercel.json", "STAGE": "from-config" }, "build": { "env": { "BUILD_ONLY": "seen-at-build" } } }`,
its build writing `public/build.txt` with what it saw of `GREETING` and `BUILD_ONLY`, and its server answering with
`GREETING`, `STAGE`, `BUILD_ONLY` and `VERCEL_ENV`.

```sh
$W projects create envsplit --repo acme/envsplit && $W deploy envsplit && ready envsplit
r envsplit.weft.localhost /hi     # GREETING=hello from vercel.json STAGE=from-config BUILD_ONLY=(unset) VERCEL_ENV=production
cat /tmp/weft-e2e/data-a/builds/<project>/<revision>/public/build.txt   # build saw GREETING=(unset) BUILD_ONLY=seen-at-build
$W env set envsplit GREETING hello-from-the-project   # deploys it again
r envsplit.weft.localhost /hi     # GREETING=hello-from-the-project STAGE=from-config BUILD_ONLY=(unset) VERCEL_ENV=production
$W run envsplit 'echo "GREETING=$GREETING STAGE=$STAGE BUILD_ONLY=${BUILD_ONLY:-(unset)}"'
                                  # GREETING=[redacted] STAGE=from-config BUILD_ONLY=(unset): the project's value, redacted
# in a checkout of it whose vercel.json adds "devCommand": "node server.js", with origin git@github.com:acme/envsplit.git:
$W link && $W dev                 # envsplit runs at http://envsplit.localhost, with its 1 preview variables: node server.js
curl -H 'Host: envsplit.localhost' http://127.0.0.1/dev
                                  # GREETING=hello-from-the-project STAGE=from-config BUILD_ONLY=(unset) VERCEL_ENV=(unset)
```

Last run 8 December 2026: every answer above as written, the app and the one-off command under the agent's runc.

## Last run

- Date: 2026-12-08
- Flow: A deploy file's `env` is the running app's and its `build.env` the build's (decision 0144): acme/envsplit, a Node server whose `vercel.json` names `GREETING` and `STAGE` in `env` and `BUILD_ONLY` in `build.env`, its build writing what it saw; the app saw `env` and not `build.env`, the build `build.env` and not `env`; `weft env set` of `GREETING` deployed again and the project's value won, `STAGE` kept; `weft run` and `weft dev` in a linked checkout saw the same
- Result: Pass
