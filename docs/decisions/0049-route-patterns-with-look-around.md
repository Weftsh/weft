# 0049: Route patterns are read with look-around, as JavaScript reads them

Date: 2026-12-03. Status: accepted.

## Question

Vercel compiles route sources to JavaScript regular expressions, which have look-ahead and look-behind. The
domain compiled them with `regex-lite`, which has neither. Two common configs fell through that gap: Next.js
writes its middleware's matcher with a negative look-ahead (`(?!_next/static|_next/image|favicon.ico)`), so the
route was left out and the middleware never ran (decision 0048 named it on the deploy); and a single-page app's
`vercel.json` sends every path but its API to its page with `/((?!api/).*)`, which failed to compile. Which
engine should read them, and what happens to a pattern none can read?

## Decision

- **`fancy-regex` reads every route pattern in the domain** (Build Output routes, `vercel.json`'s sources and
  their `has`/`missing` values). It is pure Rust with no I/O, adds look-around and back-references over the
  `regex` crate (already in the build), and hands plain patterns to `regex`'s own engine, so they match as fast
  as before. `architecture.json` lists it for the domain in place of `regex-lite`.
- **A pattern that backtracks without end gives up**, after fancy-regex's million steps, rather than holding a
  request: a visitor chooses the path. A route that gives up on a path does not match it, except a middleware
  route, which does (below).
- **Only what JavaScript's regular expressions have.** fancy-regex reads more, from Oniguruma and PCRE
  (conditionals, subroutine calls and recursion, backtracking verbs, `\K`, `\G`, the absent operator), and on some
  of those it panics as it matches or takes seconds to compile (found by fuzzing, decision 0117). A pattern that
  uses one is refused, naming what it uses, as one that cannot be read is (`crates/domain/src/deploy_regex.rs`).
- **A middleware route the router cannot read matches every path** instead of being left out: the middleware
  runs where its matcher may have meant to leave it off, rather than a page it guards being served without it.
  The deploy says so ("so its middleware runs on every path"). Any other route the router cannot read is still
  left out and named on the deploy.
- **Every pattern is matched against one spelling of the path.** (Changed 21 December 2026.) A visitor may write
  `/admin` as `/%61dmin`, `//admin`, `/x/../admin` or `/\admin`. Patterns were matched against the path as it was
  written and files found by decoded names, so the two could read one request differently. The domain's
  `CanonicalPath` is the path as a browser sends it: one slash between names, `.` and `..` resolved, what a browser
  writes as itself so written, every other byte as `%` and two upper-case digits. Redirects, rewrites, header rules, a
  build output's routes, middleware, files and functions all read that; what a pattern itself writes encoded
  (`%5Bid%5D`, `caf%c3%a9`) is read in the same spelling, and so is a character it matches as itself where a path writes
  it encoded: `^/100%$` matches `/100%`, whose one spelling is `/100%25` (22 December 2026). What a character class lists
  is matched as it is written, and a `%` whose digits the pattern matches itself (`%[0-9A-F]{2}`) is a byte's. A slash
  inside a name (`%2F`) stays part of the name. What a route captures is filled as the visitor wrote it, so `/tags/a%26b`
  into a query stays `a%26b`, and an app or a function is sent the visitor's own path, as on Vercel, but for its `.`,
  `..` and backslashes, resolved as the request comes in: an app may take `/admin/../x` for a page under `/admin`, past
  the rules in front of it, which read `/x`. `cleanUrls`' and
  `trailingSlash`' redirects lead to the canonical path, which starts with one slash, so each is on the site.

Checked by tests on the route Next.js 14 writes for a matcher (its pages call the middleware; `/_next/static/`
and `/favicon.ico` do not), on a look-behind with named captures, and on `/((?!api/).*)`; by the build output
and `vercel.json` features; and by hand on flow 27's `next-matcher` branch (docs/e2e.md).

## What this leaves for later

- JavaScript syntax fancy-regex reads differently, if a real config ever shows one (`\d` and `\w` are Unicode
  here and ASCII in JavaScript without the `u` flag; paths are mostly percent-encoded ASCII, where they agree).
