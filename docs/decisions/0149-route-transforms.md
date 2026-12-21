# 0149: A build output route's transforms are applied

Date: 2026-12-08. Status: accepted.

## Question

A route in a build output's `config.json` may carry `transforms`. Each one changes the request's headers, its query or
the path its function is given, or the response's headers, as the route matches. SvelteKit's Vercel adapter (7.0.5)
writes one as its very first route, `{src: ".*", continue: true, transforms: [{type: "request.query", op: "delete",
target: {key: "__pathname"}}]}`, so that a visitor's own `__pathname` never names the page its ISR routes render and
keep (decision 0148). Weft followed such a route without its transforms and named them on the deploy. So a link with
`?__pathname=` showed one page under another page's address, and that page was kept under the key it named. How does
Weft apply transforms?

## What Vercel says

Vercel's documentation cannot be read from here: its hosts do not resolve in the sandbox this was built in. What
follows was read from npm packages, unpacked and read as text, never run.

- The schema, in `@vercel/routing-utils` as `@vercel/gatsby-plugin-vercel-builder` 2.2.95 bundles it. A transform has
  a `type`, one of `request.headers`, `request.query`, `response.headers` or `request.path`. It has an `op`, one of
  `append`, `set` or `delete`. It may have a `target` with a `key`: a string (a header name, of letters, digits, `-`
  and `_`), or an object of tests. The tests are `eq`, `neq`, `inc`, `ninc`, `pre`, `suf`, `gt`, `gte`, `lt` and
  `lte`, and the schema notes that `re` is not supported for transforms. A transform may also have `args` (a string or
  a list of them), and `env` (names of environment variables replaced in `args` at run time).
- `request.path` appears where a rewrite names a service: `set` only, its `args` a path from the root with
  path-to-regexp parameters, which a builder compiles to `$1` and `$name` against the route's source. `fallback`
  keeps an earlier path when one is set.
- `vercel routes` in the CLI (50.44.0) describes each op as "Set request header: key=value", "Append to request
  header: key=value" and "Delete request header: key", and the same for query parameters and response headers.
- What writes them: SvelteKit's adapter deletes `__pathname`, and appends two `Set-Cookie` values under skew
  protection. Next.js's builder sets `x-server-action-name`, and deletes or appends `x-nextjs-data`. Next.js runs as
  its own server on Weft (decision 0075), so only SvelteKit's reach a build output here today.

## Decision

The router applies them, as follows.

- **When.** A transform runs as its route matches, in the order of the routes and, within a route, as written. That
  holds in every phase that adds a route's headers: the main routes, the phases after the filesystem, and `hit` for a
  file.
- **The query and the path** change as the walk passes them, so a later route sees what an earlier one did. The walk
  starts from the visitor's query. A destination's query goes under what the walk has (decision 0148). A middleware
  rewrite becomes the request's path and query. The function is given the query and path the walk ends with. A
  `request.path` transform sets the path the function is given: its first argument, filled from the source's
  captures. It is used only if it is a path from the root, with no `//` at the start and no query, fragment, space or
  control character; otherwise the path is left as it was.
- **The headers.** The request's header transforms are applied before the middleware is called, for the routes before
  it, and before the function or the file answers, for the rest; each is applied once. The response's are applied to
  whatever answered, after the routes' own `headers`, so a transform can take away a header the function set.
- **What a key reaches.** A key named by a string reaches that name, whether or not the message has it: a header in
  any case, and a query parameter by its name as an app's `URLSearchParams` reads it (`%5F%5Fpathname` is
  `__pathname`). So a visitor cannot keep a parameter from being deleted by writing its name another way. A key of
  tests reaches every name there that passes them all; `gt` and the like compare a name that reads as a number.
- **What each op does.** `set` takes away every value the key had and puts in one per argument. `append` adds one per
  argument. `delete` takes the key away. A query parameter set or appended is written escaped. A header value no header
  can carry (a line break) is passed by.
- **What a transform never reaches.** It never reaches the headers the router puts on a request: `x-weft-identity`, who
  signed in (decision 0059), and `x-weft-function`. It never reaches the headers that frame a message on its
  connection: `content-length`, `transfer-encoding`, `connection`, `keep-alive`, `te`, `trailer`, `upgrade` and
  `proxy-connection`. A deploy's own config cannot forge who signed in, nor split one message into two on the
  router's connection to the app.
  Changed 21 December 2026: the first are all of Weft's own names, from the router's one table of them
  (decision DRAFT-what-an-app-is-told-of-a-request).
- **What is not read.** A transform whose `args` name environment variables (`env`) is left out and named on the
  deploy. The router does not hold a project's variables, and filling them in belongs with a route's own `env`. So
  are a key tested by `re`, a test Vercel does not name, an unknown type or op, a path transform other than `set`,
  and a `set` or `append` with no arguments. The route is followed without that transform.

## Consequences

- A SvelteKit site's ISR pages are kept by the page their own route names, whatever a visitor adds to the query.
  Decision 0148's last consequence no longer holds.
- A route's conditions (`has`, `missing`) are still followed as if they held, and named on the deploy. A route with a
  condition has its transforms applied as its headers are, until conditions are applied (the next step). Decision 0150
  applies them: a route's transforms now run only when its conditions hold.
- `env` in a transform waits for the same step as a route's `env`. Decision 0154 takes it: a transform's `args` now fill
  the variables its own `env` lists.

## Why

- The semantics are as near Vercel's as can be read without its documentation: the schema, the CLI's own words, and
  what the adapters that write transforms rely on. Where the reading has to choose, it chooses what keeps a visitor
  from steering what is kept or what the app is told. That covers decoded names for matching, and the router's and
  the framing's headers left alone.
- Applying them in the walk, rather than in the router afterwards, keeps their order with the destinations' queries
  and the middleware's rewrite, and keeps the domain the one place that says what a route does.
