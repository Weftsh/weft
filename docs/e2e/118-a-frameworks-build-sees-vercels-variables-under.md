# 118. A framework's build sees Vercel's variables under its prefix

Decision 0140, on flow 117's stack with only its agent stopped and started again on this build, as `tools/e2e/up.sh`
starts it. acme/vnextapi is flow 117's Next.js app, still with the project's
own `VERCEL_PROJECT_PRODUCTION_URL=mine.example`, given `app/prefixed/shown.js`, a client component (`"use client"`)
that shows `ran=` (`server`, then `browser` once it runs there) and `NEXT_PUBLIC_VERCEL_URL`, `NEXT_PUBLIC_VERCEL_ENV`,
`NEXT_PUBLIC_VERCEL_PROJECT_PRODUCTION_URL` and `NEXT_PUBLIC_VERCEL_GIT_COMMIT_REF`, and `app/prefixed/page.js`, which
renders it.

```sh
$W env set vnextapi NEXT_PUBLIC_VERCEL_ENV mine --no-redeploy
$W deploy vnextapi --branch main && ready vnextapi
r vnextapi.weft.localhost /prefixed | grep -o '<p>.*</p>'    # with React's <!-- --> markers taken out:
    # <p>ran=server url=main--vnextapi.preview.weft.localhost env=mine production=mine.example ref=main</p>
r vnextapi.weft.localhost /_next/static/chunks/app/prefixed/page-<hash>.js | grep -o '"main--vnextapi[^"]*"'
    # "main--vnextapi.preview.weft.localhost": inlined in the code the browser runs
tr '\0' '\n' < /proc/<next-server>/environ | grep -E '^(NEXT_PUBLIC_[A-Z_]*|VERCEL_URL|TURBO_CI_VENDOR_ENV_KEY)=' | cut -d= -f1
    # NEXT_PUBLIC_VERCEL_ENV VERCEL_URL: the project's own and decision 0139's, no copy
$W deploy vnuxtimg --branch main && ready vnuxtimg && r vnuxtimg.weft.localhost /_ipx/w_40/dot.png   # 200 image/png
```

Last run 8 December 2026: every answer above as written. `env=mine` is the project's own `NEXT_PUBLIC_VERCEL_ENV`,
which the copy did not replace, and `production=mine.example` is the copy of the project's own
`VERCEL_PROJECT_PRODUCTION_URL`, as Vercel copies from what the build sees. The Nuxt build, given the `NUXT_ENV_`
copies by the same code the unit tests hold, still built the Node server Weft runs, its images served by ipx.

## Last run

- Date: 2026-12-08
- Flow: A framework's build sees Vercel's variables under its prefix (decision 0140): acme/vnextapi (Next.js 15.5.4) given a client component that shows `NEXT_PUBLIC_VERCEL_URL`, `_ENV`, `_PROJECT_PRODUCTION_URL` and `_GIT_COMMIT_REF`, the page naming the branch's address, the project's own `NEXT_PUBLIC_VERCEL_ENV` kept over the copy and the production URL copied from the project's own value, the address inlined in the page's browser chunk, and the running server holding no copies; Nuxt with `@nuxt/image` built again beside its `NUXT_ENV_` copies, its image still served by ipx
- Result: Pass (decision 0140)
