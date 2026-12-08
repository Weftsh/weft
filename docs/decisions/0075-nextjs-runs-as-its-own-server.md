# 0075: Next.js runs as its own server, with its own caches

Date: 2026-12-05. Status: accepted.

## Question

The PRD runs Next.js "through an OpenNext-style adapter", with image optimisation and ISR as "router cache in S3 or
disk via the Next.js adapter", and lists "first deploy of a Next.js repo on a connected server produces a live URL"
among the key behaviour tests. Decision 0011 left the adapter for later and ran Next.js with `next start`. The
maintainer's rule since 5 December 2026: other technology than the PRD names is fine once a decision says why and
the feature works as promised. Does Next.js under `next start` do what the PRD promises?

## Decision

- **Next.js runs as its own server.** A repository that depends on `next` builds with `next build` and runs with
  `next start`, in a container like any other app (decision 0047), unless its `next.config` exports static files
  (`output: 'export'`), which are served from `out` (decision 0011). Never its own `start` script, which Vercel never
  runs: until 8 December 2026 Weft ran it, and the conformance corpus's microfrontend docs app (`next start --port
  3001`) listened on a port of its own, not the one Weft gave it. An app that targets
  Vercel's Build Output API is served from `.vercel/output` (decisions 0023 and 0048).
- **ISR and image optimisation are Next.js's own**, kept where Next.js keeps them: under the revision's `.next` on
  the server's disk, which the app's container may write (its build folder is the one folder it may change). A page
  with `revalidate` is rendered again in the background once its time is up, and `/_next/image` resizes and caches
  as on Vercel. The replicas of one app on one server share the folder (decision 0035).
- **What the bucket keeps is the build**, as for every app (decision 0046): a server that takes the app (a move, a
  rebuild where one is missing, a wake after its files were dropped) starts from the build's prerendered pages and
  an empty image cache, and Next.js fills both again on the first requests. Revalidated pages are, by Next.js's own
  rules, at most one revalidate period old, so nothing a visitor can see depends on the cache moving with the app.

## Why

- It is the feature, run by the code that defines it. Next.js's own server is the reference implementation of ISR,
  `/_next/image`, middleware, server actions and route handlers; an adapter is a second implementation that drifts
  (the PRD's own risk list: "framework adapter drift (Next.js)"). `next start` drifts with nothing.
- Checked by hand with the real Next.js 15.5 (flow 62 in `docs/e2e.md`): a build, a page, a route handler, an ISR
  page regenerated in its container, `/_next/image` answering WebP (a miss, then a hit), and freeze and wake.
- A cache in the bucket would only matter once one app's replicas run on several servers (Phase 4), where pages
  revalidated on one server should be seen on the others. That is Next.js's `cacheHandler`, pointed at the team's
  bucket, and it waits for Phase 4.

## What this leaves for later

- ISR and the image cache in the team's bucket (`isr/`, `image-cache/`), put back by a server that takes the app: done
  in decision 0106, by copying Next.js's own folders once a minute. A `cacheHandler` for replicas across servers
  (Phase 4) is not.
- Next.js's build cache (`.next/cache`, 48 MB for a small app) kept between builds: the build cache (`cache/`).
