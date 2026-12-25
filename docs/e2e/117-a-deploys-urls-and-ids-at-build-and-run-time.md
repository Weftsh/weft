# 117. A deploy's URLs and ids at build and run time

Decision 0139, on the stack restarted on this build (`tools/e2e/down.sh`, `tools/e2e/up.sh`). acme/venv is flow 116's
static project, its build now also writing `public/urls.txt` and its vercel.json given an `ignoreCommand` that prints
`previous=${VERCEL_GIT_PREVIOUS_SHA:-unset} head=$(git rev-parse HEAD)` and exits 1. acme/vnextapi is flow 115's Next.js
15.5.4 app, its layout given `metadata.openGraph.images = "/og.png"` and a new page, `app/env/page.js`, rendered on
request (`dynamic = "force-dynamic"`), that shows the variables it runs with. acme/vbox is new: a Dockerfile `FROM
node:22-alpine` and a `server.js` that answers with the same variables.

```sh
$W deploy venv && ready venv && r venv.weft.localhost /urls.txt
    # url=main--venv.preview.weft.localhost branch=main--venv.preview.weft.localhost production=venv.weft.localhost
    # project=prj_hf7hyeqtv0k8bjyv deployment=rev_0vftw87mnj4v7kjm previous=unset
# commit, push to the bare repository, and deliver the push signed with the stack's webhook secret
$W logs venv | grep previous=     # previous=ee3918fa... head=c6a98dc2...: the commit main last went live with
$W domains add venv www.venv-shop.example && $W domains add venv venv.example
$W deploy venv && ready venv && r venv.weft.localhost /urls.txt    # ... production=venv.example ...
$W deploy vnextapi && ready vnextapi
r vnextapi.weft.localhost /    | grep -o '<meta property="og:image"[^>]*>'   # content="https://vnextapi.weft.localhost/og.png"
r vnextapi.weft.localhost /env | grep -o '<pre>[^<]*</pre>'
    # VERCEL=1 CI=unset VERCEL_ENV=production url=main--vnextapi.preview.weft.localhost
    # production=vnextapi.weft.localhost deployment=rev_2x3kdntpnnzr1p9z sha=9b020c7 previous=unset region=unset
$W env set vnextapi VERCEL_PROJECT_PRODUCTION_URL mine.example    # deploys again
r vnextapi.weft.localhost /    # og:image https://mine.example/og.png; /env says production=mine.example
$W run vnextapi 'echo "VERCEL=$VERCEL CI=${CI:-unset} env=$VERCEL_ENV url=$VERCEL_URL production=$VERCEL_PROJECT_PRODUCTION_URL ref=$VERCEL_GIT_COMMIT_REF"'
    # VERCEL=1 CI=unset env=production url=main--vnextapi.preview.weft.localhost production=[redacted] ref=main
$W deploy vnuxtimg && ready vnuxtimg && r vnuxtimg.weft.localhost /_ipx/w_40/dot.png   # 200 image/png
jq '{VERCEL, VERCEL_ENV}' <data>/builds/<vnuxtimg>/<revision>.vercel.json             # "1", "production"
$W projects create vbox --repo acme/vbox && $W env set vbox GREETING hello-box --no-redeploy
$W deploy vbox && ready vbox && r vbox.weft.localhost /
    # VERCEL=unset VERCEL_ENV=unset VERCEL_URL=unset GREETING=hello-box
```

Last run 8 December 2026: every answer above as written. The deploy asked for by hand ran no `ignoreCommand`, as
decision 0068 says; the push did. In `weft run`'s log only `production=` was hidden, the one value the project had set
itself. vbox's first deploy failed with "/tmp/weft-e2e/data-a is closed to the app's user (65534)": the stack's agent
runs as root, and `tools/e2e/up.sh` made its data folder 0700 under its own `umask 077`, which an image's app cannot
pass through; `chmod 0711` on that folder (search, no listing) let the next deploy start, and `up.sh` now makes it so.

## Last run

- Date: 2026-12-08
- Flow: A deploy's URLs and ids at build and run time (decision 0139): acme/venv's build writing `VERCEL_URL` and `VERCEL_BRANCH_URL` as `main--venv.preview.weft.localhost`, `VERCEL_PROJECT_PRODUCTION_URL` as its platform name and then `venv.example`, the shorter of two custom domains, and its project and revision ids, with no previous commit; a signed push's `ignoreCommand` told `VERCEL_GIT_PREVIOUS_SHA`, the commit main last went live with; acme/vnextapi (Next.js 15.5.4) naming `https://vnextapi.weft.localhost/og.png` in a prerendered page and a page rendered on request, which shows `VERCEL=1`, no `CI`, `VERCEL_ENV=production` and its URLs, ids and commit, and the project's own `VERCEL_PROJECT_PRODUCTION_URL` winning at both; `weft run` seeing them, its log hiding only the value the project set; Nuxt with `@nuxt/image` given `VERCEL` at run time, its image still served; acme/vbox, from a Dockerfile, told none of them
- Result: Pass (decision 0139)
