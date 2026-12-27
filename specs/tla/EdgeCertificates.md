# `EdgeCertificates.tla`

## What it models

When a router asks again for the certificate of a name at the team's edge address, refused while that address led to
another server (decisions 0086 and 0210; `RoutingTable.edge_at`; `crates/domain/src/certificate_orders.rs`,
`bins/router/src/tls_status.rs`): the address moving, as often as it likes, between servers that pass the authority's
challenge on and servers that are dead, the provider saying yes before it has moved it and failing to; the table naming
the server a read found it at; an order's beginning and its answer as two steps, with the address moving between them

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgeCertificatesMC` (82,560 of them: one name, the router of
its app's server, two servers that work and two that are dead), with liveness. Four naive versions must break: a new
word that changes nothing, a refusal that remembers the word of when its answer came, a word given at the provider's
yes, and no count of the hour

## What `EdgeCertificates` claims

- `NeverFiveAnHour`: no five orders of the name are refused in any 60 minutes, however often the address moves. Two in
  the same step of time count as two.
- `AsksAtNewWord` (a property of every step): a router whose table names another server than it did when its last
  refused order began asks at its next look, unless four were refused in the last hour: time never moves on over it. A
  table that names no server ends no wait.
- `AsksWhereItRests` (a property of every step): so does one whose table names the server the address rests at, if the
  address did not rest there when that order began.
- `CertificateComes`: once the address rests at a server that passes challenges on, the router holds the certificate.

The word is the server the router's table names in `edge_at`: where the provider was last read to have the address, and
none while it is being moved. After a refusal the router waits a minute, and 20 minutes after each later one in a row,
unless a new word comes. In the model a step of time is 10 minutes, so an hour is 6 steps, a later wait 2, and the first
wait, a minute, less than one: 0. `EdgeCertificatesMC.must-fail-waits.cfg` is the router before this rule: the address is
at a server that works, the table says so, and the router still waits out an order refused at a dead one. In
`EdgeCertificatesMC.must-fail-answered.cfg` the refusal remembers the word of when the answer came, so an order that was
under way as the address moved is waited out. `EdgeCertificatesMC.must-fail-accepted.cfg` gives the word at the
provider's yes: the orders it sets off are refused at the old server, and no newer word comes once the address has moved.
It breaks `AsksWhereItRests` alone, as each order was asked under the word the table still has.
`EdgeCertificatesMC.must-fail-uncapped.cfg` counts no hour, and an address that moves often gets five orders refused.

Not claimed, because it does not hold: that the certificate comes soon after every move. A name refused four times in the
last hour waits until the first of them is an hour old. Not modelled: a table older than the word, whose router may miss
that the address left a server and came back, and then waits its refusals out, as one cut off does; a router started
again, or a host that left the table and came back, both of which forget their refusals; several servers that ask for one
name, each of which counts its own; a server that dies or recovers under the address; wildcards; and renewals.
