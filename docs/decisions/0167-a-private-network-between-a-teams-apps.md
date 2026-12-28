# 0167: A private network between a team's apps

Date: 2026-12-09, settled 2026-12-10. Status: accepted.

## Question

The maintainer asked, on 9 December 2026, whether Weft has what Vercel's rivals call a private network: of ten apps on
a server, a backend that only its frontend may reach, and nothing else able to talk to either. On 10 December they
answered the questions this decision first asked: build it now ("we need to get the network part figured out"), do
for previews what Vercel does, and at worst let no two apps talk unless they are in the same private network.

## What Vercel does

- **No private network between projects.** Every Vercel project is reached over public HTTPS. Secure Compute
  (Enterprise) puts a project's environments (production, preview, custom), each on its own choice of network, into a
  private network with fixed IPs that peers with the customer's own cloud: a way out to their VPC, not between Vercel
  projects.
- **"Only the frontend may call the backend" is a token, not a network.** Each function holds an OIDC token naming its
  team, project and environment (`sub` is `owner:<team>:project:<name>:environment:<env>`); a backend checks it and
  refuses anyone else, ideally holding each environment to its own (production only, say).
- **Previews pair by branch: Related Projects.** `vercel.json`'s `relatedProjects` (at most three, one repository)
  fills `VERCEL_RELATED_PROJECTS`; `@vercel/related-projects` 1.1.1 (its code read, and run in `docs/e2e.md` flow
  147) gives a preview the related project's preview of the same branch (`preview.branch`), production its production
  (`production.alias`, else `.url`), and otherwise the `defaultHost` the app passes: Vercel itself chooses no fallback.

## Decision

- **A network is a team's, and holds projects.** `weft networks create shop`, `weft networks add shop frontend
  backend`. Two apps reach each other only when one network holds both their projects; a project may be in several
  (`admin` and `backend` in one, `frontend` and `backend` in another, and `frontend` never reaches `admin`). With no
  network, no app reaches another except through its public address, as today.
- **A project can be private**: it has no public address. Its names are not published in DNS, it can have no custom
  domain, and the router answers any visitor who asks for one of its names as it answers a name it does not serve.
  Only its networks reach it. Its previews are private too: a pull request's comment names `http://<project>.internal`
  where a link to the preview would be, and says it has no public address. Everywhere else a public project shows its
  address (its deployments, `weft projects get`, the dashboard), a private one shows `http://<project>.internal`, which
  the dashboard marks private and does not link; nothing checks it from outside, and `weft uptime` says why. A member
  makes a project private or public again with `weft access private`, or on its Access tab in the dashboard.
- **An app calls a peer at `http://<project>.internal`**, plain HTTP, with no secret in its code: the router serves
  the call. Each app container (decision 0166) gets one more forward out, from port 80 on its own loopback to a port
  on the server's loopback that the router listens on for that app alone (its caller port), and its `/etc/hosts`
  names every project of its team at `127.0.0.1`; the agent rewrites that file in place as projects come and go, so a
  running app reaches a project added after it started. `.internal` is among the names an app's `NO_PROXY` keeps from
  any proxy the server passes on, which could not reach the router on the server's loopback. An image that listens on
  port 80 inside gets neither the forward nor the file, and its log says why. The router knows the caller by the port
  the call came in on, which no other app can reach. A project not reachable is answered 403 with why.
- **Production calls production. A preview calls the target's preview of its own branch** (the newest ready build of
  that branch, as its preview name serves), as Vercel's Related Projects pairs them. Where the target has no preview of
  that branch, the call is refused (503, naming the branch), unless the network lets previews reach production
  (`weft networks previews-reach-production shop on`), Vercel's `defaultHost` made a setting. A preview never
  reaches production by default: it runs a branch's code.
- **The router tells the target who called** in `x-weft-caller`, a JWT signed with the server's identity key that apps
  already hold (`WEFT_IDENTITY_KEY`, decision 0059): `sub` is `team:<team>:project:<name>:environment:<env>`, Vercel's
  OIDC shape, with the caller's project, environment and branch, for the target's host, good for 60 seconds. A
  visitor's `x-weft-caller` is dropped, as their `x-weft-identity` is.
