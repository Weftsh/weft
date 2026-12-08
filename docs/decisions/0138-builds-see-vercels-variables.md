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
- Next.js's check for a host that builds it (`hasNextSupport` in its `ci-info.js`) reads `NOW_BUILDER`, not `VERCEL`,
  so its build does not turn into Vercel's; e2e flow 115 builds one beside the others.

## Decision

- **Every build's install, build and release commands get Vercel's variables**: `VERCEL=1`, `CI=1`, `VERCEL_ENV`
  (`production` or `preview`), `VERCEL_GIT_PROVIDER=github`, `VERCEL_GIT_REPO_OWNER`, `VERCEL_GIT_REPO_SLUG`,
  `VERCEL_GIT_COMMIT_REF` (the branch) and `VERCEL_GIT_COMMIT_SHA` (the commit fetched; a folder deployed with
  `weft deploy --folder` has none). They are the list 0068 gives the `ignoreCommand`, kept in one place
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
  project's functions in `api/` inside (decisions 0011, 0134, 0137). Detection gives their build `NITRO_PRESET=node-server`
  as a variable of its preset, below the deploy file's and the project's own, and only when the app's config
  (`nitro.config.*` or `nuxt.config.*`, read as text) names no preset: Nitro reads `NITRO_PRESET` before the config, so
  it would otherwise override the app's own choice. It is given whatever serves the app (a Procfile's process, an
  `outputDirectory`), so every Nitro and Nuxt app builds what it built before this decision. One whose config names
  `vercel` builds `.vercel/output`, served in place of its server as it was (decision 0023).
- **An image's build is unchanged**: a Dockerfile's `ARG`s see the project's variables alone (decision 0077).

## Consequences

- With `CI=1`, pnpm installs with a frozen lockfile and Yarn from its second release refuses to change its lockfile,
  as on Vercel: a lockfile out of step with `package.json` fails the install where it used to be rewritten. The next
  conformance run measures what that changes.
- A project that names its Nitro preset in `SERVER_PRESET` gets Weft's `NITRO_PRESET`, which Nitro reads first: name it
  in `NITRO_PRESET` instead, or in the app's config.
- Vercel gives builds more than these: `VERCEL_URL`, `VERCEL_BRANCH_URL`, `VERCEL_PROJECT_PRODUCTION_URL`,
  `VERCEL_GIT_PREVIOUS_SHA` and the commit's message and author. Weft gives none of them yet, and gives apps none of
  Vercel's variables at run time; that is the next gap to build.
- An agent from before this release builds as it did. Its deploys' specs read the same: `build.env` is a field every
  control plane already keeps.
