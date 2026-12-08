# 0151: vercel.json's conditions are judged as a build output's

Date: 2026-12-08. Status: accepted.

## Question

vercel.json's rewrites, redirects and headers may say what a request must hold for them to apply (`has`) and what it
must not (`missing`), in the same schema as a build output's routes (decision 0150): a host, a header, a cookie or a
query parameter, with a value that is a regular expression or an object of tests (`eq`, `neq`, `inc`, `ninc`, `pre`,
`suf`, `re`, `gt`, `gte`, `lt`, `lte`). Weft read vercel.json's conditions with its own, older reading, which differed
from a build output's in three ways:

- A value written as an object of tests was dropped, so the condition asked only that the key be there. A rewrite for
  `{"type": "cookie", "key": "role", "value": {"eq": "admin"}}` sent a visitor with `role=guest` where only admins were
  meant to go, and a redirect `missing` that cookie for admins sent admins away too.
- A pattern that gave up on a value (its backtracking limit, on a value a visitor chose) counted as a miss. Under
  `missing`, a miss means the route applies, so a visitor could make such a route apply by sending a value built to
  exhaust its pattern.
- A query parameter was found by its name as sent, not decoded, so `?a%20b=` did not hold a condition on `a b`.

How should Weft read and judge them?

## What Vercel says

The schema is the vercel CLI's (50.44.0, its routes code, unpacked and read as text, never run), `hasSchema`: the same
for vercel.json's rewrites, redirects and headers as for a build output's routes. vercel.json's routes become a build
output's (`convertRewrites`, `convertRedirects` and `convertHeaders` copy `has` and `missing` across as they are, with a
header's key lowercased), so Vercel judges them as it judges any route.

## Decision

- **One reading.** vercel.json's conditions (and platform.json's, said the same way) are read by the code that reads a
  build output's: a string value is a pattern, an object is tests with `re` a pattern among them. A condition that cannot
  be read (a type Vercel does not name, a header, cookie or query with no key, a host with no value, a test Vercel does
  not name, a test of the wrong kind) fails the deploy and names where it is, as Vercel's schema check does. platform.json's
  published schema takes the same objects.
- **One judgement.** The route table judges a condition with the same check a build output's walk uses (decision 0150):
  every test passes and the pattern matches the whole value; of a key the request has more than once, any value will
  do; the host's tests compare in any case; a query parameter is found by its decoded name and its value decoded; a
  header by its name in any case; a cookie by its exact name.
- **What it cannot judge never applies a route.** A pattern that gives up on every value it could have matched leaves
  the route out, under `has` and under `missing` alike.
- A deploy file written before this keeps working: a condition's tests are a new, optional field beside its pattern, and
  a condition that has none is judged as before, but for the two cases above.

## Consequences

- A rewrite, redirect or header rule guarded by a tested value applies only to the requests that pass the test, as on
  Vercel.
- A vercel.json whose condition Weft cannot read no longer deploys with the condition left out; it fails, as it does on
  Vercel.
- What a condition's named groups, keys and host fill in a vercel.json destination is decision 0152; a rewrite's
  parameters added to its destination's query are a step of their own.

## Why

- The two readings described the same schema, and only one of them followed it. Keeping one reading and one check means
  a fix to either reaches both.
- A condition that guards a route is the deploy's word on who the route is for. Reading it as weaker than it is (any
  value for `eq`), or letting a value nobody can judge count as absent, sends a visitor where the deploy did not mean
  them to go; refusing to apply the route keeps it to its word.
