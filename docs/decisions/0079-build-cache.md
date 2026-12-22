# 0079: The build cache

Date: 2026-12-05. Status: accepted.

## Question

The PRD's "Bring your own S3" table keeps a **build cache**, "dependency and layer cache", under `cache/` in the
team's bucket, and on local disk, per server, without one. Until now every build started cold: each command's home was
a `/tmp` of its own, removed when the command ended (decision 0062), so `npm install` fetched every package each time,
and a Next.js build found no `.next/cache` ("No build cache found"). What does a build keep, for which builds, and how
does it reach a server that has not built the project before?

## Decision

- **A project's builds keep two things for the next one.** Every command of a build is given one home (`HOME`), kept
  between builds: npm, pnpm, Yarn, Bun and Corepack keep what they fetch there (`~/.npm`, `~/.local/share/pnpm`,
  `~/.cache/yarn`, `~/.bun`, `~/.cache/node/corepack`), and a dependency fetched once is not fetched again. And the
  framework's own cache in the project's folder is put back before the commands run and kept again after the build
  succeeds: `.next/cache` for Next.js, whose compiler, fetch cache and optimised images are there (decision 0155 adds
  the folders Vercel keeps for Gatsby, Eleventy and Nuxt). `node_modules` is not
  kept: it holds what an install built for this server, and the app runs from the revision's own; the package managers'
  caches are what make the next install quick.
- **Production's builds and previews' keep theirs apart**, on each server under `<data>/cache/<project>/production` and
  `.../previews`. A preview's build, from any branch, never changes what production's next build starts from. A preview
  with nothing of its own yet starts from a copy of production's.
- **The team's bucket keeps them too, when one is connected**, as `cache/<project>/production.tar.gz` and
  `cache/<project>/previews.tar.gz` (the same packing as a build's, decision 0046, links kept as links and nothing
  unpacked outside its folder). A server with nothing kept for the project (a new server, a new data folder, an app moved
  there) unpacks the bucket's before the build. After a build here succeeds, what it kept is packed and sent on a thread
  of its own, after the build is reported, so it never delays a deploy; the next build on the server waits for the
  packing, never for the upload. A cache the server cannot fetch or unpack is passed over and the build starts from
  nothing, with a line in its log.
- **One gigabyte at most**, as Vercel's then; five since decision 0155, as Vercel's now. A cache that has grown past it
  after a build is dropped, with a line in the log, and the next build starts from nothing and keeps its own.
- **`VERCEL_FORCE_NO_BUILD_CACHE=1`**, among the project's variables, starts the build from nothing, as on Vercel; what
  it makes is kept in place of what was there.
- **Each build's log says which it started from**: what this server kept, what the team's bucket kept, production's for
  a preview with none of its own, or nothing.
- **A build in a container** (decision 0062) sees its home at the path it has on the server, read and write, as it sees
  its checkout, and nothing else of the server's: not the agent's data, not another project's cache. Where the agent is
  root, the home is `nobody`'s, as the checkout is. The agent copies the framework's cache in and out itself, as the
  agent's user, and follows no link in the checkout to do it: a folder on the way that is a link (a repository can commit
  `.next` as a link to anywhere) is neither written through nor read through; such a cache is not restored or kept, and
  the log says so.
- **A Dockerfile's layers** stay in buildah's store on the server that built them (decision 0077), which the next
  build there reuses. buildah takes a layer cache from a registry only, never from a bucket, so they do not go to
  the bucket: a new server builds a Dockerfile's layers once, and never builds a revision again, since the revision's
  image is kept in the bucket with its build (decision 0046).

## Why

- A dependency fetched once, and a framework's compile cache, are most of what makes a second build fast; they are what
  Vercel's build cache holds, under the same names.
- Kept apart by environment, a branch cannot plant something in production's next build: previews are built from any
  branch anyone with push rights makes.
- A cache holds only what the build's own commands wrote, in its home and its framework's folder, as its build holds what
  they wrote in its checkout, and the build already goes to the team's bucket (decision 0046): the agent adds nothing of
  its own to either, not the project's variables, which stay sealed on the control plane.
- Two servers may send the same project's cache to the bucket at once. Each object is replaced whole, and any version
  of it is a cache a build may start from, so the last one sent wins and nothing needs ordering; on one server, a lock
  keeps a build and the packing of the last one's cache apart. No model is needed for that.

Changed 21 December 2026: the cache mounts of a Dockerfile's `RUN --mount=type=cache` are kept apart the same way, by
project and by environment, on the server that builds (decision 0220). They were one folder for every project on the
server.

## Changed 21 December 2026: production's cache is only what production's builds kept

A cache is taken only where the control plane sealed it, which it does for a server that runs or built that project's
production, or its previews, and for that one's cache alone (decision 0227). Any other is left there, the build's log
says so, and the build starts as if nothing had been kept.

## Changed 22 December 2026: never half a cache

A cache was dropped, copied from production's and kept again in its own place, so an agent stopped in the middle left
half of one, which passed for what the last build kept. Now each is changed beside its folder and renamed into place:
the next build starts from what was there, from the whole new one or from nothing. What was cut short is hidden beside
it, and goes as the next agent starts. What comes from the team's bucket was unpacked that way already, and each cached
page and image put back (0106) is written beside its name and renamed.
