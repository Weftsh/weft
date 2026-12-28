# 0086: Edge mode: one stable address on two of a team's cloud servers, which fail over between them

Date: 2026-12-05 (amended 2026-12-20: allow enabling with one online production server; standby activates automatically when a second joins; 2026-12-22: which servers the address may move to, and what they are told before). Status: accepted.

## Question

The PRD: "Edge mode (one stable IP) puts a floating IP on two existing app servers with headroom and fails over
between them", and for larger fleets, "two or more servers take an edge role and share a floating IP through the
provider adapter where the provider offers one, failing over between them." Until now each app's names pointed at the
server that runs it (decision 0050), so an app that moves (decision 0071) changes address, and a custom domain at its
apex needs an A record that follows it (decision 0064). How does a team get one address that never changes?

## Decision

- **Per team, in one connected cloud account.** `weft edge enable --cloud hetzner` (`edge.enable`, the MCP tool
  `enable_edge`, and the dashboard's Servers page) asks that provider for an address it can move between servers (a
  Hetzner Floating IP, a DigitalOcean Reserved IP, a Vultr Reserved IP) in the account's region, through the provider
  adapter, and puts it on the team's fit servers in that account: the holder, to which the provider routes it, and
  the standby once a second fit server is online. They are chosen as placement chooses (decision 0024): active,
  labelled `prod`, online, their router up, most free memory first. Enabling succeeds with one or more such servers
  (leaving `standby` unset until a second online production server joins, when the next reconciler pass promotes it
  automatically); with zero fit servers it is refused. Changed 21 December 2026: a server is fit only in a region the
  provider routes the address to (DigitalOcean and Vultr: the address's own; Hetzner: its location's network zone), and
  the address's region is kept with it, as the account's may change; for one made before that, it is the region of the
  server the provider routes the address to, kept at the first pass that finds one. The provider routes the address to
  the holder before anything is recorded: one that will not (a token without `reserved_ip:update`, say) used to leave
  edge mode on with every name at an address that led nowhere, said nowhere but in the control plane's own output. Now
  edge mode stays off, the address is given back, and the person is told in the provider's words. Edge mode never makes
  a server (`weft servers create` does). A server connected over SSH has no provider behind it, so it cannot hold the
  address: the PRD's "where the provider offers one". `weft edge` (`edge.show`, `show_edge`) says where it is;
  `weft edge disable` (`edge.disable`, `disable_edge`) gives it back.
