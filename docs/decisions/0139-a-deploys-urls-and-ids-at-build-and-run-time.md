# 0139: A deploy's URLs and ids at build and run time, and Vercel's variables in the running app

Date: 2026-12-08. Status: accepted.

## Question

Decision 0138 gave every build `VERCEL=1`, `CI=1`, `VERCEL_ENV`, `VERCEL_TARGET_ENV` and the `VERCEL_GIT_*` variables,
and left out the rest of what Vercel gives a deployment: where it is reached (`VERCEL_URL`, `VERCEL_BRANCH_URL`,
`VERCEL_PROJECT_PRODUCTION_URL`), which deployment it is (`VERCEL_PROJECT_ID`, `VERCEL_DEPLOYMENT_ID`), the commit its
branch last deployed (`VERCEL_GIT_PREVIOUS_SHA`, for the Ignored Build Step), and all of them in the running app, where
Vercel gives them too. Apps moved from Vercel read them there: Next.js takes a page's `metadataBase` from them, Auth.js
trusts the host it is reached at when `VERCEL` is set, and an app's own code asks `VERCEL_ENV` whether it is production.
Weft has no address for one deployment alone, as Vercel does, and no regions. What should each be?

## What reads them (read from their npm packages, never run)

- Next.js 15.5 (`dist/lib/metadata/resolvers/resolve-url.js`), for a page with no `metadataBase`: a preview
  (`VERCEL_ENV=preview`) takes `VERCEL_BRANCH_URL`, else `VERCEL_URL`; anything else takes
  `VERCEL_PROJECT_PRODUCTION_URL`; with none of them, `http://localhost:$PORT`, which is what every Open Graph image of a
  Next.js app on Weft named until now. `VERCEL` itself only silences the warning that `metadataBase` is missing. It runs
  when a page is prerendered, in the build, and when one is rendered on request, in the running app.
- Auth.js (`@auth/core` 0.41, `lib/utils/env.js`) trusts the host it is reached at, with no `AUTH_URL` or
  `AUTH_TRUST_HOST`, when `VERCEL` is set, and refuses it in production otherwise; NextAuth 4.24
  (`utils/detect-origin.js`), with no `NEXTAUTH_URL`, takes `X-Forwarded-Host` when `VERCEL` is set and
  `http://localhost:3000` when not. Weft's router replaces any `X-Forwarded-Host` a visitor sends with the
  host it routed the request by (`bins/router/src/proxy.rs`), as Vercel's edge does, so trusting it is as safe as there.
- `turbo-ignore` and the Ignored Build Step scripts Vercel's docs give compare `HEAD` with `VERCEL_GIT_PREVIOUS_SHA` and
  fall back to `HEAD^` without it (decision 0068).

## Decision

- **`VERCEL_URL` and `VERCEL_BRANCH_URL` are the branch's own address**, `<branch>--<project>.<previews domain>`, for a
  production deploy too. On Vercel `VERCEL_URL` names the one deployment; Weft gives no address to a deployment alone,
  and the branch's address serves the branch's newest deploy, which is this one while it is newest. Like Vercel's, it is
  behind the project's preview access (decision 0014), where production's own address is not.
- **`VERCEL_PROJECT_PRODUCTION_URL` is the shortest of the project's custom domains**, as Vercel's documentation of the
  variable says it picks it (Weft breaks a tie by the alphabet), or else the project's name on the platform's domain,
  where Vercel names its `vercel.app` one. It is read when the build is claimed: a domain
  added later reaches the next deploy.
- **`VERCEL_PROJECT_ID` is the project's id and `VERCEL_DEPLOYMENT_ID` the revision's** (`prj_…`, `rev_…`).
- **`VERCEL_GIT_PREVIOUS_SHA` goes to the `ignoreCommand` alone**, as on Vercel: the commit of the branch's newest ready
  deploy before this one that has a commit. A branch with none, or one whose deploys all came from folders, has none.
- **The running app sees every variable its build sees but `CI`**, which Vercel gives builds alone: `VERCEL=1`,
  `VERCEL_ENV`, `VERCEL_TARGET_ENV`, the URLs, the ids and the `VERCEL_GIT_*` variables of the commit it was built from.
  So do its crons' commands and `weft run`, which start in a copy of its build. Nitro and Nuxt apps see `VERCEL` and
  `VERCEL_ENV` too: what 0138 kept from their build was what they build, and the servers they built in e2e flow 116 (a
  Nitro app, and a Nuxt app with `@nuxt/image`) name no Vercel variable anywhere in `.output/server`. The project's own variables win, as in the
  build. An image's app, from a Dockerfile, is not one made for Vercel and sees none, as its build sees none (0138).
  `VERCEL_REGION` is left unset: Weft has no regions, and an app that reads it finds it unset, as under `next start`.
- **They are kept apart from the project's variables**, in `<revision>.vercel.json` beside the build on its server,
  and joined to them only as a process starts. Every log hides each value of the project's own variables (decision
  0008); none of Vercel's is a secret, and hiding them would blank `production`, the branch and the commit out of every
  log line that names them.

## Consequences

- Next.js's Open Graph and Twitter images name the deploy's own address, at build and run time, where they named
  `localhost`. A page that sets `metadataBase` keeps it.
- An app with a start script whose server listens only when `VERCEL` is unset (exporting its app for Vercel's functions
  otherwise) now never listens, and its deploy fails where it ran before: Weft runs a start script where there is one
  (decision 0133), where Vercel runs the file that imports the framework and never the script. One with no start
  script is served by Weft's host, which serves what the file exports, and is unchanged. The conformance corpus
  measures how many there are.
- An agent from before this release reads no URLs from a claim and keeps no variables for the running app; a control
  plane from before it sends none, so a new agent's builds and apps then see the variables of 0138 without the URLs and
  ids, and no previous commit. A revision built before this release has no `<revision>.vercel.json`: its app runs with
  the project's variables alone until it is deployed again.
- What Vercel also gives (the commit's message and author, the pull request's id, a framework's prefixed copies such
  as `NEXT_PUBLIC_VERCEL_URL`) is the next gap; decision 0140 gives the prefixed copies, and 0141 the commit's message
  and author.
