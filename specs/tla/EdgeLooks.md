# `EdgeLooks.tla`

## What it models

One visitor's request at the router of the server that holds the edge address, which looks at its routing table for
whether to pass the host on, then for the host's route, and again while it holds the request of an app that moves, and
which signs what it passes on with the key a table lists for the server it goes to (decisions 0071, 0086 and 0167;
`match_route` in `bins/router/src/matching.rs`, `Peer` in `peers.rs`), while the agent writes one table after another
between any two looks

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgeLooksMC` (36 of them). Three naive versions must break:
telling a request whose route is gone that there is no app, looking for a pass once more in whatever table is the newest
by then, and looking for the chosen server's key there

## What `EdgeLooks` claims

- `NeverNotFound`: a visitor of an app that is deployed all along is never told that no app is. Every table names the
  host once, as a route or as passed on, but two looks may be at two tables. `EdgeLooksMC.must-fail-twice.cfg` is what
  the router did: it looked for a pass while the app was still here, for the route once the app was passed on, and found
  neither. `EdgeLooksMC.must-fail-again.cfg` then looks for the pass once more, and the app may be back by then. So a
  look for the route that finds none takes the pass from that same table.
- `NeverClosed`: no visitor's connection is closed because the router lacks the key of the server it chose. A table lists
  the keys of the servers it names and of no others. `EdgeLooksMC.must-fail-keyless.cfg` is what the router did: it chose
  the server an app was leaving by one table and looked for its key in the next, which led visitors to the new server and
  listed the old one's no more. So a server's key is taken with its address, from the table that names it.
- `Answered`: every request is answered, a held one at the latest when its wait is over.

`bins/router/src/edge_looks_tests.rs` holds the router to it: `passes_a_request_on_by_the_table_that_no_longer_has_its_route`,
and the four whose names end in `whatever_the_table_says_by_then`.
