# 27. A build output with middleware

`$W projects create edge --repo acme/edge && $W deploy edge && ready edge`. Its build (in `repos.sh`) writes what
Next.js's adapter leaves: two prerendered pages (`/about` through an `overrides` entry), a Node function for
everything else, an edge function at `/api/edge`, and middleware on `/account`, `/old`, `/beta` and `/api`. The
deploy names both edge functions as run by Node. Through the router, `H=edge.weft.localhost`:

- `r $H /` is the prerendered home page (no middleware route matches it), and `r $H /about` the about page.
- `r $H /old -i`: 307 to `http://edge.weft.localhost/about`, the middleware's own redirect.
- `r $H /account -i`: 401 "sign in first". With `-H "Cookie: member=ada"`: 200 "rendered /account for ada", the
  name the middleware put in a request header, with its `set-cookie: seen=1` and `x-served-by: middleware` on
  the answer. `/account/x?y=1` keeps its query.
- `r $H /beta`: the about page, by the middleware's rewrite.
- `r $H /api/edge -H "Cookie: member=ada"`: "edge /api/edge member=ada". With `-H "x-member: admin" -H
  "x-weft-function: render"` instead: "edge /api/edge member=nobody": the router took the forged function name
  off, and the middleware's header replaced the forged one.

Then the branch `next-matcher`, whose middleware route is the matcher Next.js writes, with a negative
look-ahead (`(?!_next\/static|_next\/image|favicon.ico)`): `$W deploy edge --branch next-matcher`, `ready edge`,
and `$W promote edge <its id>`. The deploy names only the two edge functions (decision 0049). `/` and
`/_next/data/b1/account.json` carry `x-served-by: middleware`; `/_next/static/chunk.js` and `/favicon.ico` reach
the Node function without it, as "for a visitor"; `/account` is still 401 and `/old` still 307.

And a single-page app: a branch `spa` of `acme/site` whose `vercel.json` is `{ "outputDirectory": "public",
"rewrites": [{ "source": "/((?!api/).*)", "destination": "/index.html" }] }`, deployed as a project `spa` and
promoted. `/pricing`, `/deep/link` and `/apis` answer the page; `/api/users` is 404; `/photo.png` is the image.
A request sent the instant `weft promote` returned was a 404, and the next one the page: the router had not yet
heard of the new production host (flow 22 times that at 0.02 s).

The first run's `/about` reached the Node function: the build wrote `about.html` with no `overrides` entry, which
the Build Output API serves only at `/about.html`. The repository now has one, as Next.js writes.

Again on 9 December 2026, with the agent and router rebuilt after the fuzzer found patterns fancy-regex reads from
Oniguruma and PCRE (decision 0117): a folder holding only `.vercel/output` (`static/index.html`, and a `config.json`
whose first route's source is the fuzzer's, calling itself with `(?P>0)`, and whose second has a header condition
`(a)?(?(1)b|c)`), deployed with `weft deploy rxo225 --folder .`. The deploy went ready with two warnings, "left out,
as the router cannot read the pattern `^/P~~...` (it uses a subroutine call, which JavaScript's regular expressions
do not have)" and the same for the condition ("it uses a conditional"); `/`, `/h` with `x-a: ab`, `/Psourcespi` and
`/anything` answered the page in 7 to 9 ms each. A `vercel.json` rewrite whose source holds the other finding,
`/((?(5)LQp!T)*/x)`, was refused by the router ("this build cannot be served" with `reason="... it uses a conditional,
which JavaScript's regular expressions do not have"`), where before it compiled and the engine panicked as it matched; but
that deploy had gone ready and to production, and every request to it answered 503, the reason only in the router's
log. With the agent rebuilt again (a route the router could not compile now stops the deploy): `rx225` deployed a
good folder (`/go` rewritten to the about page) to production, then the folder with the conditional. That build
failed in seconds, and `weft deployments list rx225` showed it `failed` with "vercel.json: `/((?(5)LQp!T)*/x)`: it
uses a conditional, which JavaScript's regular expressions do not have", production still the good revision, and
`/` and `/go` still its pages. Last run 9 December 2026.

## Last run

- Date: 2026-12-09
- Flow: A build output with middleware: a redirect, a 401 without a member's cookie, a page given the member's name with the middleware's cookie, a rewrite to a prerendered page, an edge function, a visitor's forged header and function name overruled; the matcher Next.js writes, with a look-ahead, calling the middleware on pages and not on assets; a single-page app's `/((?!api/).*)`; a source that calls itself and a conditional left out and named; a vercel.json route the router cannot compile fails its deploy, production kept
- Result: Pass (decisions 0048, 0049, 0117)
