# 0155: Every framework's cache folders, as Vercel keeps them

Date: 2026-12-09. Status: accepted.

## Question

Decision 0079 keeps a framework's own cache between builds, and named one: Next.js's `.next/cache`. Vercel keeps more.
Its frameworks list gives each preset a `cachePattern`, the folders its build cache keeps besides the package managers'
downloads: `.next/cache/**` for Next.js, `{.cache,public}/**` for Gatsby, `.cache/**` for Eleventy, `.nuxt/**` for
Nuxt, and `{vendor/bin,vendor/cache,vendor/bundle}/**` for Jekyll and Middleman (`@vercel/frameworks` 3.35.1). A
Gatsby site on Weft built every page from nothing every time, where on Vercel its second build builds only what
changed. Which folders does a build keep, and what of a repository that commits one of them?

Tried by hand on a Gatsby 5 site, the folders were not the whole of it: its first build kept 995 MB of npm's downloads
(npm's cache holds every package's whole metadata, and the site had no lockfile) and 199 MB of `.cache`, past decision
0079's one gigabyte, so the whole cache was dropped and the second build started from nothing. That gigabyte was
Vercel's limit when decision 0079 took it; Vercel has since raised its build cache to 5 GB on every build machine.

## Decision

- **Each preset keeps the folders Vercel's `cachePattern` names**: Next.js `.next/cache`, Gatsby `.cache` and `public`,
  Eleventy `.cache`, Nuxt `.nuxt`, inside the project's folder (its root directory when it has one). They are put back
  before the install, as Vercel restores its cache, and kept again once every command has succeeded, as decision 0079
  says of `.next/cache`, with its production and previews apart and its copy in the team's bucket.
  Jekyll's and Middleman's, `vendor/bin`, `vendor/cache` and `vendor/bundle`, are kept the same way since decision 0158
  made them presets.
- **A cache folder the commit holds is the commit's.** Vercel unpacks its cache over the checkout, so a file it kept
  replaces the commit's own of the same name, and a file a newer commit adds to `public` can be served as the last
  build left it. On Weft, when the commit holds any of the framework's cache folders, none of them is put back or kept,
  and the build's log says so: "the commit holds public, so its framework's caches are neither put back nor kept". None
  of them, not only that one: Gatsby builds again only what changed from what `.cache` and `public` hold together, so one
  without the other would be a cache that lies.
- **A project's build cache holds 5 GB at most**, as Vercel's does now, in place of decision 0079's one gigabyte: past
  it, after a build, it is dropped and the next build starts from nothing, with a line in its log that says the limit.

## Consequences

- A Gatsby, Eleventy or Nuxt site's second build starts from its last one, as on Vercel; a Gatsby site that commits a
  `public` folder builds every page each time, from what the commit holds.
- Gatsby's `public` is its built site, so its cache is about the size of the site. Past 5 GB with the downloads it is
  dropped and the next build starts from nothing, as on Vercel.
- A server may keep up to 5 GB for each project and kind (production's, previews'), on its disk and, packed, in the
  team's bucket, where it kept at most one gigabyte. A project that wants none says `VERCEL_FORCE_NO_BUILD_CACHE=1`.
- The agent copies each folder in and out as decision 0079 says of `.next/cache`, following no link in the checkout.

## Why

- What Vercel keeps is what a project moved from Vercel expects of its second build: the list is Vercel's own, read from
  its published package, not guessed. So is its limit: a cache Vercel keeps and Weft drops is a second build that is
  slower on Weft for no reason a person can see.
- A folder the commit holds is what the commit says to build. Building what was committed, and nothing a past build left
  over it, can cost a slower build and never a wrong one.