- **An address asked for is an edge's or is given back.** Changed 22 December 2026: a provider that made the address and
  whose answer was lost, or a control plane stopped or a caller gone between the address and its edge, or a clean-up the
  provider did not answer, left an address billed for ever that Weft had kept nothing of and told nobody about, and
  asking again made a second. What is asked is now kept first (`edge_asked`), with a name of its own that the provider
  is told, and forgotten only once an edge holds the address or the provider no longer has it. The edge's pass looks at
  the rest under the team's edge lock, which turning edge mode on holds too: it gives the address back, by its id or,
  where the answer was lost, by its name once the call can act no more (ten minutes, as for a server's). DigitalOcean
  names no Reserved IP, so what the account held is read before one is asked for, and the team is told which new address
  no droplet has may be it: it may as well be a person's own, so Weft does not take it. An address the provider does not
  take back is named in the answer to whoever asked, tried again each pass, and mailed once after ten minutes
  (decision 0100). Disconnecting the account, or leaving it for another, gives it back with the token as it goes, or says
  where it is, but leaves alone one that the team's edge holds: nobody is kept in an account whose token has run out.
  For a lost answer a Vultr key needs `network.reservedip.List` (decision 0171); one without it goes on working, and the
  team is told what Vultr said.
- **An address Weft gave back is always told.** Changed 28 December 2026: the address was deleted at the provider first and
  its entry written after it, so an entry that could not be written, or a delete whose answer was lost, was never told. The
  next look found no address and said nothing. Now it is kept (`edge_asked.giving`) that Weft is about to ask the provider
  to take it back, and one for which that cannot be kept stays until a later look. An address that is gone without it was a
  person's to delete, and is forgotten without a word. That an account is about to be left is kept before it is, and put
  back where it is kept after all: to the next account's token the address is not there, which says nothing. So a later
  look asks the provider nothing about it. It says "gave … back" only where the provider had answered, and otherwise that
  the address may still be there and where to delete it. The mark alone does not prove that the account was left, since
  the leaving may have stopped right after it (#1683): while the account connected before the mark was made is still
  there, Weft goes on looking with its token and gives the address back. Connecting the same account again makes its time
  anew, so what was read of an address is written back first (#1696). An address whose answer was lost has no id to check
  a new token against, so an account connected since, without `--leave-servers`, may be another one. The connect goes
  through all the same, since nobody is kept in an account. An address found there by its name is given back, and of one
  that is not there the team is told that it may be in another account, with the name Weft asked for (#1703). It is told
  so of one never made too, as nothing shows which it is.
- **Every name of the team points at it.** While edge mode is on, Weft's DNS (decision 0050) answers each of the
  team's names, production's and previews', with the edge address alone, and the record a custom domain needs
  (decision 0064) is an A record to it. No move and no failover changes it. Only while no server can hold the address
  (each has gone offline, its router has stopped, or it has left the pool) does it lead nowhere, and then Weft's own
  names point at their servers again until one can hold it; a custom domain's record stays the edge address, which
  its owner set once.
- **Both edge servers take every request for the team, and neither ends TLS for an app it does not run.** Each edge
  server's routing table lists the hosts of the team's apps placed elsewhere, each with the address of the server that
  runs it. Its router reads a connection's TLS ClientHello without answering it; for a host placed elsewhere, it opens
  a connection to that server's HTTPS port, sends a PROXY protocol v2 header naming the visitor's address, and passes
  the bytes both ways. TLS, certificates, sign-in, the firewall and rate limits stay where the app runs, as before. On
  port 80 it passes the request on over HTTP with `X-Forwarded-For`, so ACME's challenges and the redirect to HTTPS are
  answered where the app runs. A router believes a PROXY header, or `X-Forwarded-For`, only from the team's own edge
  servers (its table's `forwarders`, as for moves); a PROXY header from anywhere else closes the connection. A
  connection passed to a router is never passed on again, nor is a request an edge server sent on, so two servers whose
  tables disagree for a moment about where an app runs cannot pass it round between them. (Changed 22 December 2026: an
  app on an edge server calls from its address too. A plain request from there is an app's, and is passed on, where this
  router has a channel to that server's (decision 0167), which that router would have used; `specs/tla/EdgePasses.tla`.
  An authority's challenge is the exception: routers ask one another for its answer over plain HTTP whatever channel
  they have, so one from an edge server's address is a router's, and is answered here.) A connection has 10 seconds
  and 16 KiB to send its ClientHello, or a passing server its header, before it is closed.
  Decided 23 December 2026: while an app moves, the holder leads its visitors to the server it leaves until the move is
  led (`led_at`), also when the holder is itself the new server: decision 0071, "Visitors are led to the new server once
  it has the certificates". Built 24 December 2026. The new server's table names the old one among its `forwarders` from
  the booking on, for the challenge the old one sends on. Where the two routers have no channel, the old one sends a
  visitor's request on over ordinary HTTPS: the new one answers that connection itself, and does not pass it back. For an
  app that does not come to the holder, such a connection is an app's on that server, and is passed on as any other. A
  holder that has said no key leads nobody back, since a router from before keys would pass it back.
- **The address is on both servers where the provider needs it.** Hetzner and Vultr route the address to the server
  and leave it to the server to answer for it; DigitalOcean delivers a Reserved IP to the droplet's own anchor address,
  so there is nothing to add. The agent is not root: it writes the address to `<data>/edge/addresses`, and a unit the
  install script makes as root (`weft-edge.path`, which starts `weft-edge.service`, which runs
  `/usr/local/lib/weft/edge-addresses`) adds each IPv4 address listed there as a /32, labelled as Weft's, on the
  interface of the default route, and removes each it added that is no longer listed: nothing else. The path unit
  watches the folder, and the agent moves the file into it whole, only when the address it lists changes; the service
  also runs at boot, and `weft-uninstall` runs the program with no list, which takes every address of Weft's off. Both
  edge servers carry it, so a failover changes nothing on either server. An agent says in each call whether its server
  has that unit (its program is installed); a server installed before it is not chosen for a provider that needs it.
- **Fails over when the holder goes quiet or its router stops.** Every half minute the control plane looks at each
  team's edge. The holder has failed when its agent has not called for a minute (offline, decision 0074) or last said
  its router is down (the router writes `load.json` every second; older than 15 s is down, and a router started with
  its agent, as at boot, has 15 s from the agent's start to write its first), or when it leaves the pool (below). The
  standby becomes the holder, and the next eligible server, if there is one, the standby; a standby that
  fails is replaced the same way. The team's activity log says each change once. The record changes by compare-and-set
  on its revision, judged against the servers as they stand at that moment, so it never names a server that is not
  active. The provider is then brought to the record: where the address is routed is read, and moved to the holder
  when it differs. A provider call that failed, or that crossed another control plane's, is put right on the next pass.
  One the provider answered with a refusal is said once in the team's activity log and mailed (decision 0100; 21 December
  2026): only a person can put it right.
  Changed 22 December 2026 (`specs/tla/EdgeAddress.tla`): the address used to go to a third server whose router had been
  told of no app but its own, and left a holder that served because the control plane was what its agent could not reach.
  All of it is built: the parts told ahead (#296), and since 23 December 2026 the part a server keeps until the address
  has left it (#297), what becomes of a quiet holder, of the address while no agent calls, and in a control plane's first
  minute (#298), and which servers have their part when one is chosen (#299).
  - *Every server that may hold the address has its part in the edge ahead of time*: the address and where each app
    runs, in its routing table, and the team's other servers believe what it passes on. Waiting to route the address
    until the new holder has fetched its table would never end while the control plane is what fails.
  - *Those are the servers Weft made in the edge's account, in a region the provider routes the address to, active,
    labelled `prod`, and able to add the address where the provider needs that.* Whether one is online, or its router up,
    does not count, so a server that comes back finds its part where it was. Preview servers and servers over SSH are
    left out, so no router believes more servers than it has to. A server has its part too while the edge names it, and
    while the provider may still route the address to it, whatever became of it. For that the edge's record says that
    the address may be routed to a server before the provider is asked to move it there, not only once the provider has
    answered, as an answer can be lost; and a table is built from the servers first and the edge's record after them.
    Nor does the provider's yes take a server off that record (23 December 2026): DigitalOcean and Hetzner say it before
    they have moved the address, and the move may fail. Each server it was asked for stays, until a pass has read the
    address at the holder or the server's machine is destroyed. An edge from before the record said this says nothing of
    it until the next pass has asked the provider.
    `RoutingTable.edge_at` says where that read found it: decision 0210, its last section, has what a router does by it,
    and how soon after a move the address is read again.
  - *Quiet is not failed.* A holder whose agent has not called for a minute has its router asked, as failover asks it
    (decision 0177). While that answers, it keeps the address, as an app stays on such a server: its visitors are
    served, and a move would break their connections to mend nothing. Its table grows old meanwhile, so once its agent
    has been quiet for five minutes the address moves to a server whose agent calls and which has its part, if there is
    one. An app that was moved, or a new preview, may not be reached through it until then: that is accepted. A holder
    whose agent calls and says its router is down is replaced at once, as is one that leaves the pool.
  - *With no server's agent calling, a server whose router answers holds the address*: the holder first, then the
    standby, then any other that may hold it. Nothing stands by meanwhile, as only a server whose agent calls does. One
    that has its part comes before one that has not, but a holder that answers is left alone for its five minutes. When
    every agent is quiet it is most likely the control plane that is out of reach, and taking every name off a working
    address then would break what works. Only when no router answers do Weft's names go back to each server's own
    address.
  - *A control plane that has just started moves no address for quiet in its first minute*, as for apps (decision 0177):
    after an outage of its own every agent has been quiet, and none has had a chance to call.

  Of the servers that can take the address, those that have their part come first, the standby before the others in each
  case, then the most free memory. With none that has it, one is still taken.
  An agent says on every call which edge address is in the table it last wrote for its router, read from that file, and
  a server has its part while that is the address of its team's edge (23 December 2026). An agent from before says
  nothing: its server is taken last, and while none has said it, a quiet holder that answers keeps the address however
  long it is quiet. A standby that is fit stays the standby whether or not it has said it.
- **A server leaves the edge before it leaves the pool.** A server that starts draining, is labelled away from `prod`,
  or is removed is replaced in the edge at the next pass, and is neither retired nor destroyed while the edge names it,
  or the provider routes the address to it or may come to (`routes`). Changed 23 December 2026: only its destroy waited.
  A retired server's agent is given no routing table any more, so it refused each app deployed since, while visitors
  went on arriving there. Now it stays draining and is told where the apps run until the address has left it. The
  autoscaler removes it then. `weft servers destroy` leaves it draining, so that the edge hands its part on, and says
  that it can be destroyed once the cloud has moved the address: whoever asked asks again, or the autoscaler removes it
  where it is on. Where the provider does not say where the address is, the server is kept, and the activity log says
  so. Changed 21 December 2026: where the edge has no holder, because no server is left that can take the address, it
  goes with the address still routed to it: nothing would route it elsewhere, so it was retired, billed and never
  destroyed. Changed 22 December 2026: it goes once the address leads nobody there, two of DNS's TTLs after the first
  pass over the team's names that read the edge with no holder and finished (`names_left`, as for an address turned off,
  below), and until then it stands, passing on requests. A server that takes the address meanwhile ends the wait, and
  one that lost it again begins another. A server Weft removes waits a few minutes more for it, and as long as Weft's
  names cannot be published. The provider takes the address off a machine it deletes, and the next server to join is
  given it by the next pass. The autoscaler never chooses one the edge names when it frees room: it drains another
  server, or holds when only the edge's are left. A person may still drain one, and the edge hands its part on. Should
  the edge name a server just as the autoscaler drains it, the next pass replaces it, as for any server that starts
  draining.
- **Turning it off** points every name back at its server's own address first, then gives the address back to the
  provider, and the edge servers stop passing. Changed 21 December 2026: the two minutes before it is given back run
  from the first pass over the team's names that read the edge as off and finished (`names_left`), not from the moment it
  was turned off. With a publisher that could not be reached (an expired Cloudflare token), the names stayed at an
  address the provider was free to give to another customer. Changed 28 December 2026: they run from the
  first pass that left none of Weft's names at the address, as the publisher lists them. A name it refuses to take away
  from there, whosever it is, keeps the address, which another customer would be given with that name on it; every pass
  tries the name again. There is no limit in time, so the team's cloud bills the address for as long as the publisher
  refuses. A refused name that is listed elsewhere, or that Weft has nothing published for (its owner's own record is
  there), holds nothing up. The team reads so once, in its activity log and by mail, from ten minutes after edge mode was
  turned off (`edge_kept.rs`): how many names still lead there, that the cloud bills the address until it is given back,
  and when that is. It names none of them, as one may be of a deleted project, and says nothing of what the publisher
  answered, which is about the operator's token and stays in the control plane's log. Ten minutes, so that a publisher's
  short trouble mails nobody; and no second entry once the address is given back, as `weft edge` and the Servers page say
  at any time how it stands. The last server that carried the address waits by the same rule. A control plane that
  publishes no names has none to wait for. `edge.disable` also answers each custom domain reached by address, with the
  record it needs now, as removing a server does; the CLI and the dashboard say them.
  Weft waits for no owner to change one: an address held until then could be billed for ever.
- **The account holding the address stays connected** while edge mode is on there, and until the address is given
  back: only the account's token gives it back, and one never given back is billed for ever and keeps edge mode
  from being turned on again. `weft clouds disconnect` says so, and says when (read under the team's edge lock, as a
  destroy is). Its servers being destroyed first does not stand in for this check: their machines can be removed
  at the provider, and then from Weft, while the address is still held.

`specs/tla/EdgeAsked.tla` models an address from the moment it is asked for: every one the provider made is in the end
an edge's or given back, the address of an edge that is on never is, and one given back is told, whatever fails.
`specs/tla/EdgeGivenBack.tla` models letting the address go: no name leads to an address that was given back, nor to the last server that carried it once that one is
destroyed, and both go in the end. `specs/tla/EdgeAddress.tla` models two control planes, the provider and servers that
are cut off, stop answering, recover, drain and are destroyed, each with the routing table it last fetched: the record
never names a server that is gone, no server is destroyed with the address while another is to take it, the address
never goes to a server without its part in the edge while another that has one could take it, a quiet holder that
answers keeps it until its five minutes are over, the server the address is routed to is never told to stop passing, and
is not retired before the address has left it, the address ends up on a server that answers and passes on while there is
one, and a server that drained is destroyed in the end, the last one too.

## Why

The provider moves the address, so a failover is one call to its API, and nothing on either server has to change: the
address is on both. Passing TLS through rather than ending it at the edge keeps each certificate where its app runs:
nothing to copy between servers, no ACME challenge to forward, and a new holder needs nothing but its router. PROXY
protocol v2 is the usual way (HAProxy, nginx, the clouds' own load balancers) to carry a visitor's address through such
a pass; its header starts with twelve bytes that begin no TLS record, so a router can tell it from a ClientHello at a
glance. Choosing edge servers as placement does keeps them where there is headroom, as the PRD asks.

## Consequences

- A request for an app that is not on the holder crosses two servers in the same region.
- An edge server's router carries every request of its team. The PRD's dedicated edge servers come when routing and TLS
  crowd out apps, at a threshold Phase 3's load tests set; until then edge servers run apps like any other.
- A failover takes up to a minute and a half for a server that stops (a minute of quiet, then the next pass), and up
  to a minute and five seconds for a router that stops while its agent runs (15 s of quiet, a claim held up to 20 s
  before the next says so, then the next pass).
  Changed 21 December 2026: that holds whatever another team's provider does. A pass took the teams one after another,
  each waiting up to a minute on its provider, so one cloud whose API took connections and never answered kept every
  later team's dead holder in place, in the other clouds too. Each half minute now chooses every team's servers first,
  from the store alone, and announces what changed, even where the call to the provider then fails. After that, each
  cloud is told in a queue of its own, one team at a time, as each call holds one of the database's connections for the
  team's edge lock: a cloud that hangs delays only the addresses it holds itself.
  Changed 22 December 2026, with the rules above: a server that stops is asked first, and one that does not answer takes
  up to 10 seconds to say so (`CHECK_TIMEOUT`), so its failover takes up to a minute and 40 seconds. A router that stops
  while its agent runs is replaced as fast as before. A holder whose agent alone is quiet gives the address up after five
  to five and a half minutes. In the first minute of a control plane, a holder that stopped keeps the address until that
  minute and the next pass are over.
  Changed 23 December 2026: a router that is asked and never answers holds up its own team alone. The teams whose servers
  can be chosen from the store come first, as before; the routers of the others' quiet servers are asked side by side,
  with nothing locked, and each team's servers are chosen, announced and told to the provider as its own have answered.
  Changed 27 December 2026 (decision 1253): the team's edge lock is no longer taken to see that an address is where the
  record says. That look has no lock and writes nothing, and only one that finds something to do goes on under the lock.
- A production with a custom domain on an A record is still moved only by a person's drain (decision 0071), edge mode
  or not: its owner may have pointed the record at the server before edge mode was on, and Weft can see neither which
  address a domain's record holds nor when the domain was added. Its forwarding window, and the server kept for it,
  stay as they were. The edge servers pass that domain on to wherever its production runs, like any other host.
- The provider bills the address while edge mode is on.
- A team whose servers are not in a connected cloud account cannot turn edge mode on: every server stays an entry
  point, as DNS lists them.
