# 0023: Deploying from Vercel's Build Output API

Date: 2026-12-02. Status: accepted.

## Question

The PRD: "When a build produces .vercel/output (Vercel's public Build Output API v3, which framework adapters
such as SvelteKit's, Astro's and Nuxt's Vercel targets emit), Weft deploys from it: static files from the
router, Node functions as container functions, edge functions on workerd, and config.json routes in the
router. Prerender (ISR) functions follow after v1." Until now those adapters were told to switch. What does
Weft read, who runs the functions, and how is a request routed?

## Decision

- **A third `ConfigSource`, read before the others and again after the build.** `BuildOutputApi` (in
  `weft-adapter-config-vercel`) reads `.vercel/output/config.json` (version 3 only). Before the build it
  finds nothing unless the repository commits a prebuilt output, which is then served as it is. After the
  build, what the build left replaces the spec: its routes, `static/` as the output directory, and its Node
  functions; the root directory, variables, the commands that ran and every warning are kept, as are
  `vercel.json`'s crons and images when `config.json` names none. `vercel.json`'s redirects, rewrites and
  headers are warned about rather than mixed in: `config.json`'s routes decide.
- **Routes are evaluated as Vercel does for what frameworks emit** (`weft_domain::build_output`): in order,
  each route adding headers, redirecting (`status` with a `Location`), ending with a status, or rewriting to
  its `dest` with `$1` and `$name` filled in, and ending its phase unless it says `continue`. After the routes
  before the first `handle`, the filesystem is checked (the path, its `index.html`, or the file an
  `overrides` entry serves there; a file an override moves is not served at its own path; a trailing slash
  is not part of the path, as SvelteKit's routes expect when they rewrite `/about` to `/about/`). On a miss the
  later phases (`filesystem`, `miss`, `rewrite`, `resource`) run, with the filesystem checked after each
  destination, which is what `check: true` asks. `hit` routes add their headers to a file's. `error` routes
  are not followed yet: a miss gets the build's `404.html`. Files answer GET and HEAD; other methods go on
  to the functions. Sources are compiled as JavaScript reads them, look-around included (decision 0049); one
  the router cannot read is left out, and named on the deploy (decision 0048).
- **Node functions run in one host per deployment**, a small Node script the agent writes beside the build
  (`.weft/function-host.mjs`) and starts as the deployment's web process. The router sends a request bound
  for a function to it with the visitor's own path and query, naming the function in `x-weft-function`; a
  visitor's own `x-weft-function` is always taken off first, and the host refuses any name that is not a
  `.func` directory of the build. The host loads each function once and calls it as Vercel's Node launcher
  does: `default(req, res)`, or a web handler (`fetch`, as SvelteKit's is, or one export per method) given a
  `Request` whose URL has the visitor's own origin (from the router's `x-forwarded-proto` and
  `x-forwarded-host`), since frameworks check a form's `Origin` against it. Being
  the web process, the host is frozen and woken like any app (decision 0017), and runs as a plain process
  until the containerd runtime lands (decision 0005). One process for all of a deployment's functions keeps
  a small server's memory for many deployments, which is the point of freezing.
- **The framework presets build the Vercel adapters into their output** (decision 0011): SvelteKit's
  `adapter-vercel` and Astro's `@astrojs/vercel` no longer get a warning. `adapter-auto` still does, and is
  told it may use `adapter-vercel`.
- **What is not run yet is named on the deploy**: `.prerender-config.json` (the function runs on every
  request), and route keys and `config.json` keys Weft does not apply (`has`, `missing`, `wildcard`, `cache`
  and the like). Edge functions run in the same host since decision 0027, with a note saying so.

Changed 21 December 2026: `functions/` is walked to 32 folders deep and 200,000 names, and a deploy past either stops and
says which, so that a link back to a folder above it ends there. A function's own folder linked under another name is still followed, once, as the function it is. Every
walk over a checkout is one, `weft_ports::walk_repo`, which `api/`'s (decision 0135) uses too.

Changed 22 December 2026: a route whose `dest` is a whole `http` or `https` address leads to that site, as on Vercel, and
nothing of the build's answers in its place: the walk ends there, whatever the route says of going on. The site is asked
as a `vercel.json` rewrite's is, by the same code and within the same bounds (decision 0154): as the visitor, told
nothing Weft says to an app alone, at a public address only. The route's headers and transforms apply to its answer.
Such a route had been looked for among the build's own files and functions, and answered 404. Middleware that rewrites to
another site is still answered 502, which says so. Held by `build_output_query_tests.rs` and the router's
`elsewhere_tests.rs`.

Checked by hand on a real SvelteKit 2 app built with `@sveltejs/adapter-vercel` 5, deployed through the
control plane, the agent and the router: prerendered pages through their overrides, `/about/` sent to
`/about`, a server-rendered route and its `__data.json`, an endpoint's GET and POST (a cross-site form post
refused by SvelteKit), cached immutable assets, and SvelteKit's own 404 page. Its functions are one
directory linked under several names, which the reader and the host follow.

