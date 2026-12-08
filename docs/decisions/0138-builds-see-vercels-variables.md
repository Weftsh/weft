# 0138: Builds see the variables Vercel gives its builds

Date: 2026-12-08. Status: accepted.

## Question

Vercel gives every build `VERCEL=1`, `CI=1`, `VERCEL_ENV` and the `VERCEL_GIT_*` variables, and frameworks made for
Vercel read them. Weft gave them to a project's `ignoreCommand` alone (decision 0068). Without them, SvelteKit's default
adapter, `@sveltejs/adapter-auto`, builds nothing a host can serve, and the vercel.json conformance corpus (decision
0131) lost SvelteKit's boilerplate and its three storage examples that way. What should a build see, which wins when the
project sets the same name, and what of a framework that builds something else once it sees `VERCEL`?

## What the frameworks do (read from their npm packages, never run)

- `@sveltejs/adapter-auto` picks the adapter of the host it finds, Vercel's by `test: () => !!process.env.VERCEL`
  (`adapters.js`), and installs it when the repository lacks it. On a host it does not know, it prints "Could not detect
  a supported production environment" and builds no adapter's output.
- `@sveltejs/adapter-vercel` 5.10.3 (`index.js`) refuses to build, "Building locally with unsupported Node.js version",
  on a Node major outside those Vercel runs, or an odd one, unless `VERCEL` is set. Weft builds on the newest Node a
  repository allows (decision 0090).
- Nitro (`nitropack` 2.14.0, `core/index.mjs`) takes its preset from `NITRO_PRESET`, then `SERVER_PRESET`, then its
  config's `preset`, then the host it detects through `std-env`, which reads `VERCEL`, `NOW_BUILDER` and `VERCEL_ENV` as
  Vercel. With `VERCEL` set and nothing named, Nitro and Nuxt build `.vercel/output` instead of their Node server.
- `@nuxt/image` 1.11 (`dist/module.mjs`) picks its provider from `NUXT_IMAGE_PROVIDER`, then the app's own, then the
  host `std-env` detects: with `VERCEL` or `VERCEL_ENV` set it takes Vercel's, whose `<NuxtImg>` asks for
  `/_vercel/image?url=…`, and writes the image settings only into Nitro's Vercel output. Built as a Node server, every
  such image is a 404 (found by hand in e2e flow 116, after the first form of this decision had landed).
- Next.js's check for a host that builds it (`hasNextSupport` in its `ci-info.js`) reads `NOW_BUILDER`, not `VERCEL`,
  so its build does not turn into Vercel's; e2e flow 115 builds one beside the others.

## Decision

- **Every build's install, build and release commands get Vercel's variables**: `VERCEL=1`, `CI=1`, `VERCEL_ENV` and
  `VERCEL_TARGET_ENV` (`production` or `preview`), `VERCEL_GIT_PROVIDER=github`, `VERCEL_GIT_REPO_OWNER`,
  `VERCEL_GIT_REPO_SLUG`, `VERCEL_GIT_COMMIT_REF` (the branch) and `VERCEL_GIT_COMMIT_SHA` (the commit fetched; a folder
  deployed with `weft deploy --folder` has none). They are the list 0068 gives the `ignoreCommand`, kept in one place
  (`crates/application/src/build_env.rs`). The deploy file's build variables and the project's own win over them: a
  project that sets `CI=0` builds with it. The `ignoreCommand` still takes Vercel's word over the project's, as 0068
  says, since the scripts it runs check what Vercel tells them; a build's variable is one a person set for their build.
  git's trust in a checkout it does not own stays the `ignoreCommand`'s alone.
- **SvelteKit on `adapter-auto` is served as on `adapter-vercel`**: from `.vercel/output`, which its build now writes,
  with no warning. Any other adapter Weft does not serve (`adapter-netlify`, say) is still named on the deploy
  (`kit.adapter`), with what to use instead. A root it renders on request, rather than prerenders, is written as
  `functions/index.func` with a route to `dest: "/"`; Weft read that `dest` as naming no function and answered 404, and
  now takes it for `index`, as the Build Output API names the root (`static/index.html` is the root's file).
- **Nitro and Nuxt stay on their own Node server**, which Weft runs, replicates, freezes and moves, and runs a
  project's functions in `api/` inside (decisions 0011, 0134, 0137): their build is not told it is on Vercel. It sees
  Vercel's other variables, but not `VERCEL` and `VERCEL_ENV`, the two `std-env` reads as Vercel (with `NOW_BUILDER`,
  which Vercel no longer gives); `VERCEL_TARGET_ENV` says which environment it builds for. Detection marks the build
  (`off_vercel` in the deploy's build settings), whatever serves the app (a Procfile's process, an `outputDirectory`),
  so every Nitro and Nuxt app builds what it built before this decision and `@nuxt/image` keeps its own provider. A
  project that sets either variable itself gets it, as with any other. One whose config names the `vercel` preset
  builds `.vercel/output`, served in place of its server as it was (decision 0023). The first form of this decision
  named `NITRO_PRESET=node-server` instead: that kept Nitro's preset, but not what else reads the host, as
  `@nuxt/image` showed.
- **An image's build is unchanged**: a Dockerfile's `ARG`s see the project's variables alone (decision 0077).

## Consequences

- With `CI=1`, pnpm installs with a frozen lockfile and Yarn from its second release refuses to change its lockfile,
  as on Vercel: a lockfile out of step with `package.json` fails the install where it used to be rewritten. The next
  conformance run measures what that changes.
- A Nitro or Nuxt app whose own code asks `VERCEL` or `VERCEL_ENV` at build time sees neither; `VERCEL_TARGET_ENV` and
  the `VERCEL_GIT_*` variables say the same. A deploy recorded before the mark has none, and builds as any other.
- Vercel gives builds more than these: `VERCEL_URL`, `VERCEL_BRANCH_URL`, `VERCEL_PROJECT_PRODUCTION_URL`,
  `VERCEL_GIT_PREVIOUS_SHA` and the commit's message and author, and gives apps its variables at run time. Decision
  0139 gives the URLs, the ids, the previous commit and the variables at run time.
- An agent from before this release builds as it did. The mark is the agent's own: it detects the framework in the
  checkout it fetched, so no control plane has to know it.
