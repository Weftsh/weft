# 0150: A build output route's conditions are applied

Date: 2026-12-08. Status: accepted.

## Question

A route in a build output's `config.json` may say what a request must hold for it to match (`has`), and what it must
not (`missing`): a header, a cookie, a query parameter or the host, with or without a value. Next.js's builder writes
them for its flight data (a request with an `rsc` header goes to the `.rsc` file) and for middleware that runs only
for some requests. vercel.json's own rewrites, redirects and headers carry the same conditions, and Weft's route table
already applies those, each value matched whole. A build output's routes did not: Weft followed such a route as if its
conditions held and named them on the deploy (decisions 0023, 0149). So a route meant for some
requests answered every one: a `missing` cookie route refused visitors who had the cookie, and a header route sent
everyone to the flight data. How does Weft apply them?

## What Vercel says

Vercel's documentation cannot be read from here: its hosts do not resolve in the sandbox this was built in. What
follows was read from npm packages, unpacked and read as text, never run, and from search results that quote it.

- The schema, in the vercel CLI (50.44.0, its routes code), as `hasSchema`: a list of at most 16 items. An item is
  `{type: "host", value}` or `{type: "header" | "cookie" | "query", key, value?}`. A `value` is a regular expression
  ("named groups can be used in the destination"), or an object of tests: `eq`, `neq`, `inc`, `ninc`, `pre`, `suf`,
  `re`, `gt`, `gte`, `lt` and `lte`.
- A route matches when its source matches, every `has` item holds and no `missing` item does. An item with no value
  holds when the request has the key; with a value, when the key's value matches it.
- Vercel's routing docs (project routing rules, the Build Output API's configuration) say the same of a route's
  `has` and `missing`, and that a value's named groups fill the destination as the source's do.

## Decision

The router applies them, as follows.

- **What a condition reads.** The host, lowercased. A header by its name in any case. A cookie by its exact name, from
  every `cookie` header the request has. A query parameter by its name decoded, as an app's `URLSearchParams` reads
  it, and its value decoded. A request that has a key more than once holds the condition when any of its values does.
- **What a value is.** A string is a regular expression that must match the whole value (`^(?:value)$`), in the same
  engine as a route's source (decision 0049), as vercel.json's conditions are matched. An object of tests holds when every test passes, as a transform's tests
  do (decision 0149); `re` among them must match the whole value too. The host's tests compare in any case.
- **When it is judged.** As its route is reached in the walk, in every phase: the main routes, those after the
  filesystem, `hit` and `error`. It reads the request as the routes before it left it: the query after their
  transforms and destinations, the headers after their `request.headers` transforms, and, once middleware has run, the
  headers it set. A route's source is matched first; its conditions only if it matched.
- **What it fills.** A value's named groups fill the destination, the headers and the transforms' arguments as the
  source's do; where a condition and the source name the same group, the condition's wins, as Vercel's builder fills
  them. A name is filled longest first, and every `$name` and `$1` in a text is filled in one pass, so a value a
  visitor sent is never read again for more names.
- **What it never reads.** The headers the router itself puts on a request: `x-weft-identity`, who signed in (decision
  0059), and `x-weft-function`. A visitor's own copies are taken off before the walk, and the copy the conditions read
  leaves them out besides. A visitor cannot reach a route a deploy guards with them.
  Changed 21 December 2026: nor anything else of Weft's: its cookies, the bypass token, who called over a private
  network. They are off the request before the walk, for a `vercel.json`'s rules as for a build output's
  (decision DRAFT-what-an-app-is-told-of-a-request).
- **What it cannot judge.** A route whose condition the router cannot read (a pattern it cannot compile, a test Vercel
  does not name, an item with no key, or a host with no value) is left out and named on the deploy: following it
  without the condition would send it requests it was never meant for. A pattern that gives up on a value (its
  backtracking limit) does not match. Middleware is the exception both ways: a middleware route whose condition cannot
  be read runs without it, and one whose pattern gives up on a value runs, so a deploy's middleware is never stepped
  around.

## Consequences

- Next.js's flight routes, middleware that runs only for some requests, and every route that asks for a header,
  cookie, query parameter or host match as on Vercel. The deploy no longer names `has` and `missing` as not applied.
- Decision 0149's consequence that conditions are followed as if they held no longer holds.
- vercel.json's conditions are read and judged by the same code since decision 0151, and what a condition binds
  besides its named groups (a key given no value, the host) is decision 0152.
- A route's `env`, and `env` in a transform, are still named on the deploy as not run yet: the router does not hold a
  project's variables, and giving it only the ones a route names is a step of its own. Decision 0154 is that step.

## Why

- The semantics are those the schema and Vercel's own docs describe. Where the reading has to choose, it chooses what
  keeps a visitor from steering a route: whole-value matching (a value cannot match by a fragment of itself), decoded
  query names (as for transforms), one-pass filling, and the router's own headers out of reach.
- Leaving out a route it cannot read, rather than following it, keeps a deploy from answering requests a route was
  never meant for; running middleware rather than leaving it out keeps a guard a deploy relies on.
- Judging conditions in the walk, beside the source, keeps them in order with transforms, destinations and middleware,
  and keeps the domain the one place that says what a route does.
