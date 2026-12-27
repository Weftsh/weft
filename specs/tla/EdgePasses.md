# `EdgePasses.tla`

## What it models

One plain request at the routers of a team's servers (decisions 0086 and 0167; `to_pass` in `bins/router/src/edge.rs`),
sent by a visitor or by an app on one of them, which calls from that server's address as its router does: each router
passing it on by its own table, over the channel between routers or over plain HTTP, while the app moves, keys are said
and each table is read late

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgePassesMC` (276,390 of them: three servers with keys, one
move), of `EdgePassesOneMC` (550: one key between two servers) and of `EdgePassesNoneMC` (1,164: three with none). Three
naive versions must break: taking every request from a server's address for its router's, taking it for an app's once
that server's key is listed though this router has none, and always taking it for an app's

## What `EdgePasses` claims

- `NeverPassedOnAgain`: a request a router passed on over the channel, or from or to a server whose router has said no
  key, is passed on no further. `EdgePassesOneMC.must-fail-listed.cfg` goes by the sender's key alone: a router with none
  sends back what it was passed. `EdgePassesNoneMC.must-fail-never.cfg` never goes by the address.
- `NeverRound`: no router passes the same request on twice, whatever the tables say. One passed on over plain HTTP by a
  router whose table is behind, and lacks the next one's key, may be passed on once more.
- `AnsweredWhereItRuns`: once every router has said its key and every table is the newest, a request is answered where
  its app runs, whoever sent it. `EdgePassesMC.must-fail-address.cfg` is what the router did: an app's call from an edge
  server is answered by a router that does not run the app it asks for.
- `Ends`: every request is answered. Checked in the two small models; in `EdgePassesMC`, `NeverRound` bounds it.

`two_routers_whose_tables_each_name_the_other_do_not_send_a_plain_request_round` (`bins/router/src/edge_apps_tests.rs`)
holds the routers to it. Not modelled: a server whose address the tables do not list as forwarding there, and an
authority's challenge, which routers ask one another for over plain HTTP always: one from an edge server's address is
answered, never passed on, held by
`answers_a_challenge_another_edge_servers_router_asks_for_whosever_turn_it_is` in the same file.
