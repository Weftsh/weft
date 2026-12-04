# 0067. Function time limits

## Question

The PRD maps vercel.json's `functions.maxDuration` to "the function timeout". Weft read it and warned that it
did nothing: a build output's functions ran for as long as they liked, and a request to a stuck one waited for
ever. Vercel's builders also write `maxDuration` into each function's own `.vc-config.json`. Which functions does a
rule hold, what happens when one runs past its limit, and what of an app with no functions, run as a process?

## Decision

- A rule in vercel.json's (or platform.json's) `functions` names functions by the files they were built from, in
  Vercel's globs; a build output names them by the paths they answer. A rule names a function when its pattern,
  without its extension, matches the function's path: with or without a leading `src/`, `app/` or `pages/`, with
  or without Next.js's `/route` or `/page` file at the end, and with `**/` matching no folder as well as any. So
  `api/*.js`, `app/api/**/*` and `src/app/api/slow/route.ts` each name the function `api/slow`.
- A function takes the `maxDuration` of the first rule that names it and sets one; else its own
  `.vc-config.json`'s; else it has no limit, as before. The agent writes each function's limit beside the
  function host, which reads it as it starts.
- A request to a function past its limit is answered `504` ("The function ran past its 30s time limit"), and the
  project's logs say which function. A response the function had begun is cut off, as Vercel cuts it. What the
  function goes on doing goes nowhere, and every other function in the host carries on.
- A rule that names none of the build's functions is a warning on the deploy, as Vercel stops a build for it; the
  build goes on. An app with no build output (a Node server, a Procfile's processes) has no functions to hold:
  its `functions` rules are a warning that says so. `memory` stays a warning: autoscaling decides.

## Consequences

- Node's host cannot stop a function's code once it has begun; it stops answering for it. A function that never
  ends holds what it uses until the host restarts, as it did before. workerd (decision 0027) can stop it.
- No default limit: a function with no `maxDuration` runs as long as it likes on a server the team owns, where
  Vercel's has a plan's default.
- A build from before this release has no limits file and so no limits, until it is built again.
