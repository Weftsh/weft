# 0154: A route's `env`: the project's variables it lists, filled where it sends a request

Date: 2026-12-09. Status: accepted.

## Question

A route can name environment variables to be filled in at run time: a vercel.json rewrite or redirect sends a request
to `$API_ORIGIN/:path*` with `"env": ["API_ORIGIN"]`, a build output route fills `$NAME` in its `dest` and its headers,
and a transform fills them in its `args`. Weft read none of them: a vercel.json rule's `env` was dropped, so `$NAME`
was asked for as written, and a build output route's `env` and a transform's were named on the deploy as not run
(decisions 0149 and 0150). The router holds no project variable; the agent keeps them beside each build, readable by
its user alone. What is filled, from what, and what reaches the router?

## What Vercel says

- Its config schema (the vercel CLI 50.44.0, read as text, never run): a route's `env` is "environment variable names
  that should be replaced at runtime in the destination or headers", up to 64 names of up to 256 characters each; a
  transform's is the same "in the args value"; a vercel.json rewrite's and redirect's, "in the destination". A header
  rule takes none. The CLI copies a vercel.json rule's `env` onto the route it becomes. `vercel dev` fills none of them.
- Its documentation and the projects that use it (found by web search): a variable is written `$NAME` and listed in
  `env`; a variable marked Sensitive is never filled; a name listed and not set is left as written.

## Decision

- **What is filled.** A vercel.json or platform.json rewrite's and redirect's destination, a build output route's `dest`
  and header values (a redirect's `Location` among them), and a transform's `args`: each `$NAME` it lists in its own
  `env`, and no other name. A transform fills only what it lists, and the route's list is not the transform's.
- **From what.** The variables the running app is given: the project's own for the deployment's environment, with its
  config's top-level `env` and Vercel's beneath them (decisions 0144 and 0139). A name listed and not set is left as
  written, as on Vercel.
- **One pass.** A variable is filled in the same pass as what the route captured, so neither a visitor's value nor a
  variable's is ever read for more names. What the route captured wins over a variable of the same name. Of two listed
  names where one begins the other, the longer is tried first.
- **What the router is handed.** The agent writes `<revision>.route-env.json` beside the build: only the names the
  revision's routes list, of what its app is given, readable by the agent's user alone (the router runs as that user),
  written whole before `<revision>.deploy.json`, which the router waits for, so its routes are never compiled without
  it. It is never packed into the build's archive, never sent to the team's bucket, never logged, and nothing filled
  from it is logged.
- **Where a filled destination leads.** (Changed 21 December 2026.) A rewrite's leads to a path from the app's root,
  unless the deploy itself begins it with `http://` or `https://`, in its own words or by a variable it lists; a
  redirect's leads off the site only where the deploy names the other place the same way. What a request brings
  (`:path*`, `$1`, a condition's value) says which page of the place, never which place (`weft_domain`'s `Filled`).
  The router joins an app's address to a path as parts (`OriginForm`), never as text. A rewrite written as neither a
  path nor an `http(s)` URL (`index.html`, `ftp://…`) is read as a path from the root, as on Vercel, with a warning:
  such a rewrite never reached the app, and stopping the deploy would take away the rest of it, which served. (Changed
  22 December 2026: a rewrite to another site is followed, where every one had been answered 502; see the end.)
- **What is not filled.** A name `$` cannot say (a letter or `_`, then letters, digits and `_`) is left out of the list
  with a warning on the deploy. A vercel.json rule's `env` that is not a list of names stops the deploy, as Vercel's
  schema would; a build output route's or transform's is named on the deploy and the route or transform followed
  without it.

## Consequences

- A vercel.json rewrite to `$API_ORIGIN/:path*` reaches the origin its project names per environment, and a build
  output's routes and transforms that fill variables run as on Vercel. Decision 0149's "what is not read" no longer
  holds for `env`, nor 0150's last consequence.
- Weft has no Sensitive flag: every project variable is sealed at rest, and any one a route lists is filled. A project
  chooses what reaches the router by what its routes list; a variable no route lists never leaves the agent's files.
- A revision built before this decision has no `route-env.json`, and its routes fill nothing, as before.
- Matched by Weft's tests at the route table and the build output's walk (what is filled, what is not, a visitor's
  value never read), at the config readers, at the agent (only the listed names, 0600), at the router (filled once
  the agent's file is there) and in both feature files.

## Why

- Handing the router every project variable would put each one in a second process's memory for no route's sake; the
  names a deploy's own config lists are the ones it asked to have filled, and the agent already keeps the values.
- One pass and listed names only are the same rules decisions 0150 to 0152 hold captures to: nothing a visitor sends
  can make a route read a variable it did not list.

## Changed 22 December 2026: a rewrite to another site is followed

The router answered 502 to every rewrite whose destination is a whole address, this decision's own `$API_ORIGIN/:path*`
among them, and the deploy said nothing of it. It now asks the site there, as Vercel does:

- **As the visitor.** With their method, body, headers and cookies, and what they asked here in the `X-Forwarded-*`
  headers, under the site's own `Host`. Their query goes over the destination's, as for any rewrite. The answer is
  streamed back as it is, its own redirects and cookies included, and is never kept. A static deployment, which answers
  nothing but GET and HEAD itself, sends any method on.
- **Not in Weft's name.** Who signed in, which app called, which job this is, and what a proxy in front of the server
  says are for the app's own code, and none of them is sent. The app is not woken: it has no part in the answer.
- **At a public address only** (`weft_domain::is_public`), whoever names the site, the deploy or a variable: a name is
  resolved once and the connection goes to the address that was judged. This server's own addresses are public too, and
  every app's port answers there to this server alone (decision 0076), so they are asked at the router's own ports and
  no other: an app may lead to another beside it by its name.
- **Whose host it is.** A destination names its host whole, or its end: `https://:team.example.com/` is a name under the
  deploy's domain. Where a visitor's part follows a whole host (`https://api.example.com$1`), it is a path there,
  whatever it begins with. A host the request finishes (`https://www.:domain/`) is a redirect's alone, which the
  visitor's own browser follows: a rewrite to one is a path of the app's own.
- **What is said when it fails.** The answer says which it was: a private address or this server's own, a site not
  reached and why (its name, its certificate, the connection), 504 for one that had not begun to answer after two
  minutes, 508 for one that leads back here, which each router of Weft's marks in `CDN-Loop` and sends on five times at
  most. The router's log says the same beside the path asked for. Neither names the address, which a variable may hold.

Weighed and not taken: a list of sites a deploy may ask, as remote images have. The destination is the deploy's own
already, and a visitor can name no other. Held at `Filled` (whose host it is), at `Origins` (the addresses) and at the
router (`elsewhere_tests.rs`: what the site is asked, what it is never told, each failure, a loop).
