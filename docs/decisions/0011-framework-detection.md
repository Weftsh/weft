# 0011: Framework detection fills what the config leaves out, as Vercel's presets do

Date: 2026-12-02. Status: accepted.

## Question

The PRD's first deploy is "pick a repo, get a URL": the framework is detected, and the config precedence
ends with framework detection. Until now a repository with no `vercel.json` or Procfile built nothing and
served its checkout, and a `vercel.json` with only rewrites ran no install or build. How is a framework
detected, and how does what it finds combine with a config file?

## Decision

- Detection is a port, `FrameworkDetector`, with one adapter, `weft-adapter-frameworks` (`PackageJson`). It
  reads `package.json` and the lockfile, and never runs anything: a framework's config file
  (`next.config.mjs`, `svelte.config.js`) is read as text for the one setting that changes how it is served.
- The package manager comes from Corepack's `packageManager`, else the lockfile, else npm. Install and build
  are Vercel's: `<manager> install`, then the `build` script, or the framework's own build command when there
  is no script.
- The framework comes from the dependencies, most specific first, or from the one the config names
  (`vercel.json`'s `framework`; `null` is Vercel's "Other": no preset).
- A preset either serves files (an output directory) or runs an app (a web process), never both.
- The config file always wins. The preset fills only the settings it left unset. A Procfile keeps its
  processes and an `outputDirectory` stays as written; a Procfile still gets its install and build from
  `package.json`, as Heroku's Node buildpack does.
- A framework set up for a host Weft is not (SvelteKit's `adapter-auto`) is a warning on the deploy that
  says which adapter to use instead. The Vercel adapters (SvelteKit's `adapter-vercel`, Astro's
  `@astrojs/vercel`) build into `.vercel/output`, which Weft serves (decision 0023).

## Why

- Vercel users expect a repository with no config to deploy. The presets are Vercel's, so a project behaves
  the same on both.
- A detector behind a port leaves room for another one later (Railpack, as the PRD's builder row names)
  without touching the build use case; the contract suite in `weft-testkit` holds any of them to the same
  rules.

## What this leaves for later

- Deploying from `.vercel/output` (the Build Output API), which the Vercel adapters of SvelteKit, Astro and
  Nuxt produce: done in decision 0023.
- Next.js through an OpenNext-style adapter (image optimisation, ISR): Next.js runs as its own server instead, with
  its own caches, which does what the PRD asks of it (decision 0075).