- **A call inside a network is let in by the network.** It does not meet the target's firewall, rate limit or preview
  sign-in (those judge the internet's visitors); it wakes a frozen target, and the target's access log names the
  caller. A call no network lets in is counted there too, with the caller and why (at the target's production on
  that server, else any route it has); a call to a project the team does not have is counted nowhere.
- **Across a team's servers, router to router**, over the router's own HTTPS port. Each server has a router key of its
  own, made beside its identity key in its data directory and never shown to an app; its agent reports the public half,
  and each routing table names the team's servers with theirs. A call for a target on another server goes there in a
  TLS connection whose certificate both ends pin to those keys (`hop.weft.internal`, with a client certificate), and the
  receiving router believes the caller only on such a connection and checks it against its own table. Never by the
  connection's address: an app's own connections leave its server from the server's address (decision 0166). Phase 4's
  WireGuard mesh can carry the same calls later; nothing here waits for it.
- **The same channel carries what the router believes from the team's other servers.** A router believed a moved
  app's forwarded visitor, and an edge server's PROXY header, by the sending server's address, which an app on that
  server shares, so an app on an edge server or a move's source could name any visitor address to another of its team's
  projects. Each routing table now names, with their keys, the servers it trades visitors with (`routers`: those
  forwarding to it, the one a move forwards to, those an edge server passes to). A moved app's requests, and an edge
  server's plain ones, go over the channel, the visitor in `x-weft-hop-visitor`, believed only from a server the table
  calls a forwarder, by the key it proved; an app's own call has the header taken off. An edge server's router signs
  each PROXY header in an extension of the header (kind `0xE0`): the header's addresses, the second, and the receiving
  router's key, under its own, believed for five minutes either way of that router's clock; a header from an edge
  server the table lists a key for is closed unless it carries that. Whether its sender is listed, and with which key,
  is what one table says of both, read once the whole header is there: not listed, the connection is closed, signed or
  not (`specs/tla/TableLooks.tla`). A server whose agent has reported no key yet (one from before keys) is believed by
  its address, as before, until it does; and a loopback or empty address another server names is that server's own, so
  nothing from another server passes for this one's own requests. (Changed 21 December 2026: a server says its address
  and its router's key itself, and the table named whichever server had last called from an address, so one could
  stand in for another there. The control plane keeps since when each server has said its address and its key
  (`weft_domain::held`), and names the one that has said it longest among those still calling; another takes its place
  once it is offline or removed, as when a cloud gives a destroyed server's address to the next. And the table names
  who forwards here by id and key (`forwarding`), beside the addresses that a router from before it reads: a router
  believes a visitor only from those.)
- **`relatedProjects` in `vercel.json` works**: each entry names a project of the team (by Weft's id, its name, or the
  Vercel id it was imported from), and builds and apps get `VERCEL_RELATED_PROJECTS` as Vercel fills it, with Weft's
  names: production's, and the same branch's preview only where one is ready, so Vercel's helper falls back to the
  app's own `defaultHost` where Vercel's would. A private related project is left out: it has no HTTPS name to give.
- **Only where apps have networks of their own.** A server that runs apps as plain processes (no runc or pasta, or a
  laptop) gives no app a network of its own, so nothing there can tell one caller from another: its apps get no caller
  port, and `weft servers diagnose` says so.

## What it builds, in order

A TLA+ model of caller ports (`specs/tla/CallerPorts.tla`): a port is handed to a new app only once the router has let
it go and the app that had it can no longer send to it, so a call is never taken for another app's. The domain's rules
(networks, which projects reach which, which deployment a call reaches, the caller's claims); the network store and its
migration; the operations (`networks.list`, `networks.show`, `networks.create`, `networks.delete`, `networks.add`,
`networks.remove`, `networks.previews_reach_production`, and `access.private`) with the CLI, MCP and the dashboard's Networks
page; the routing table's networks and the apps in them, each once (each router works out a call from them by the
domain's rule, so a table grows with a team's apps and not with their square), private projects' routes kept apart from
those a router matches visitors on (and matched for the server's own crons and jobs alone, which carry its key from its
loopback), and the team's servers' keys; the agent's caller ports, hosts file and forward; the router's caller
listeners, its check and the caller header; the channel between routers; scenarios in
`specs/features/private-networks.feature`, and a security test for each attack: a visitor asking for a private name, an
app outside the network calling in, a preview calling production, a forged `x-weft-caller` from the internet, a call
on a caller port the router has given to another app, and a server outside the team, or an app on one of its servers,
claiming to be its router.

## How the router and the agent meet

The agent lists each app's caller port, with the revision that calls through it, in `callers.json` in the router's
data directory; the router listens on each on the server's loopback, and writes back in `callers-held.json` which it
listens on and for which revision. The agent forwards an app's calls to its port only once the router says it is that
app's, and gives the port to another app only once the app before it is gone and the router has let it go, as
`CallerPorts.tla` holds. A router taking over from another (decision 0115) binds each port as soon as the one before it
lets go, within a quarter of a second, where visitors' sockets are handed over whole: a call made in that moment
finds nothing listening and fails as a call to a peer that is restarting does.

## How a call crosses to another server

