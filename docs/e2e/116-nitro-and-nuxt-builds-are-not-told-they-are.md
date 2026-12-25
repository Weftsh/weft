# 116. Nitro and Nuxt builds are not told they are on Vercel

Decision 0138, its second form. acme/vnuxtimg is Nuxt 3.17.7 with `@nuxt/image` 1.11.0 in its `modules` and no
provider named, a `pages/index.vue` with `<NuxtImg src="/dot.png" width="40">` and a 64×64 `public/dot.png`. acme/vnitro
is flow 114's, its `build` script first writing what the build sees into `public/seen.txt`.

```sh
$W deploy vnuxtimg && ready vnuxtimg              # runs: Nuxt's server, `node .output/server/index.mjs`
r vnuxtimg.weft.localhost / | grep -o '<img[^>]*>'
    # ... srcset="/_ipx/w_40/dot.png 1x, /_ipx/w_80/dot.png 2x" src="/_ipx/w_40/dot.png"
r vnuxtimg.weft.localhost /_ipx/w_40/dot.png      # 200 image/png, 40 x 40
r vnuxtimg.weft.localhost /_ipx/w_80/dot.png      # 200 image/png, 64 x 64 (ipx does not enlarge)
$W deploy vnitro && ready vnitro && r vnitro.weft.localhost /seen.txt
    # VERCEL=unset VERCEL_ENV=unset VERCEL_TARGET_ENV=production CI=1 acme/vnitro@main
jq -r .preset <vnitro's build>/.output/nitro.json # node-server
r vnitro.weft.localhost /api/hello                # Hello from a Vercel function beside Nitro on Node, stranger (pid 8)
echo -n 1 | $W env set vnitro VERCEL && ready vnitro   # runs: a build output's routes, files and functions
r vnitro.weft.localhost /seen.txt                 # VERCEL=1 VERCEL_ENV=unset ...: the project's own wins
$W env unset vnitro VERCEL && ready vnitro        # runs: Nitro's server again, its function answering
$W deploy venv && ready venv && r venv.weft.localhost /env.txt
    # VERCEL=1 CI=1 VERCEL_ENV=production VERCEL_TARGET_ENV=production github acme/venv@main <sha>
$W deploy venv --branch feature/login && cat <its build>/public/env.txt   # ... VERCEL_ENV=preview VERCEL_TARGET_ENV=preview ...
$W deploy vnitrovc && r vnitrovc.weft.localhost / # Hello from Nitro, built for Vercel, on Node v26.14.0
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written. On the build before the
fix, with flow 115's `NITRO_PRESET=node-server`, vnuxtimg's image asked for `/_vercel/image?url=%2Fdot.png&w=320&q=100`,
which its Node server answered 404: `@nuxt/image` takes Vercel's provider when `std-env` sees `VERCEL` or `VERCEL_ENV`.

## Last run

- Date: 2026-12-08
- Flow: Nitro and Nuxt builds are not told they are on Vercel (decision 0138): acme/vnuxtimg, Nuxt 3.17.7 with `@nuxt/image` 1.11.0's default provider, its `<NuxtImg>` asking for `/_ipx/w_40/dot.png`, answered 40×40 by its own server; acme/vnitro's build writing what it saw, `VERCEL` and `VERCEL_ENV` unset and `VERCEL_TARGET_ENV=production CI=1` with the `VERCEL_GIT_*` ones, Nitro's preset `node-server` and its `api/` function answering; the project's own `VERCEL=1` building Vercel's output, served as one, until it is unset; acme/venv's `VERCEL_TARGET_ENV`, `production` and `preview`; acme/vnitrovc still Vercel's output
- Result: Pass, after a fix (`@nuxt/image` asked for `/_vercel/image`, a 404, once builds saw `VERCEL=1`)
