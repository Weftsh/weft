# 0027: Edge functions run under Node until workerd does

Date: 2026-12-02. Status: accepted.

## Question

The PRD: build outputs deploy with "Node functions as container functions, edge functions on workerd".
Decision 0023 ran Node functions and left edge functions out, so their routes found nothing: a SvelteKit
or Next.js app built for the edge runtime deployed with holes in it. workerd is not on customers' servers
yet. Should edge functions wait for it?

## Decision

- **They run in the function host now**, under Node, as the web-standard handlers they are: `default(request,
  context)` (or `fetch`, or one export per method) given a `Request` with the visitor's own origin, returning a
  `Response`; `context.waitUntil` lets work outlive the answer. Node 22 has the globals edge code uses
  (`fetch`, `Request`, `Response`, `crypto.subtle`, streams, `TextEncoder`). The host tells the call style by
  the function's own `.vc-config.json` (`runtime: edge`), not by the handler's shape, since an edge handler's
  two arguments are a request and a context, not Node's `(req, res)`.
- **The deploy says so**: each edge function gets a note, "run by Node, which has the web APIs edge code uses,
  until workerd runs it", so nobody takes it for workerd's isolation or limits.
- Checked on a real SvelteKit 2 app built with `adapter-vercel`'s `runtime: 'edge'`: its server-rendered route
  and endpoint answered through the router.

## What this leaves for later

- workerd, with its isolation, limits and start times, which this does not have: the PRD's runtime for edge
  functions, and where they move when it lands.
- Next.js middleware (`middlewarePath` routes and the `x-middleware-*` answers that steer routing): run since
  decision 0048, in this host, under Node like any edge function.