## What this leaves for later

- Edge functions on workerd (they run under Node meanwhile: decision 0027). Next.js middleware runs since
  decision 0048.
- Prerender functions (ISR): caching a function's answer and revalidating it.
- `error` routes, route conditions (`has`, `missing`, applied since decision 0150), `wildcard` domains and `cache`.
- Per-function settings from `.vc-config.json`: `environment`, `maxDuration`, `memory`, and `filePathMap`
  for outputs that leave function files outside their `.func` directory.
- Each function in a container of its own, once the containerd runtime lands.

Changed 22 December 2026: how a web-standard handler's answer is sent, in the function host, beside a server, and by the
server host (decision 0133), which held the same few lines twice. They read the body as fast as the handler made it and
never looked at who took it: what nobody had taken yet was held in memory, and a stream with no end of its own went on
for ever after its visitor had left, timers and calls to a model with it.

- **An answer is made no faster than its visitor takes it**, wherever the handler runs.
- **A visitor who leaves stops nothing.** The rest of the answer is read and thrown away, none of it held, so that what a
  function does at its end (saving the whole of an AI's answer, say) is done as it was before. The same goes for the body
  of an answer to `HEAD`.
- **It goes on until it ends, or its function's time limit is reached** (`maxDuration`, decision 0067). Where the project
  sets none, that is 5 minutes after the visitor left, Vercel's own limit where a project sets none. The body is
  then cancelled and `request.signal` aborts, the two ways a web handler can be told, and the project's logs say so.
  While its visitor waits, a function with no limit of its own still has none.
- **`supportsCancellation: true` stops it as its visitor leaves**, as Vercel spells it and does: on the functions a
  pattern names in vercel.json or platform.json, or in a function's own `.vc-config.json`, which the first over-rules. It
  suits a function whose work is worth nothing without its visitor. A server's own `fetch` has neither that key nor a
  limit to set, so it always has the 5 minutes; on Bun, `Bun.serve` decides for the server's own routes.
- We tried cancelling for every function as its visitor left, and took it back before it shipped: a function that saved
  its answer at the end would have stopped saving it. The price is up to 5 minutes of an answer nobody reads, which the
  key above spares a project.
- Pages the router keeps (decision 0148) and functions that take `(req, res)` are as they were. A deployment gets this at
  its next build, as the host is written beside it.

Changed 21 December 2026, once more: "the visitor's own origin" above was made by resolving the path they sent against the
app's address, as a link on its page is, and a path can name a host of its own. The two are now joined, never resolved,
for functions, for those beside a server and for a server's own `fetch` (decisions 0133, 0135): `request.url` is on the
app's own host whatever path was sent, and the app sees that path as it was sent. A target that is no path at all is
answered 400. A deployment gets this at its next build.
