# 0148: A build output's prerendered functions, cached as Vercel caches them

Date: 2026-12-08. Status: accepted.

## Question

The Build Output API (decision 0023) marks a function as prerendered with a `<path>.prerender-config.json` beside its
`<path>.func`. That is how Vercel runs Incremental Static Regeneration for every framework that writes a build
output: SvelteKit's and Astro's `isr`, Nuxt's `routeRules`, Gatsby's deferred pages (decision 0147), and any builder
of its own. Vercel keeps what such a function answers and serves it again until it expires. Weft ran the function on
every request and said so in a warning ("not cached yet", decision 0106's last line). A page meant to be rendered once
every ten minutes was rendered for every visitor. What does the router keep, for how long, and who may skip it?

## What Vercel does

From `@vercel/build-utils`' `Prerender`, the Vercel CLI's `writeBuildResult` (which writes the file from it), and the
builders that make one (`@vercel/next`, `@vercel/gatsby-plugin-vercel-builder`):

- **`expiration`**: the seconds a kept answer stays fresh (`s-maxage`), or `false` for never. **`staleExpiration`**: the
  seconds after which a stale answer is no longer served (`stale-while-revalidate` added to `s-maxage`).
- **`fallback`**: a file kept beside the config (`<path>.prerender-fallback.<ext>`). The CLI writes it as an object
  whose `fsPath` names it; a hand-written config names it as a string. It is the answer before any render, sent with
  **`initialStatus`** and **`initialHeaders`**.
- **`allowQuery`**: the query parameters an answer is kept by. Listed: only those. Empty: none. Absent: the whole
  query. **`passQuery`**: the function is given the query (only the allowed parameters when `allowQuery` is set);
  otherwise it is given none. **`allowHeader`**: the request headers the function is given (Next.js lists the few it
  reads); absent, all.
- **`bypassToken`**: a cookie `__prerender_bypass` equal to it skips the cache (draft mode). A request with
  `x-prerender-revalidate` equal to it renders the answer again now (on-demand revalidation).
- **`group`**: prerenders that are invalidated together. Next.js puts a page and its data in one group; Gatsby puts a
  deferred page's HTML and its `page-data.json` in one, with `expiration: 600`.
- Answers carry `x-vercel-cache`: `HIT`, `STALE`, `MISS`, `PRERENDER` (the fallback), `BYPASS` or `REVALIDATED`.

## Decision

- **What is kept.** The router keeps the answers to `GET` and `HEAD` requests of a function that has a prerender
  config. It keeps one answer per function, per path, per *query key* (the allowed parameters, or the whole query
  when `allowQuery` is absent, sorted by name) and, since 22 December 2026, per host (see the end). The status must be one a page keeps: 200, a redirect (301, 302, 303,
  307, 308), 404 or 410. Any other status is answered and not kept, and an older answer stays. `Set-Cookie` is never
  kept.
- **The query a route adds.** A route's destination may carry a query: SvelteKit's adapter (7.0.5) routes every page
  of an ISR route to one function as `dest: "/blog/[slug]?__pathname=$1"`, with `__pathname` in `allowQuery`. The
  router merges a destination's query under the visitor's, as Vercel merges them (`vercel dev` keeps the visitor's
  value of a parameter both name, and an earlier destination's over a later one's), and the function and its query key
  both see the merged query. Without it, every page of such a route would be one kept answer.
- **How the function is called.** For a render that is kept, the function is given the allowed query only when
  `passQuery` says so, and only the `allowHeader` headers when that is set (and always `Host`). It is never given
  `Accept-Encoding`, so a kept answer is never compressed for one visitor and served to another who cannot read it.
  Changed 21 December 2026: nor what a visitor's `Connection` header names. One that named `x-weft-function` had the
  function host answer 404, which was kept for everyone (decision 0223). Nor, unless `allowHeader` names them, who signed
  in (`x-weft-identity`) or which app called (`x-weft-caller`): what is rendered for one person is kept for everyone.
- **What it is rendered from is what it is kept by.** (Changed 22 December 2026.) A render that is kept is given its
  key: the path in the one spelling every rule reads (decision 0049) and, with `passQuery`, the query key itself,
  those of one name in the order they came. It was kept by the function and its query alone, and rendered with the path
  as the first visitor wrote it. A path with a slash at its end is another path, whose answer may be a redirect. The
  adapters written for Vercel carry the visitor's path in the query, but a function may read it from the request, so
  Weft goes on giving it there: a function many paths lead to is rendered once for each. The headers a render is given
  are its key too: see the end.
- **When it is fresh.** An answer is fresh for `expiration` seconds from when its render started, and forever when
  `expiration` is `false`. A stale one is answered as it is (`STALE`) and rendered again behind it. Past
  `staleExpiration`, it is rendered again while the visitor waits. With no answer kept, the fallback is the first one,
  as of when the build was kept on the server (`PRERENDER`). With no fallback either, the visitor waits for the render
  (`MISS`). Kept answers say their `Age`.
- **One render of a key at a time** (`specs/tla/PrerenderCache.tla`). The router holds a lock per key while a render
  it will keep runs. A crowd that finds a page missing renders it once. A visitor who finds it stale starts no second
  render. A revalidation waits for the lock and then renders, so what it keeps was read after it asked.
- **Who skips it.** A `__prerender_bypass` cookie equal to the token reaches the function, and its answer is not kept
  (`BYPASS`). An `x-prerender-revalidate` header equal to the token renders the answer again and keeps it
  (`REVALIDATED`). Both are compared with the token in constant time. A config with no token lets nobody skip.
- **Groups.** A render that ran because its answer expired, or because the app asked, marks stale the answers of the
  other functions in its group with the same query key, and its own at any other path (22 December 2026): those of its
  own host where its answer expired, and of every host where the app asked. A render
  that a mark started marks nothing, so a page and its data never keep rendering each other (the model's
  `EventuallyQuiet`).
- **Where it lives.** Answers are kept at `<data>/page-cache/<project>/<revision>/`, one file each, named by its key's
  digests (one a release before 22 December 2026 named is removed: no key finds it), no header's value among them: a
  line of JSON (the key, status,
  headers, when its render started), then the body. Each is written to a new file and renamed into place. A revision
  keeps at most 10,000 answers and 512 MB of them, none over 8 MB. Past that, answers are served and not kept, and the
  router's log says so once. Through the agent, the team's bucket keeps them under `isr/<project>/<revision>/router/`,
  by decision 0106's rules, so an app that moves keeps its rendered pages.
- The deploy no longer warns "not cached yet". It warns about the keys of a config Weft does not apply
  (`experimentalBypassFor`, `chain`, `onMiss`, `partialFallback`, `experimentalStreamingLambdaPath`), each by name.

## Where Weft differs

- A fallback's age is counted from when the build was kept on the server, not from the deploy on Vercel's network.
  Within one deploy the two are minutes apart.
- A group mark reaches only the other functions' answers with the same query key. A SvelteKit or Astro site serves
  every page from one function, kept by a query parameter, and is not marked page by page. Vercel does not publish
  how far a group reaches, and this way no page is rendered again for another's sake.
- The cache is one server's: an app's replicas run on one server (decision 0035), and a move carries the cache through
  the bucket.
- SvelteKit's adapter also deletes a `__pathname` the visitor sends, with a route's `transforms`. Until Weft applied
  them, a visitor's `__pathname` won, and the page it named was rendered and kept under the key that named it: a link
  made that way showed that page under another page's address. Decision 0149 applies them, so it no longer does.

## Why

- It is what a site on Vercel gets: a deferred or ISR page renders once per period, not once per visitor, and keeps
  answering while it renders again. Without it a site that relies on ISR for load (a catalogue, a blog with thousands
  of pages) does far more work on Weft than on Vercel.
- Keeping the answer at the router rather than in the app's function host means a kept page is answered without
  waking a frozen app (decision 0028). Only a stale page wakes it, to render again behind the answer.
- The bounds keep a visitor from filling the server's disk with query strings that each make a new key.

## Not yet

- Answers are not pruned from the team's bucket when their revision is no longer routed (decision 0106). On the server
  they go when its disk runs short, as a revision's optimised images do (Changed 22 December 2026, decision 0185).
- Next.js's `x-prerender-revalidate-if-generated`, which revalidates only what was rendered before, is not read. Next.js
  runs as its own server on Weft (decision 0075), where its own cache does this.

Changed 21 December 2026: the router keeps no answer that was cut off, but the function host never cut one off when a
function failed half way. It added a line of its own and ended the answer as a whole one, so half a page was kept, for as
long as its `expiration` says or until the next deploy. An answer that has begun is now cut off where it failed, in the
function host and in the server host. One that had not begun is answered 500, and one the function had already ended is
left as it is. A deployment gets this at its next build, and a page kept broken before that stays until it expires.

## Changed 22 December 2026: a page for each host, and nothing of the first visitor in it

A kept render was given the headers of whoever asked first, their `Host` among them, and was kept by none of them. An app
that serves a page for each of its names had one name's page answered at another, and a function that reads the
language, a cookie or an address wrote the first visitor's into the page everyone was sent.

- **The host is in the key**, not one steady host of the project's for every render. Vercel documents its cache as kept by the host,
  and the adapters' functions read it: SvelteKit's `url`, Astro's `Astro.url` and Nuxt's `useRequestURL` are made of it,
  for canonical links, sitemaps and sites that serve a tenant at each name. One steady host would be simpler, and would
  render every tenant's page as one tenant's, for good. A project of two names that show the same renders each page
  twice, once at each.
- **What a kept render is told** (`bins/router/src/kept_head.rs`): the host, the scheme and the port asked for; what the
  build itself says on the request, by a route's transform or its middleware; and each header `allowHeader` names. All
  of it is in the key, so no two requests a function could tell apart share an answer. Of the visitor it is told
  nothing else: not a cookie, `Authorization`, `Accept-Language`, `Referer`, their address or a header of their own.
  `Accept` is a browser's for a page and `User-Agent` is nobody's (`weft-prerender`), the same for every render. Vercel
  gives such a function the first visitor's headers where the build lists none; that is the one thing here Weft does
  not do as Vercel does.
- **A build that needs a header lists it.** `allowHeader: ["Accept-Language"]` has a page rendered for each language
  asked for, where the first one's was every visitor's. Middleware that sets a header of its own on every request (a
  random id) has a page rendered for each, unless `allowHeader` leaves it out: `[]` lists none.
- **What is one visitor's is not kept.** Where `allowHeader` names who signed in or which app called, and somebody did,
  the function answers them itself (`BYPASS`). So it does for a host written with a port visitors do not come to the
  router by, which anyone could make up by the thousand.
- **An uptime check has nothing rendered** (decision 0055). It is sent the page that is kept, stale or not, or told how the
  app stands. One that found no page had what the router says of an app asleep kept as the page.
- **A revalidation is for the page, at every host.** An app asks by the one name it knows. What is kept of the page at the
  others is removed, a render of it on its way there is not kept, and its fallback no longer stands there: the next
  visitor waits for the page as it is now. A render's turn lasts until its page is written, on a thread of its own, so
  this holds for one whose visitor has left meanwhile. Two askings at once, at two hosts, are modelled in
  `specs/tla/PrerenderHosts.tla`.
- **At the next deploy or restart**, pages kept before this are rendered again.

What was held before this and still is: `Set-Cookie` is never kept; `Accept-Encoding` and what `Connection` names never
reach a render; who signed in reaches one only where `allowHeader` names it.
