# `PrerenderCache.tla`

## What it models

A build output's prerendered functions cached by the router (decision 0148; `bins/router/src/prerender.rs`): visitors
asking for a page and its page data, which share a group, each rendered while they wait when it has no entry, or
answered stale and rendered again behind them; the app asking for a revalidation after changing its data, answered once
the render is stored; the app's data changing and time passing

## What was checked

**Yes**, every CI run that touches a spec: every state of `PrerenderCacheMC` (132,126 of them: two keys of one group,
the data changing twice, two revalidations, the clock to three), with liveness. Three naive designs must break: every
request starting a render, a revalidation answered by a render already on its way, and a render a group mark started
marking the group again

## What `PrerenderCache` claims

- `OneRenderAtATime`: a key is rendered once at a time, however many visitors ask for it: a crowd that finds a page
  missing or stale renders it once.
- `NeverOlder` (a property of every step): a stored entry is never replaced by one that saw older data.
- `RevalidationShowsTheChange`: once the app is answered that a revalidation is done, visitors are answered with data at
  least as new as the app had when it asked.
- `EventuallyQuiet`: once time and the app stand still, rendering stops: a page and its page data do not keep marking
  each other stale.

The router holds a lock per key while a render it will store runs: a visitor who finds the key missing waits for it,
one who finds it stale is answered with what is stored and starts no second render, and a revalidation waits for the
lock and then renders, so what it stores was read after it asked. A render started because its key expired, or because
the app asked, marks the rest of its group stale; one a group mark started marks nothing.
`PrerenderCacheMC.must-fail-unlocked.cfg` starts a render for every request: a crowd renders a missing page many times.
`PrerenderCacheMC.must-fail-skipping.cfg` answers a revalidation with the render already on its way, which read the data
before the app changed it. `PrerenderCacheMC.must-fail-pingpong.cfg` has a render a group mark started mark the group
again: a page and its data keep rendering each other. Not modelled: what a render answers (a status the router does not
keep leaves the stored entry as it was, which only keeps `NeverOlder`), and a router restarting, which forgets its locks
and its marks: each entry then keeps its own expiration.
