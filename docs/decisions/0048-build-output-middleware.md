# 0048: A build output's middleware runs before its routes go on

Date: 2026-12-03. Status: accepted.

## Question

Next.js writes its middleware into the Build Output API as a route with `middlewarePath`, matching the paths
its `matcher` names, and an edge function. Decisions 0023 and 0027 named it on the deploy as not applied: the
route was followed without its middleware, so an app that signs people in, redirects or rewrites in middleware
served every path as if it had none. How should the router run it, and where does the walk through the routes
stop and pick up again?

## Decision

- **The walk through the routes stops at the middleware and picks up after it** (`OutputRoutes::begin` and
  `resume` in the domain): a route naming middleware adds its headers and hands back the function and where
  the walk stood. `resolve` goes on as if the middleware said to go on, for callers with no function host.
- **The router calls it as Vercel's own router does** (`bins/router/src/middleware.rs`): the request as the
  visitor sent it, with no body (which stays for where the request goes next), sent to the function host
  with the middleware named in `x-weft-function`. Its answer steers the request by the headers Next.js sets:
  - `x-middleware-next`: go on as the request was.
  - `x-middleware-rewrite: <url>`: go on at that path and query. A URL on another host gets a 502 that says
    the router does not follow rewrites to other sites yet, rather than being followed silently.
  - `x-middleware-request-<name>`: the request goes on with that header set, which is how middleware tells
    the page who is signed in. With `x-middleware-override-headers`, the request keeps only the headers it
    lists (and its host and the router's own `x-forwarded-*`).
    Changed 21 December 2026: who signed in (`x-weft-identity`) stays too, as whatever the router says itself does,
    whatever the middleware lists or sets (decision 0216).
  - Anything else (a redirect, a 401, a page) is the visitor's answer, with the `x-middleware-*` headers
    taken off.
  When it goes on, the middleware's other headers go on the final answer; `set-cookie` is added beside the
  page's own rather than replacing them.
- **A visitor cannot step around it.** Their own `x-weft-function` is taken off before anything is called
  (decision 0023), and a header the middleware sets on the request replaces one the visitor sent: a test
  sends both.
- **It is asked for the path the build is read by.** (Changed 21 December 2026.) The middleware is given the path in
  its one spelling (`CanonicalPath`, decision 0049), not as the visitor wrote it, so what it checks and what the routes
  and files after it read are one path. The function or page behind it is still given the visitor's own.
- **A route the router cannot read is named on the deploy**, and when it names middleware the warning says
  its middleware does not run. It was logged only by the router before, which nobody reads at deploy time.
- Middleware is an edge function, so it runs under Node in the function host until workerd does
  (decision 0027), and the deploy says so.

Checked by hand (docs/e2e.md, flow 27) on a build that leaves what Next.js's adapter leaves, through the real
control plane, agent (in containers), function host and router: a redirect, a 401 without a member's cookie,
a page given the member's name in a request header with the middleware's cookie on the answer, a rewrite to a
prerendered page, an edge function reached through it, and a visitor's forged header and function name
overruled.

## What this leaves for later

- Patterns with look-around: Next.js writes its middleware's matcher with a negative look-ahead
  (`(?!_next/static|...)`), which `regex-lite` could not compile, so on a real Next.js app the route was left
  out and the deploy said its middleware did not run. Read since decision 0049, which also has a middleware
  route the router cannot read match every path rather than none.
- Rewrites to another site (an external proxy), and middleware's own `waitUntil` work after the answer.
- workerd for middleware and edge functions (decision 0027).
