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

Changed 21 December 2026: "every other function in the host carries on" was not so. A function that answered in a
callback after its limit set a header on an answer already sent. Node throws at that, nobody catches it there, and the
host ended with every function in it. A promise a function did not wait for, once it failed, did the same.

- Once Weft has answered for a function, what the function still holds of the response takes everything and does nothing.
- A promise nobody waited for that fails is that function's failure alone: it is logged with the function's name and the
  host goes on. The visitor is answered 500 when the function had returned without answering, since what failed may be
  what would have answered. (Vercel ends the function's instance, as far as we know, and starts another. One process
  here holds every function, so ending it is everybody's failure.)
- After an exception nobody caught, going on is unsafe, as what the functions share may be half changed. Its request is
  answered 500, the host takes no more, the requests under way get up to 5 seconds, and the host ends for the agent to
  start again. A Bun beside a host on Node (decision 0159) ends the same way, and another starts at the next request.
- A function that listens for either itself (`process.on('uncaughtException')`, an error reporter's SDK) decides what
  follows, as before.
- This is the function host's alone. Beside a server (decisions 0136, 0137) the process is the project's own, so only
  the first of these holds there. A deploy made before keeps the host it was built with until it is built again.
