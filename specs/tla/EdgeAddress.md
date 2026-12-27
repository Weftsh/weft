# `EdgeAddress.tla` (what its servers do is in `EdgeAddressServers.tla`)

## What it models

A team's edge address (decision 0086): the provider's floating address on one of the team's servers, the holder; which
server it may move to, the standby first, and whether the routing table that server's router serves by had its part in
the edge by then; agents cut off and routers stopped, each apart from the other, servers starting to drain and, once
drained, retired, from when their agents are given no table any more, and then destroyed; tables fetched, each saying
what the record says at that moment; two control planes each reading the record and the servers, choosing the holder and
the standby, writing the record by compare-and-set and then asking the provider to move the address to the holder, which
it says yes to before it has done it and may fail to do, and whose answer may be lost; the record saying at which server
a pass last read the address; the address read again after a yes with no lock and no move asked for, and what was found
written by compare-and-set; and a look with no lock, in two steps, at an address that rests at its holder by the record,
which writes nothing

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgeAddressMC` (419,742 of them: three servers, two control
planes, two changes), of `EdgeAddressToldMC` (207,903: one control plane, three changes, and a start with the address
still on its way to its first holder), of `EdgeAddressRegionsMC` (50,754: one of the three servers in another region
than the address) and of `EdgeAddressLastMC` (11,692: two servers, both of which may go), with liveness. Twenty-two
naive versions must break, seventeen of them in `EdgeAddressToldMC`: what each does is under "What `EdgeAddress` claims"

## What `EdgeAddress` claims

- `TwoServers`: the holder and the standby are never the same server.
- `NamesNoGone`: the record never names a server that has been destroyed.
- `MovedFirst`: no server is destroyed while the provider routes the address to it and the record has a server to take
  it: the address moves first.
- `ToldFirst`: the address is never moved to a server whose routing table has no part in the edge while another that has
  one could take it. Those that could are the ones whose agent calls and whose router answers, and with no agent calling,
  the ones whose router answers. `EdgeAddressToldMC.must-fail-untold.cfg` does not look at who has its part.
- `QuietKeeps`: before the wait is over (five minutes), the address is never taken from a holder whose router answered
  when the pass asked it and which has not left the pool. `EdgeAddressToldMC.must-fail-unasked.cfg` counts a quiet agent
  as a failed server.
- `RoutedKeepsPart`: a server the provider routes the address to never fetches a table that takes its part away.
  `EdgeAddressToldMC.must-fail-dropped.cfg` takes it from the old holder as the record changes.
  `EdgeAddressToldMC.must-fail-accepted.cfg` takes it as the provider says yes to a move, which it has yet to make and
  may fail to.
- `ToldToTheEnd`: no server is retired while the provider routes the address to it, or is moving it there, and a server
  holds the address: a retired server's agent is given no table any more, so its router would refuse each app deployed
  since, while visitors go on arriving. `EdgeAddressToldMC.must-fail-retired.cfg` retires a drained server whatever the
  edge says of it, and has only its destroy wait. `EdgeAddressToldMC.must-fail-arriving.cfg` looks only at where the
  address is now, and not at where the record says it may come to be. `EdgeAddressToldMC.must-fail-late.cfg` writes what a
  read after a yes found whatever the record says by then: it forgets the server that has taken the address since, and
  that one drains and is retired with the address on it.
- `ForgetsOthers`: once things settle, the record says that the address may be routed to its holder alone, so a server that
  lost it is not believed about visitors for ever. `EdgeAddressToldMC.must-fail-glanced.cfg` has the look with no lock take
  the address being at the holder for enough, whatever else the record says: no pass then reads it under the lock, and the
  record goes on naming a server that the address was once asked for.
- `RestsWhereRead`: the record never says that a pass last read the address at the holder while the provider has it
  elsewhere. `EdgeAddressToldMC.must-fail-yes.cfg` writes the provider's yes to a move as a read of the address there.
  `EdgeAddressToldMC.must-fail-started.cfg` writes the holder as edge mode is turned on, when the provider said yes to the
  first move and nothing was read. `EdgeAddressToldMC.must-fail-older.cfg` leaves the older read as it asks for a move: a
  holder that is named again while the address is on its way to another server is said to have it. The code asks for more
  (`EdgeRecord::rests_at`): that the address may be routed to the holder alone, too, as a control plane of the release
  before writes that and not where the address was read. Every server's routing table says it (`RoutingTable.edge_at`),
  which `bins/control-plane/src/http/edge_again_tests.rs` holds to neither "yes" nor "started".
- `NoWayBack`: while the holder and the standby stay, the record only ever says more servers of the address, until it says
  that it was read at the holder, and then stays. So a record that is as it was read, revision and all, was not written
  meanwhile, which a compare-and-set takes for granted.
- `Rests`: once things settle, the record says of the holder, while there is one, that the address was last read there.
- `Converges`: once things settle, the address is routed to a server whose router answers and which has its part, while
  there is one that may hold it and has fetched a table since it joined. `EdgeAddressToldMC.must-fail-pair.cfg` gives a
  part to the holder and the standby alone: a third that takes the address and is cut off never passes anything on.
  `EdgeAddressRegionsMC.must-fail-anyregion.cfg` gives the address to a server in another region, where the provider does
  not route it: it stays on the server that failed.
- `CallingTakes`: a holder whose agent never calls again loses the address to a server that calls, while there is one.
  `EdgeAddressToldMC.must-fail-forever.cfg` lets one that answers keep it, however old its table.
- `DrainedGoes`: a server that drains is destroyed in the end, the last one too (`EdgeGivenBack` has what that one waits
  for). `EdgeAddressLastMC.must-fail-stuck.cfg` has its destroy wait for the address to be routed elsewhere with no
  server left to take it: it is billed for ever.

A pass writes the record by compare-and-set on its revision, judged against the servers as they stand at that moment,
so a server that started draining after the pass read it is never written in. The provider call (read the holder,
route the address to it) and a server's leaving (read where the address is routed, then retire the server or delete its
machine when it may go) are each taken under the team's edge lock, so neither acts on what it read before the other acted.
The read of the address soon after a yes takes no lock, as a provider may take half a minute to answer and the lock is a
connection to the database: it asks for no move, and what it found is written only while the record is as it was read.
Before a pass takes the lock, it looks without it at an address that rests at its holder (`Glance` reads the record,
`Glanced` asks the provider, and anybody may act between the two). That look writes nothing. Found at the holder, the pass
is over: what it read may be old by then, and the next pass reads again. Found elsewhere, the pass goes on under the lock
and reads the record there (decision 1253).
`EdgeAddressMC.must-fail-unchecked.cfg` judges the write against the plane's own read: a server drained and destroyed
meanwhile is written in. `EdgeAddressMC.must-fail-unlocked.cfg` lets each read and then act: a call on a holder read
before it drained routes the address to it after its destroy checked, and the address goes with the machine.
`EdgeAddressMC.must-fail-sticky.cfg` keeps the holder a pass read, whatever became of it: the address stays on a
server that stopped.

Writing it found six things the rules did not say:

- A server must be kept from being retired by the same rule as from being destroyed. Retired first and destroyed once the
  address had left, it went on answering by the last table it had been given.
- The record must say where the address may be routed before the provider is asked to move it, not only once the provider
  answered. `EdgeAddressToldMC.must-fail-heard.cfg`: the address moves and the answer is lost; the new holder drains and
  another is named; nothing says that the address is still routed to the first, and its next table takes its part away.
- The record must keep every server the provider was asked to move the address to, until a pass has read it at the holder,
  and not only where it was read last and the server asked for now. `EdgeAddressToldMC.must-fail-two.cfg`: the new holder
  drains while the move to it runs, a third is named, and the move ends at a server the record no longer says anything of.
- A table must be built from the servers first and the edge's record after them.
  `EdgeAddressToldMC.must-fail-edgefirst.cfg` reads the record first: a server that takes the address and drains between
  the two reads is told that it has no part.
- With no agent calling, every server that may hold the address is asked, not only the holder and the standby
  (`EdgeAddressToldMC.must-fail-named.cfg`): only a server whose agent calls stands by, so a quiet standby is replaced, or
  left out with nobody to replace it, and a third server that answers would never be given the address.
- With no agent calling, a holder that has no part itself gives the address to a server that answers and has one, once the
  wait is over.

What it does not claim:

- That a move ends before the address is read back at an earlier holder. It takes for granted that one to another server
  is over by then: otherwise a holder that lost the address and got it back while the provider was still moving it is read
  to have it, the record forgets the server the move is to, and the address then goes there. A move takes a provider
  seconds, and the next pass moves the address back. The same goes for a read after a yes, which holds no lock, beside a
  pass that has written the record and not yet asked for its move.
- That the team's other servers believe the new holder. A server that was out of reach when another joined does not
  believe that one until it has fetched a table: until then it closes the connections that one passes on. That is
  accepted.
- That what a quiet holder passes on is up to date: it has the table it last fetched, for as long as the wait at most
  while a server that has its part calls.
- That a control plane which has just started moves nothing for quiet in its first minute. For apps `ServerFailover` has
  that rule; here the wait is only a state that comes in the end.
- Anything of a server labelled away from `prod` and back: one that may not hold the address never may again here. Nor of
  the moment between an agent writing a table and saying so: a pass reads which table a server has, not what its agent
  last said of it.
