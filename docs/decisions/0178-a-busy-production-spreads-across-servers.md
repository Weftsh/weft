# 0178: A busy production spreads across the team's servers

Date: 2026-12-11. Status: accepted. Builds the second half of the PRD's Phase 4 with the channel between a team's
routers (decision 0167) in place of a WireGuard mesh. Changes decision 0093's relief for a production: a busy server's
production gets a spread rather than a move. Previews still move. Keeps decision 0024's placement as the app's home.

## Question

The PRD (Phase 4): "in v1 an app's replicas share one server, and from Phase 4 they spread across servers"; "Level 2,
servers. When a server crosses its threshold, the autoscaler adds a server. In v1 whole apps move to it; from Phase 4
new replicas of the busiest apps land there"; "Cross-server routing (Phase 4). A team's servers join an encrypted
WireGuard mesh. Every router holds the same routing table (replica locations and health, pushed over the agent
connection) and can forward any request to a healthy replica on any server". And its rules: "Workers default to one
replica; cron jobs run on an elected leader so they never run twice. WebSockets get sticky routing. Deploys roll
replica by replica behind health checks."

Until now an app ran on one server, its placement (decision 0024). Its replicas, added by the agent as load grew
(decisions 0035 and 0170), shared that server. When the server itself was busy, the autoscaler could move one of its
apps to a quiet server (decision 0093), which helped only a server with two apps or more. One app that filled its
server had nowhere to grow.

So what runs where once an app is on several servers? Which server builds it and runs its crons, workers and jobs? How
do visitors reach every server, and what happens when a router gets a request its own replicas cannot serve yet?
How does a spread end without refusing a visitor? And what happens when a server drains, dies or is deployed to with
several servers running one app?

## Decision

- **A production keeps one home and gains spreads.** Its placement stays where it is and is its home. The home builds
  its revisions. It is the elected leader, the only server where the production's crons run, its workers, its
  background jobs and a person's one-off commands. Electing it is what placement already does: one row in the store,
  moved only by a compare-and-set (decisions 0024, 0071 and 0177). A spread is the same production's web processes on
  another of the team's servers, for visitors only. Its agent takes the revision's build from the team's bucket, or
  builds it again from the same commit as a server that lacks a build does (decisions 0036 and 0039), and does not run
  the release command again. Previews do not spread. A preview is one person's to look at, and a busy server's preview
  moves (decision 0093). A private project does not spread either: its callers reach it at one server (decision 0167).
  Changed 21 December 2026: a production made private has its spreads ended with the change, and the moves loop ends
  within half a minute any left over of a project that is private or taken down. They were left standing, routed
  nowhere: the memory of each stayed taken on its server until every server of the production was quiet, which a busy
  one never is, and a failover chose that server as the copy already serving, and said so, where nothing ran.
- **A spread starts, serves, leaves and is gone** (`crates/domain/src/spreads.rs`, the `SpreadStore` port):
  - **Starting**: its own server's routing table names it the app's, so its agent takes the build and starts the app.
    The tables of the app's other servers name it running nothing: no router sends to it, but each believes the
    visitor it sends on while its replicas start.
  - **Serving**: its agent has said the current revision runs there (decision 0097), and the store has made it serving
    by a compare-and-set. Weft's names now point at it, and the routers of the app's other servers may send to it.
  - **Leaving**: the names have stopped pointing at it and the other routers' tables name it running nothing again, so
    none sends to it, but it still runs and still serves whatever reaches it.
  - **Gone**: once nothing can still send to it. The first pass that leaves none of the app's names at its server
    records when (`left_at`; where Weft publishes no names, the pass that first sees it leaving records it, as a move's
    `names_at` is). Since 28 December 2026 a name that the DNS provider refuses to take away from there keeps the spread
    leaving until the provider takes the change, as it keeps a move under way (decision 0071). It is gone once `LEAVE_WINDOW` (a move's forwarding window, ten minutes, well past a resolver's
    minute, `RECORD_TTL_SECONDS`) has run from then and every other server of the app has called in since, so each of
    their routers has fetched a table that sends it nothing. Only then does its routing table drop it, and its agent
    stop the app. The store refuses to make a spread gone whose names have not left it.