A call whose target runs on another of the team's servers goes to that server's router over the channel
(`bins/router/src/crossing.rs`, `hop.rs`): a TLS 1.3 connection to its HTTPS port asking for `hop.weft.internal`, each
end showing a certificate it signed itself with its router key and pinning the other's to the key the routing table
lists for that server (`calls.servers`), so no authority is trusted and no name or date is read. The sending router
writes the revision that called in `x-weft-hop-caller`, replacing whatever the app wrote there. The receiving router
takes the channel only from a key its own table lists, knows the sending server by that key, believes the revision only
when its table says that server may run it (below), takes the header off, and decides the call again from its own table, as if the
app had called it there: the same reach, the same signed `x-weft-caller` (with its own server's key, which is the one
the target checks), the target's access log naming the caller, from the sending server's address. A call that came
over the channel and does not find its target on this server either goes no further (503): a call crosses once. A
visitor's `x-weft-hop-caller` is never read as a caller, and is taken off before an app sees it.

An app may run on more than one server: its home, each server its production spreads to (decision 0178), and both ends of
a move (decision 0071). Each app in the table names its home (`server`) and the others (`also_on`): a spread from its start
until it is gone, both ends of a move from its booking until it is over, as each router reads the change at a moment of
its own (`specs/tla/SpreadCallers.tla`). The new server of a move is believed before the switch, though it runs nothing
yet: it is the team's own, and is to run that app. A spread's server is believed about the production alone, not about a
preview of the project. A router from before `also_on` reads past it, and believes the home alone. (Changed 24 December
2026: the table named the home alone, so an app's calls from a spread, or right after a move, were refused.)

A call to an app that moves (decision 0071) is answered all through the move, as a visitor is, when the app that calls is on
the server it leaves: that router holds the call while it lets go of the app, sends it on once it forwards the app, to
the server its route names, and the new server's router holds it until the app has arrived there. A call from the
server the app moves to goes to where the app still runs until the switch. A held call waits as long as a visitor's
request with the same headers (30 seconds; 2 for one that takes `text/html`), then gets a 503 in words, never a page; and
one that no network lets in is refused at once, or as soon as its network ends. It still crosses once: a router that lets
go of an app, or has, sends no call on that another router brought (below; `specs/tla/CallMoves.tla`,
`bins/router/src/calls_moves_tests.rs`). (Changed 25 December 2026: each of those was a 503, for the ten seconds a move's
switch takes and, on the server the app moved to, for as long as its build took to get there.)

A router with no key, or serving no HTTPS, answers a call for another server 503 ("cannot be reached right now"). A
router whose key the other's table does not list is refused in the handshake; TLS 1.3 tells a client its certificate
was refused only once it sends, so that call is answered 502, "The server this app runs on did not take the call". For
now each call opens a connection of its own.

A call to an app the sending router's table lists on more than one server (`server` and `also_on`), as while it spreads or
moves, is kept until the other router takes it (`kept_body`): its head goes with `Expect: 100-continue`, and its body once
that router begins to read it, which costs one trip between the servers. Answered before that, the sending router has the
whole call still, to send again (below). The receiving router takes the `Expect` off. While the body waits,
the router watches the calling app's connection for its end, which hyper does not see with a body unread; an app that sent
more than the server's socket holds is seen to go only once the other router answers or reads.

How a call crosses while the app it calls moves (decision 0071), from A, the server it leaves, to B
(`specs/tla/CallsAcross.tla`, `bins/router/src/calls_across_tests.rs`; until 25 December 2026 A refused it, 503, from when
it let go of the app on, and still does where A or the router that sent it is of a release before):

1. While A lets go of the app, it holds a call that crossed to it, as it holds a visitor's request.
2. Once A forwards the app, it does not pass the call on. It answers 503 with B's id in `x-weft-hop-moved`, having neither
   read the call's body nor sent the call to the app. Only a router says so: the header is taken off an app's own answer
   by the router of its server, and off every answer before the app that called gets it.
3. The router that sent the call sends it again itself, to B, once, and only when its own table names B for that app
   (`server` or `also_on`, which name both ends of a move from its booking on). Told a second time that the app moved, or
   of a server its table does not name, it refuses the call. One with a body, sent when its table named one server alone,
   is refused too: its body went with it, unasked for.
4. B takes the call from the router of the server the caller runs on, as ever, and holds it until the app has arrived.
5. When the caller runs on B itself, the answer names the router's own server, which holds the call until the app is there.

A does not pass the call on because B would have to believe A about an app A does not run. A router is believed only about
the apps of its own server, and that stays: nobody is believed about more than before, and the routing table needs nothing
new. "A call crosses once" stays true of each sending, as no router passes on a call that crossed to it. Nor is a call sent
again after any other failure: the app may have had it.

Every revision the agent runs gets a caller port, in a network or not, so a project added to one can call at once
(the router answers 403 until it is in one); the agent names the team's projects in `calls-hosts` as the routing table
lists them, rewritten in place so containers that mount it see the change. A revision keeps its port while it runs or
the routing table routes it (a frozen app wakes on the same one), and gives it up after. An app the router has not
taken the port for within three seconds starts without calls, its log saying why, and gets them when it next starts;
so does one that was running before its agent knew of calls.
