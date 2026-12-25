# 43. platform.json

A repository of its own in the stand-in's git, `acme/conf`: `server.js` answering with the path it was asked for,
`worker.js` logging every 20 s, and a `vercel.json` with a build command that would say it ran. Its `platform.json`:

```json
{
  "$schema": "https://weft.sh/schema/platform.json",
  "processes": { "web": "node server.js", "worker": "node worker.js",
                 "release": "node -e \"console.log('release: migrations ran')\"" },
  "rewrites": [{ "source": "/old-api/:path*", "destination": "/api/:path*" }],
  "headers": [{ "source": "/(.*)", "headers": [{ "key": "x-weft-config", "value": "platform.json" }] }],
  "crons": [{ "path": "/api/tick", "schedule": "* * * * *" }],
  "build": { "env": { "SITE_NAME": "Conf", "API_TOKEN": "not-a-real-one" } }
}
```

```sh
$W projects create conf --repo acme/conf && $W deploy conf && ready conf
$W deployments list conf
r conf.weft.localhost /hello -i; r conf.weft.localhost /old-api/users
$W logs conf
```

It was ready within seconds. The deployment carried two warnings: ``platform.json: build.env.API_TOKEN: is committed
in plain text, and its name says it is a secret: set it with `weft env set` instead ...``, and ``vercel.json: (whole
file): present, but platform.json takes precedence, so it is not used``. `/hello` answered 200 with `x-weft-config:
platform.json`, and `/old-api/users` reached the app as `/api/users`. The logs showed `release: migrations ran` in the
build before the app took traffic, `worker: started` and `worker: still working` every 20 s, and `GET /api/tick
answered 200` at the top of each minute. `vercel.json was used` appeared nowhere.

Then a commit that misspelt `destination` as `destinaton`: the deploy failed, saying ``platform.json:
`rewrites[0].destinaton` is not a key Weft knows``, and production went on answering. The first run of this said
`` `rewrites[0].destination` is required `` instead, which is true but points away from the typo. The checker now
looks at the keys an object has before the keys it lacks. With the typo fixed, the next deploy was ready and
`/old-api/orders` reached `/api/orders`. In the checkout, with `"devCommand": "node server.js"` added, `weft link`
found the project from its `origin`, and `weft dev` said `conf runs at http://conf.localhost ...: node server.js`
and answered there. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: platform.json: a Node app whose `platform.json` names its web process, a worker, a release command, a rewrite, a header, a cron and two build variables, with a `vercel.json` beside it: deployed, served with the header and the rewrite, the release run before traffic, the worker and the cron running, the `vercel.json` named as not used and never run, the secret-looking variable named in a warning; a misspelt key stops the next deploy, naming that key, and production goes on serving; fixed, it deploys; `weft dev` in the checkout runs its `devCommand`
- Result: Pass (decision 0061), after a fix: a misspelt required key was reported as the missing one, not as the misspelling
