# `Spreads.tla`

## What it models

A busy production served from several of a team's servers (decision 0178): a control plane spreading the app from its
home to other servers and ending spreads, deciding on what it read and applying later, each spread starting, serving,
leaving and gone, while a server drains, any one server dies and the failover moves a dead home, a deploy lands, an
authority gives each server the app's certificates when it likes or never, and a request reaches a server by stale names
and is passed on by routers acting on stale tables

## What was checked

**Yes**, every CI run that touches a spec: every state of `SpreadsMC` (371,794 of them: one plane, an app homed on one
of three servers, one request, three changes), with every request ending and the app settling where the store says.
Seven naive versions must break: a store that does not check the chosen server again, a spread that serves without the
certificates its home has, a spread gone with no leaving, one gone while a name or a router may still send to it, a
drain that leaves spreads serving, a failover that keeps the spread on the new home, and a router that sends on a
request sent to it

## What `Spreads` claims

- `HomeNeverSpread`: the app's home never holds a spread of its own app, so no server runs it twice, or its crons
  from both.
- `NoSpreadWhileDraining`: a draining server holds no spread starting or serving: a drain ends them in its own step.
- `NeverSentTwice`: a request is sent on to another server at most once, so two routers never pass it back and forth.
- `NeverRefusedAfterGone`: no request is refused by a server whose spread has gone: the names, every router's table
  and every request waiting there let go of it first.
- `EveryRequestEnds`: every request that reaches a server ends: answered there or where it was sent, refused by a
  server that never ran the app, or lost with a server that died.
- `SettlesWhereStored`: in the end the app runs on exactly the servers the store says.
- `StepsInTable`: a spread's phase changes only by `Transitions`, which `crates/domain/src/spreads.rs` mirrors.
- `ServesCertified`: no spread begins to serve while its server lacks a certificate that its home, when that is calling,
  has. The authority may take as long as it likes, or never answer.
- `CertifiedServes`: a spread whose server has the certificates and runs the app serves in the end, or is ended.

Decision 0178 has the store make each spread and each end one compare-and-set, judged as it holds things then, and a
spread leave before it is gone. `SpreadsMC.must-fail-unchecked.cfg` has the store spread where the plane chose
without checking again: the failover has meanwhile made that server the home, which then holds a spread of its own
app. `SpreadsMC.must-fail-abrupt.cfg` has a serving spread end at once: a visitor whose resolver still names its
server is refused there. `SpreadsMC.must-fail-early.cfg` has a leaving spread go while a resolver still names its
server: a visitor it sends there is refused. No pass that records is in this model. When the names have left is recorded
(`left_at`) by the rule a move's `names_at` follows, `Record` of `MovedCertificates.tla`: by a pass that leaves none of the
app's names at the spread's server, also while the DNS provider refuses a change.
`a_spread_is_not_recorded_as_left_while_the_dns_refuses_to_take_productions_name_from_its_server`
(`crates/application/src/names_spreads_tests.rs`) holds the code to it. `SpreadsMC.must-fail-keep.cfg` has a drain leave its server's spreads
serving. `SpreadsMC.must-fail-kept.cfg` has the failover make a spread's server the home and keep the spread.
`SpreadsMC.must-fail-again.cfg` has a router send on a request another router sent it.
`SpreadsMC.must-fail-uncertified.cfg` has a spread serve as soon as its app runs: names lead visitors to a server that
cannot answer them over HTTPS. `crates/application/src/spreads_served_tests.rs` holds the code to the two claims about
certificates. Two planes ran past nine
million states with no invariant broken before they were stopped; the check every run makes keeps one plane, whose
decision and its application are apart, so every other change lands between them.
