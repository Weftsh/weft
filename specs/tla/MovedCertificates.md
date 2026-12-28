# `MovedCertificates.tla`

## What it models

Which server a visitor of a moving app is led to, so that none arrives where there is no certificate (decisions 0071 and
0086; the lead is `crates/application/src/moves_led.rs`, which a property test holds to this over any order of the two
servers' words, their silence and the time; the edge address and the names lead by it,
`crates/application/src/names.rs`): the switch and the lead (`led_at`) as two steps, the edge address at any of the
three servers or no edge and Weft's names instead, each router acting on a table it read earlier, a names pass reading,
publishing and recording, the DNS provider refusing the change for a while, resolvers keeping the old answer, the old
server's agent going quiet and coming back while its router serves on, that server dying, its word on its certificates
naming none of an app it is handing over, 24 hours passing, and an authority that refuses for as long as it likes, whose
challenge goes from router to router

## What was checked

**Yes**, every CI run that touches a spec: every state of `MovedCertificatesMC` (154,164 of them: one app, one move),
with liveness. Ten naive versions must break: leading to where the app is placed, a holder that answers for an app only
arriving there, forwarding that ends by the names' move alone, a dead server that leads on, a move with no limit, a
names pass that records by a lead it read after it had published, one that records names the provider refused to move, a
new server that passes a challenge back, a lead by a word that says nothing of the app, and a new server told the old
one's key only from the switch

## What `MovedCertificates` claims

- `EndsWhereCertified`: while the old server's agent has never gone quiet and the 24 hours are not over, a visitor's TLS
  ends at a server with a certificate for the app. `MovedCertificatesMC.must-fail-placed.cfg` leads visitors to where the
  app is placed: from the switch they are refused at a new server that has only begun to ask for its certificate.
  `MovedCertificatesMC.must-fail-holder.cfg` has a new server that holds the edge address answer from the booking on.
  `MovedCertificatesMC.must-fail-unnamed.cfg` leads by a word of the old server that names nothing of the app, as its last
  one before the switch does.
- `NoneRefused`: no visitor is refused because no server on the way knows the app any more. In
  `MovedCertificatesMC.must-fail-ended.cfg` the ten minutes run from the names' move alone, which a pass records though
  the move is not led: the old server forgets the app while visitors are still led there.
  `MovedCertificatesMC.must-fail-reread.cfg` records that the names have moved by a lead it reads after it has published
  the old address: the ten minutes pass with the names still at the old server.
  `a_pass_records_nothing_for_a_move_led_while_it_runs_and_the_next_one_does`
  (`crates/application/src/names_moves_tests.rs`) holds the names pass to it.
  `MovedCertificatesMC.must-fail-kept.cfg` records that the names have moved though the DNS provider refused to change
  them: the ten minutes pass in the same way.
  `a_move_is_not_recorded_as_followed_while_the_dns_refuses_to_take_the_apps_name_from_the_server_it_leaves`, in the same
  file, holds the names pass to it.
  `MovedCertificatesMC.must-fail-unlisted.cfg` is the control plane as it was until 24 December 2026: the new server's
  table listed the old one's key from the switch on, so an old server that read the switch first sent visitors on to a
  router that refused it. `the_server_an_app_moves_to_takes_what_the_old_one_sends_on_from_the_booking_until_the_move_is_over`
  (`bins/control-plane/src/http/moves_forwarded_tests.rs`) holds the table to it.
- `NeverPassedTwice`: no server is passed the same challenge by another twice, so none goes round. In
  `MovedCertificatesMC.must-fail-bounced.cfg` the new server passes one it cannot answer back to the old one.
- `MoveEnds`: a move ends, whatever the authority does, if its 24 hours pass while it waits and the
  DNS provider takes the change of the names in the end.
  `MovedCertificatesMC.must-fail-endless.cfg` has no limit, and an authority that always refuses keeps it for good.
- `CertificateComes`: an authority that answers in the end has given the new server its certificate, though the 24 hours
  never pass: the old server passes the challenge on.
- `DeadLeadsNobody`: nobody goes on being led to an old server that died, though the 24 hours never pass.
  `MovedCertificatesMC.must-fail-quiet.cfg` waits for them.

Each broken version is checked against the one claim it is there for.

`the_holder_leads_an_app_that_moves_where_the_model_does_at_every_step`
(`bins/control-plane/src/http/routing_edge_moves_tests.rs`) holds the holder's table to `HolderLeads`, and
`bins/router/src/edge_moves_tests.rs` holds the routers to where a visitor and a challenge end. That file also has what
the model leaves out: with no channel between the two routers, the new server never passes back a connection the old one
opened to send a visitor's request on. One for an app that does not come to the holder is passed to the server it came
from, which runs that app (`bins/router/src/edge_tests.rs`).

An app its team stopped passes its challenges on as a running one does, by the same steps (`PassedTo`): a moved app's
names stay where they lead (decision 1829), so the old server passes one on to the new, which passes none back. Its host
has no route, and keeps of it what this model reads (`StoppedChallenges`). A spread, which this does not model, is ended by
the stop (`end_unrouted_spreads`, `crates/application/src/moving_spreads.rs`): its names stay only until it has ended and
left.
`every_server_passes_a_stopped_apps_challenges_where_it_passed_them_while_the_app_ran`
(`bins/control-plane/src/http/routing_stopped_tests.rs`) holds the table to it, and
`a_challenge_gets_the_answer_of_the_server_that_asked_for_the_certificate` (`bins/router/src/serve_stopped_tests.rs`)
the routers.

Two things do not hold, and are not claimed. A new server that holds the edge address gets a challenge twice while the
move is not led: from outside, as the holder, and then from the old server. It is answered or ends there. And an old
server whose agent alone is cut off is led away from while its router still serves, so a visitor may be refused until the
new server has its certificate. Asking that router first, as a failover does, would be worse: its table may be from before
the switch, and then it holds every visitor and passes no challenge on until the 24 hours are over.

Not modelled: the steps before the switch, a cancelled move, and the new server's start and death, which are `Moves`'s;
the times between refused orders (`CertificateOrders`, and `EdgeCertificates` of #479); the edge address moving at the same
time; names passes that cross (`Names`); wildcards and renewals; a holder cut off from the control plane for longer than
ten minutes; a custom domain on the old server's own address; routers with no channel between them; and an old server that
says nothing of a certificate, whose move is led at its switch.
