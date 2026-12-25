# 115. Builds see Vercel's variables

Decision 0138. acme/venv is a `vercel.json` whose `buildCommand` writes what the build saw into `public/env.txt`.
acme/vkitauto is SvelteKit 2.27.3 whose only adapter is `@sveltejs/adapter-auto` ^6 (no `adapter-vercel` in its
dependencies), with a root page and `src/routes/blog/[slug]`, rendered on request from its slug and query. acme/vnitrovc
is acme/vnitro without `api/`, its `nitro.config.ts` naming `preset: "vercel"`.

```sh
$W deploy venv && ready venv && r venv.weft.localhost /env.txt
    # VERCEL=1 CI=1 VERCEL_ENV=production github acme/venv@main a8642f5844f2d82d726a7a2be5773d25ef6b2003
echo -n 0 | $W env set venv CI && ready venv && r venv.weft.localhost /env.txt   # ... CI=0 ...: the project's own wins
$W env unset venv CI && ready venv && r venv.weft.localhost /env.txt            # ... CI=1 ... again
git push ... HEAD:refs/heads/feature/login && $W deploy venv --branch feature/login && ready venv
cat /tmp/weft-e2e/data-a/builds/*/<its revision>/public/env.txt   # VERCEL=1 CI=1 VERCEL_ENV=preview github acme/venv@feature/login <sha>
$W projects create vkitauto --repo acme/vkitauto && $W deploy vkitauto && ready vkitauto
    # runs: a build output's routes, files and functions; .vercel/output/functions: index.func, index/__data.json.func, ![-]/catchall.func
r vkitauto.weft.localhost /                      # 200, <h1>SvelteKit on adapter-auto, built for Vercel</h1>
r vkitauto.weft.localhost /__data.json           # 200, {"type":"data","nodes":[null,null]}
r vkitauto.weft.localhost '/blog/hello?page=2'   # 200, <h1>Post hello, page 2, rendered in none</h1>
r vkitauto.weft.localhost /blog/hello/__data.json   # 200, its slug and page
r vkitauto.weft.localhost /nothing               # 404, SvelteKit's own page
$W deploy vnitro && $W deploy vnitrobun && $W deploy vnextapi   # each: runs Nitro's (or Next.js's) own server, as in flow 114
jq -r .preset <vnitro's build>/.output/nitro.json   # node-server, and no .vercel/output
$W projects create vnitrovc --repo acme/vnitrovc && $W deploy vnitrovc && ready vnitrovc
    # runs: a build output's routes, files and functions; .vercel/output/functions: __fallback.func
r vnitrovc.weft.localhost /                      # Hello from Nitro, built for Vercel, on Node v26.14.0
r vnitrovc.weft.localhost /nothing               # 404, Nitro's own JSON
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written, and flow 114's answers
from vnitro, vnitrobun and vnextapi (`/`, `/api/hello`, `/api/users/42`) unchanged. The first run on the build before
the fix answered vkitauto's `/` with 404: the root SvelteKit renders on request is `functions/index.func`, routed to
`dest: "/"`, which Weft read as naming no function. "rendered in none" is right for now: the app is not given
`VERCEL_ENV` at run time (decision 0138's consequences).

## Last run

- Date: 2026-12-08
- Flow: Builds see Vercel's variables (decision 0138): acme/venv's build command writing what it saw, `VERCEL=1 CI=1 VERCEL_ENV=production github acme/venv@main <sha>`, the project's `CI=0` winning until it is unset, and `VERCEL_ENV=preview` on `feature/login`; acme/vkitauto, SvelteKit on `adapter-auto` 6 alone, built as Vercel's output on Node 26.14.0 and served from it, its root and a post rendered on request; acme/vnitro, vnitrobun and vnextapi still their own servers with their `api/` functions, Nitro's preset `node-server`; acme/vnitrovc, Nitro whose config names `vercel`, served from its `__fallback` function
- Result: Pass, after a fix (a root rendered on request answered 404)
