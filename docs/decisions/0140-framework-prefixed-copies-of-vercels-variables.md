# 0140: A framework's build sees Vercel's variables under its prefix

Date: 2026-12-08. Status: accepted.

## Question

Decisions 0138 and 0139 gave builds and apps the variables Vercel gives a deployment. A framework's client code sees
none of them: a bundler inlines only the variables named with its framework's prefix (`NEXT_PUBLIC_` for Next.js,
`VITE_` for Vite, `PUBLIC_` for Astro), and the code a browser runs has no other way to read them. Apps moved from
Vercel read the copies Vercel makes under that prefix, such as `NEXT_PUBLIC_VERCEL_URL` for the address a page links
to or `NEXT_PUBLIC_VERCEL_ENV` to hide a banner in production. Which copies does Vercel make, and when?

## What Vercel does (read from its npm packages, never run)

- `getPrefixedEnvVars` in `@vercel/build-utils` (`dist/get-prefixed-env-vars.js`): given a prefix and the build's
  variables, and only when those have `VERCEL_URL`, it copies `VERCEL_URL`, `VERCEL_ENV`, `VERCEL_TARGET_ENV`,
  `VERCEL_REGION`, `VERCEL_BRANCH_URL`, `VERCEL_PROJECT_PRODUCTION_URL`, `VERCEL_DEPLOYMENT_ID`, `VERCEL_PROJECT_ID`
  and every `VERCEL_GIT_` variable under it, none over a variable the build already has, and sets
  `TURBO_CI_VENDOR_ENV_KEY` to the prefix followed by `VERCEL_`, which tells Turborepo to leave the copies out of its
  cache's hash.
- `@vercel/next` 37 calls it with `NEXT_PUBLIC_` and `@vercel/static-build` with the project's framework's
  `envPrefix`, from `@vercel/frameworks`. Both set the copies in their own process's environment, which already holds
  the project's variables, before they run the install and build commands. Only the builders make them.
- `@vercel/frameworks` gives a prefix to `nextjs` and `blitzjs` (`NEXT_PUBLIC_`), `gatsby` (`GATSBY_`), `astro` and
  `hydrogen` (`PUBLIC_`), `vite`, `solidstart`, `solidstart-1` and `sveltekit` (`VITE_`), `vue` (`VUE_APP_`),
  `create-react-app` (`REACT_APP_`), `nuxtjs` (`NUXT_ENV_`), `redwoodjs` (`REDWOOD_ENV_`) and `sanity` and `sanity-v2`
  (`SANITY_STUDIO_`). Its `sveltekit` is SvelteKit before 1.0; `sveltekit-1`, every SvelteKit since, has none.

## Decision

A build's install, build and release commands see the same copies, made by the same rule
(`weft_domain::prefixed`), for the prefix of the framework its deploy file names or detection found
(`weft_domain::env_prefix`), from the variables the build would see on Vercel: Vercel's, with the project's own over
them. Weft's `sveltekit`, which it builds as SvelteKit 1 and later, has no prefix, as Vercel's `sveltekit-1`; a
deploy file that names a framework Weft has no preset for (`vue`, `solidstart`) still has its prefix, as on Vercel,
where the framework the project names decides it.

A Nuxt build kept off Vercel (decision 0138) still sees `NUXT_ENV_VERCEL_ENV` and the rest of its copies: std-env, which
Nitro and Nuxt's modules ask where they are, reads only `VERCEL` and `VERCEL_ENV` by those names (`dist/index.mjs` of
std-env), so the copies tell it nothing.

Running apps, crons' commands and `weft run` see no copies: Vercel makes them in its builders alone, and what a
bundler inlined from them is in the build already.

## Consequences

- A Next.js page that links to `https://${process.env.NEXT_PUBLIC_VERCEL_URL}` names its branch's address on Weft, where
  it named `https://undefined`.
- The project's own variable wins over a copy, as it wins over the variables the copies are made from; and
  `TURBO_CI_VENDOR_ENV_KEY` set by the project wins too, where Vercel's builders set it over the project's. That is
  Weft's rule for every variable it gives a build (decision 0138), kept here rather than broken for one name.
- Builds from a control plane from before decision 0139 have no `VERCEL_URL`, so they see no copies, as Vercel's rule
  says.
- What Vercel also gives (the commit's message and author, the pull request's id) is the next gap; decision 0141 gives
  the commit's message and author.
