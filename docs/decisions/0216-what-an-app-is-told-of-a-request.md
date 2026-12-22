# 0216: What a build and its app are told of a request

Date: 2026-12-21. Status: accepted.

## Question

An app reads some of a request's headers as the platform's word: who signed in (`x-weft-identity`), the address that
asked (`x-forwarded-for`, `x-real-ip`), the host and scheme, which function to run. A visitor writes a request whole, so
they can write any of those too. A review on 21 December 2026 found that the router took off some and passed the rest:

- `x-real-ip` and `x-vercel-forwarded-for` reached the app as a visitor wrote them, and an app moved from Vercel reads
  either for its rate limit or its audit log.
- The build's own routes and middleware ran while the request still carried what lets a visitor in: the bypass token,
  a share link and the sign-in session. A branch's `vercel.json` could capture one in a `has` and send it in a
  redirect to any address.
- A visitor's `Connection` header names headers for one hop to take off, and the router obeyed it last. So it took off
  what the router had just said: who signed in, or which function to run. The function host then answered 404, and the
  router kept that 404 as a prerendered page for everyone.
- Any `Upgrade` was passed on. An app that takes HTTP/2 in the clear would have opened a tunnel in which requests
  reach it past its routes, its rate limit and its access log.
- The app was chosen by the `Host` up to its first `:` and told the rest as it came.

How does the router keep what it says and what a visitor says apart?

## Decision

- **A request is read once, as it comes in** (`bins/router/src/entry.rs`). It names one host: its `Host` is a name or an
  address and at most a port, given once, and a request line that names a host names the same one. Anything else is
  answered 400, `CONNECT` 405. The app is told the host as it was read, in lower case.
- **What belongs to the visitor's connection is taken off there**, before the router adds anything: the hop-by-hop
  headers and those `Connection` names. Naming one of the platform's own takes nothing off.
- **A WebSocket is the one switch of protocol there is.** Any other `Upgrade` is dropped and the request answered as an
  ordinary one. An app that switches to anything else, or unasked, is answered for with a 502.
- **One table names every header that is somebody's to say, and whose** (`bins/router/src/names.rs`).

  | Whose | Which | What the app is sent |
  | --- | --- | --- |
  | Weft's | `x-weft-identity`, `x-weft-caller`, the bypass header, the server's key, what routers tell each other | The router's own, or nothing |
  | A background job's | `x-weft-job-id`, `x-weft-job-attempt` | Kept on the delivery this server's agent makes, else nothing |
  | The router's | `x-forwarded-for`, `x-real-ip`, `x-vercel-forwarded-for`, `x-forwarded-host`, `x-forwarded-proto`, `x-forwarded-port` | What the router knows, in place of whatever came |
  | A proxy's | Any other `x-forwarded-*` | Kept from a proxy in `WEFT_TRUSTED_PROXIES`, else nothing |
  | Cloudflare's | `cf-connecting-ip`, `cf-ipcountry` and the like | Kept on a connection from Cloudflare or a trusted proxy, else nothing |
  | Nobody's here | Any other `x-vercel-*`, `x-now-*` or `x-middleware-*`, `x-matched-path`, `forwarded`, and the other names libraries read an address from (`true-client-ip`, `x-client-ip`) | Nothing |

  `x-vercel-signature` (on Vercel's webhooks) and `x-middleware-prefetch` (what Next.js sends from the browser) are a
  caller's to send, and pass.
- **Past sign-in, a request is another type** (`Admitted`, `bins/router/src/admitted.rs`), made in one place. Weft's
  cookies and every name of the table that is not the visitor's to say are off it. The build's routes, middleware and
  app take only that type, so code that hands one of them the visitor's own request does not compile.
- **What the router says goes on last**, as the request leaves for the app. The build's transforms and middleware
  cannot change it. A middleware's `x-middleware-override-headers` no longer takes `x-weft-identity` from the app.
- **Who asked is for the code that answers them.** `x-weft-identity` and `x-weft-caller` go to the app and its functions.
  A request the router makes itself leaves them out: to a build output's middleware, which may answer with a redirect
  to anywhere, and to render a page kept for everyone (decision 0148), unless its `allowHeader` names them.

## Why

- A header the router does not know of is one anybody can answer for. So the names are in one table that a test walks,
  forging every one over HTTP/1.1, over a WebSocket's request and in the shape HTTP/2 brings, and naming each in
  `Connection`. A rule of the Rust rule pack (`router-header-named-apart`) refuses such a name written anywhere else in
  the router, `request-host-read-apart` a `Host` read by another rule, and `cookies-read-apart` a cookie.
- Vercel's edge sets the visitor's address by all three names and drops a visitor's own, which apps moved from it rely
  on. It also names their country and city. Weft does not know where an address is, and a visitor's word for it is
  worse than none, so `x-vercel-ip-*` is dropped and not set.
- Next.js reads `x-middleware-subrequest` as its own mark of a request it makes to itself. A visitor who sent one
  skipped an old release's middleware altogether (CVE-2025-29927), so its advisory asks for it to be dropped.
- Taking the credentials off as a request reaches the app, as before, was too late: the build had read them by then.

## What this leaves out

- `x-forwarded-proto` still says how the visitor reached the router. Behind a proxy that ends TLS it says `http`, as it
  did.
- A trusted proxy's other `x-forwarded-*` headers are not kept on a request sent on to another of the team's routers,
  which does not know that proxy.
- Next.js counts `x-middleware-subrequest` to stop a middleware that fetches its own site's public address from calling
  itself for ever. Such a middleware must leave out the paths it fetches (its `matcher`).
