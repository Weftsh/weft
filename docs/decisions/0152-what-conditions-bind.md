# 0152: What a route's conditions capture fills its destination and headers

Date: 2026-12-08. Status: accepted.

## Question

A route's `has` conditions (vercel.json's rewrites, redirects and headers, and a build output's routes, decisions 0150
and 0151) can capture parts of the request for the route to use: Vercel's docs show a value's named group,
`"value": "(?<paramName>.*)"`, used in the destination as `:paramName`. Weft filled a build output's `$name` from a
value's named groups, and nothing else: in vercel.json, a destination's `:name` took only the source's segments, and a
header rule's names and values were never filled at all. Which parts of a request does a condition capture, under
which name, and where are they filled in?

## What Vercel says

The vercel CLI (50.44.0, its routes code, unpacked and read as text, never run) turns vercel.json's rules into routes:

- `collectHasSegments` names what a rule's `has` items capture: a key given no value, under the key's name; every named
  group of a value's pattern (a string, or an object's `re`); and `host`, for a host item with a pattern. `missing`
  captures nothing.
- `replaceSegments` compiles `:name` in a rewrite's or redirect's destination (its path, host, hash and query values)
  to `$name` for those, over a source segment of the same name, and to `$1`… for the source's own segments.
- `convertHeaders` does the same to a header's name and value when they hold a `:`, but only for a rule whose source
  has named segments or whose `has` captures anything.

Next.js's own `matchHas`, which Vercel's routes follow, binds a key given no value to its value, a named group to what it
matched, and `host` to the host a pattern matched; a later condition's name replaces an earlier one's.

## Decision

- **What a condition binds.** A `has` condition that holds binds: a key given no value (no pattern, no tests), its value,
  under its name when the name is letters, digits and `_` (what a destination can say after `:` or `$`); a host matched
  by a pattern, the host, as `host`; and every named group its pattern matched, which wins over either of those of the
  same name. A key given tests and no pattern binds nothing, nor does a host given only tests. Of a key the request
  holds more than once, the value that held is bound.
- **Escaped where it would change a URL.** A query parameter's value is bound escaped as one (everything but letters,
  digits and `-._~`), as Next.js formats a destination's query, so a value a visitor sends (`&`, `#`, a decoded CR or LF)
  cannot end the part it is filled into. A header's or cookie's value and the host are bound as the request holds them.
- **Where it is filled.** In vercel.json (and platform.json), `:name` in a rewrite's or redirect's destination, over a
  source segment of the same name, and in a header rule's names and values once the rule captures anything by name (a
  source segment, or a condition's binding), as Vercel compiles them. In a build output's routes, `$name` wherever the
  route's source groups fill. A later condition's binding replaces an earlier one's.
- **Filled once.** Everything is filled in one pass, so what a visitor's value brings in (`:name`, `$1`) is never read
  for more names.

## Consequences

- vercel.json rules that send a visitor somewhere chosen by their cookie, header, query parameter or host
  (`/teams/:team/...` for a `team` cookie, `/docs/v:major` for a version header) work as on Vercel, and header rules can
  say what the request carried.
- A build output's routes fill `$name` from a key given no value and `$host` too, and a query parameter's named group is
  now filled escaped, where before it was filled decoded.
- A redirect's `Location` cannot be given a line break by a visitor through a bound query value; a header's and cookie's
  value cannot hold one, as HTTP refuses them.
- A rewrite's unused parameters added to its destination's query are a step of their own (decision 0153).

## Why

- The names a condition binds are the ones Vercel's own conversion collects, and the precedence the one Next.js's
  matching uses; following both keeps a project's routes meaning what they mean on Vercel.
- Escaping a query value as it is bound is the one place a bound value could otherwise change the shape of the URL it is
  filled into; values from headers, cookies and the host cannot hold the characters that would.