- **The autoscaler spreads the busiest production of a busy server.** A server is busy by decision 0093's signals,
  now also when it serves one app alone, if that app is a production that may spread and the server's own agent takes
  spreads. A server whose agent is from before spreads is not busy for one app alone: a server added for it would run
  its release or a later one, but nothing could spread from it, so the autoscaler would add servers it could never
  use. Its busiest production may then spread to one of the team's servers that is:
  - quiet, active, labelled `prod`, with room for the app, and not draining;
  - not already running the app;
  - running an agent that says it takes spreads (`spreads` in its hello).

  One spread is made per pass, then the policy's cooldown passes before the next. With no such server and a cloud
  connected, the autoscaler adds one (decision 0025), and the next pass spreads onto it. A team with no cloud
  connected still spreads across the servers it has, and ends spreads; nothing adds, moves or removes servers for it.
  Its pool is looked at only while it has two servers or more, one of them taking spreads, or a spread to end.
  A team whose cloud account has its autoscaler off gets no spreads either, and one in dry run only reads what the
  autoscaler would spread. The newest spread ends once every server running the app has been under the low watermark
  for the policy's sustained window and its requests are not forecast to rise. Each spread and each end writes one
  entry to the team's activity log, by `autoscaler` as its other changes are, what it did and why:
  - "spreading shop's production from srv_a to srv_b", because "srv_a's apps used 85%, 90% and 95% of its 2
    processors in the last 3 minutes, above 80%; srv_b is quiet and has room for it";
  - "shop's production leaves srv_b" (or, for one still starting, "stopped spreading shop's production to srv_b"),
    because "shop's production's servers (srv_a and srv_b) used no more than 30% of their processors in each of the
    last 3 minutes, and its requests are not rising".
- **Each change is one compare-and-set in the store**, judged as the store holds things then, under the lock the moves
  take. A spread is made only where it would still be made: not on the home, not on a draining or failed server, not
  where the app already runs, and only with the target's room counted again, beside its placements, its other spreads
  and its booked moves. A spread counts against its server's room as a placement does. No move takes an app to a
  server that spreads it, and no spread lands where a move holds room.
