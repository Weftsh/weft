# 0153: A rewrite's query: the parameters its destination does not use, and the visitor's over the destination's

Date: 2026-12-09. Status: accepted.

## Question

A vercel.json rewrite sends a request to another path in the same deploy (`/blog/:slug` to `/post.html`, `/find` to
`/api/search?mode=fast`). Weft filled the destination's `:name` from the source's segments and the rule's conditions
(decision 0152), then asked for exactly that destination: a parameter the destination did not say was lost, and a
destination with a query of its own dropped the visitor's whole query when it went to the app, or put its own values
over the visitor's when it went to a function in `api/`. What does the destination asked for carry in its query?

## What Vercel says

The vercel CLI (50.44.0, its routes code and `vercel dev`'s router, unpacked and read as text, never run):

- `replaceSegments` reads the names a rewrite's destination says as path parameters (`:name`) in its path, host and
  fragment. When it says none of the rule's parameters (the source's named segments and what its `has` conditions bind),
  each parameter its query does not already name is added to the query as `name=<its value>`. A redirect adds nothing.
- `vercel dev`'s router then puts the visitor's query over the destination's (`Object.assign(destQuery, reqQuery)`): a
  parameter both name keeps the visitor's value, and the destination's other parameters stay.
- A request carries no fragment: a rewrite's destination is asked for without one.

## Decision

- **The parameters it does not use.** A rewrite (vercel.json's or platform.json's) whose destination's path, host and
  fragment say none of its parameters has each of them its query does not name added, as `name=:name`, filled as the
  rest of the destination is (escaped where decision 0152 escapes). An unnamed segment (`(.*)`) is not a parameter. A
  redirect is left as it was.
- **The visitor's query over the destination's.** To the app or the build's files, the destination's query with the
  visitor's over it: a parameter both name keeps the visitor's value, and the visitor's parameters come after the
  destination's others. To a function in `api/`, the same, and a dynamic segment the function's file names (`[id]`)
  still wins, as decision 0135 has it.
- **No fragment.** The destination is read for names with its fragment, then asked for without it, so a visitor's query
  never lands after a `#` it would be cut at.

## Consequences

- A rewrite such as `/blog/:slug` to `/post.html` hands the page `?slug=hello` as on Vercel, and a function or app behind
  `/find` to `/api/search?mode=fast` hears `?mode=slow` when the visitor asks for it.
- A destination with a query no longer throws the visitor's query away on its way to the app.
- Matched by Weft's tests at the route table (which parameters are added, the fragment left out) and at the router (the
  app hears the visitor's query over the destination's).

## Why

- The parameters added are the ones Vercel's own conversion adds, under the same rule (none once the destination says
  one), so a project's rewrites ask for what they ask for on Vercel.
- The visitor-over-destination order is `vercel dev`'s, the one implementation of Vercel's routing that can be read;
  Next.js's own rewrites put the destination's values first, but a vercel.json rewrite is Vercel's, not Next.js's.