- **Names point at every server serving the app.** Weft's names for a production list the home and every serving
  spread whose agent is calling (decision 0050's zone already holds several addresses for a name), so resolvers share
  visitors between them. A server quiet as long as a failover waits drops out of the names (decision 0177), and the
  home stays named when none is left. A custom domain whose record is a CNAME to the app's name follows it. One at its
  apex, whose record is an A record, reaches the home alone, which sends on what it cannot serve. Under edge mode
  (decision 0086) the edge servers pass its connections to the app's servers in turn: the home first, then each serving
  spread whose agent is calling, an edge server that serves the app taking its own turns. An edge server whose spread
  is still starting, or already leaving, takes none: it passes every connection on, as no name or router sends to such
  a spread. A plain request on port 80 takes its turn the same way, and a request that came in over TLS on its turn
  here is answered here. Only an edge server whose agent takes spreads is told of the others; one from before them
  passes everything to the home.
  Changed 21 December 2026: an edge server's own requests (its crons, jobs and smoke tests) take no turn. They were sent
  on in plain HTTP every other time, answered with a redirect they do not follow, and the run was lost.
- **A router sends on what its own replicas cannot serve now.** Each server's routing table names, for a production it
  runs, the app's other serving servers and the revision each one's agent says runs there. The home is named first. A
  router whose own replicas of the routed revision are not up sends the request on to one of those servers that runs
  that revision. Its replicas may not be up because the spread is still starting, a deploy's new revision is not started
  there yet, or the app is restarting. The request goes over the channel between the team's routers (decision 0167): TLS
  1.3 on the router's HTTPS port, each end pinned to the other's router key, the visitor in `x-weft-hop-visitor`. The
  receiving router believes the visitor only from a server its own table names as running the same app, among its
  servers, by the key it proved itself with; a spread starting or leaving is named there too, running nothing. A request
  is sent on once at most: one that arrived over the channel is served where it lands, or held there while the app
  starts, as a wake holds it, and never sent on again. A WebSocket sent on stays on that one connection, and so on that
  server, until it closes: sticky. Load between servers is shared by the names. Each server's router shares its own load
  among its replicas, as before (decision 0035).
  Changed 24 December 2026: while the home moves (decision 0071), its new server and each spread name each other, and
  list each other's key, from the booking on, the new one as running nothing until the switch; the old one names the
  spreads until the move is over. They learned each other at the switch, which each reads at a moment of its own, so one
  that read it first, or last, sent a visitor to a router that refused it. For the same reason both ends of the move and
  every spread list a server that still forwards a custom domain of the app from an earlier move, a spread always, as a
  failover makes it the home with nothing said before; and both ends of an app's move are listed for calls in a private
  network until it is over (`specs/tla/SpreadMoves.tla`).
- **Deploys roll server by server.** A new revision goes live once its home has built and started it, as before. Each
  spread's table then names it, and the spread takes the build and starts it. Its old replicas, which its router no
  longer sends anything to, go out of service as the table moves on, as the home's do (`plan_processes`): unpublished,
  then stopped once drained. Until its replicas of the new revision pass their health check, its router sends that
  revision's requests to a server running it, the home first. A spread that cannot build the revision yet (the team has
  no bucket and the repository is out of its reach) sends every request on meanwhile, and asks for the build again in
  the next ten-minute round (decision 0039). `spreads.feature` holds both: a deploy rolling across a spread, and a
  failed home's spread becoming its home.
- **A drain ends the server's spreads in the same transaction.** One still starting ends at once, and one serving
  leaves. A draining server's own placements move as before (decision 0071).
- **A failover drops the spreads on a failed server**, which answer nothing and so leave nothing. When the failed
  server was the home, the failover makes a serving spread the new home, ending that spread in the same
  compare-and-set (decision 0177's `fail_over`). The app is then already running and serving there, so no visitor waits
  for a build, and the new home's agent takes over its crons and workers on its next table. Only with no serving spread
  is the app placed anew, as before.
  Changed 21 December 2026: whoever reads both reads where productions spread before where they are placed. They are two
  reads, and the failover changes both in one transaction: read the placements first and it could land between the two,
  so the new home's routing table named it as neither, its agent stopped the only copy left, and Weft's names pointed at
  the failed server until the next pass. The spreads first, it is read as both (`specs/tla/SpreadTable.tla`; the rule
  pack's `spreads-read-after-placements`).
- **The encrypted mesh is the channel between routers, not WireGuard.** The PRD names WireGuard. Every server already
  has a router key, and every router already reaches every other of its team's routers on its HTTPS port, encrypted
  and each end proven by its key (decision 0167). WireGuard would need a kernel module or `wireguard-go` run with
  `CAP_NET_ADMIN`, while an agent need not be root (decision 0078). It would need a UDP port opened in each server's
  firewall, including the locked-down ones Weft makes (decision 0108). And it would need keys handed out and rotated
  beside the router keys that already are. What a user gets is what the PRD promises: every router can send any
  request it cannot serve to a healthy replica on another of the team's servers, over an encrypted, mutually
  authenticated link. Each router holds the part of the team's table it needs: the apps it runs and every server
  running them. A router that runs no replica of an app never gets the app's requests, since the names do not point
  at it.
- **What shows.** The servers list says which apps run there as spreads ("shop (spread from srv_a)"). A deployment says
  every server it runs on ("running on srv_a and srv_b"), and a serving spread whose server says it runs none of the
  deployment yet as sending its visitors on ("running on srv_a; srv_b sending on"). The dashboard's servers page and
  the project's overview say the same.

`specs/tla/Spreads.tla` models it: one app whose home is A, spread to B and C and ended by a control plane that decides
on what it read and applies later, a server draining, any one server dying and the failover moving a dead home, a
deploy, and a request reaching a server by stale names and passed on by routers acting on stale tables. TLC holds
these claims:

- `HomeNeverSpread`: the home never holds a spread of its own app.
- `NoSpreadWhileDraining`: a draining server holds no spread starting or serving.
- `NeverSentTwice`: a request is sent on at most once.
- `NeverRefusedAfterGone`: no request is refused by a server whose spread has gone.
- `EveryRequestEnds`: every request ends: answered, refused, or lost with a server that died.
- `SettlesWhereStored`: in the end the app runs where the store says and nowhere else.
- `StepsInTable`: a spread's phase changes only by the model's table, which the domain's mirrors.

Six naive versions must break:

- `unchecked`: the store spreads where the plane chose without checking again.
- `abrupt`: a serving spread is gone at once, with no leaving.
- `early`: a leaving spread is gone while a name or a router may still send to it.
- `keep`: a drain leaves its server's spreads serving.
- `kept`: a failover makes a spread's server the home and keeps the spread.
- `again`: a router sends on a request another router sent it.

## Consequences

- An app can grow past one server. The PRD's two levels now both hold: replicas on a server first, as the agent adds
  them, then spreads across servers as a server crosses its threshold.
- A production with spreads costs a build fetched, or made again, on each server it spreads to. Its crons, workers,
  background jobs and one-off commands still run once, at its home.
- A server's memory counts its spreads. A server full of spreads takes no new placement, and its spreads leave when it
  drains.
- An agent from before this decision says nothing of spreads in its hello, so no spread is made on its server. Going
  back a release (decision 0175) ends nothing by itself. A spread on a server whose agent went back stops being
  served once its agent stops saying it runs the app, and the autoscaler's next pass ends it.
- An apex custom domain without edge mode gains from a spread only what its home sends on.
- `SpreadStore` is a new port with a fake, a contract suite and a Postgres table. Its migration only adds.

## Changed 24 December 2026: no spread of a production no other server can get the build of

A production deployed from a folder, in a team with no bucket, has its only build on its home (decision 0071). A spread of
it held room on a server and never served. The autoscaler makes none, and spreads the busy server's next production
instead. The same is asked again as a spread is made. So the look at a team with no cloud reads whether it has a bucket too.
A production that is spread already and is then deployed from a folder keeps its spread, which sends requests on to the home
until the app is quiet.

## Changed 24 December 2026: a spread serves only once its server has the certificates the home has

A spread served as soon as its app ran. Its router had asked for the app's certificates since the spread started, but
nothing looked at whether they came. With an authority that is slow or refuses, every second or third visitor got a
refused connection. Now a starting spread serves once its server says that the production's current revision runs there
and that it lacks no certificate the home has. The names looked at are those that show the live build: the production's
own name, its custom domains, and the preview name of its branch while that build is the branch's newest. In four cases
no certificate holds it up, and it serves as soon as the app runs, as before:

1. The home says nothing of certificates, or has none in force for the app: an agent from before decision 0210, or
   routers that serve no TLS.
2. The home has been quiet as long as a failover waits. The spread may have to take its place.
3. The spread's server does not say that it answers a challenge another router sent on to it
   (`answers_sent_on_challenges`). In edge mode its router may get no certificate until the spread serves, so waiting
   could last for good.
4. DNS gives the name other addresses, so its visitors come to neither server. The same goes for a name DNS gives no
   address, a custom domain whose record was removed, once the spread is two minutes old: a lookup that failed says the
   same as a name with no record, and the router looks again every 20 seconds.

A server's word keeps 1,000 hosts (decision 0210). One that is full holds no spread up for a name it leaves out.
A spread that waits holds its room on the server until the autoscaler or a drain ends it, as one whose app never starts
does. One that serves goes on serving, whatever its server says of a certificate later. `specs/tla/Spreads.tla` says it as
`ServesCertified` and `CertifiedServes`, and its broken version `uncertified` serves as soon as the app runs.
