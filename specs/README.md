# Specs

Two kinds of specification live here, and both are executable.

- `tla/`: formal models of the parts where two things happening at once can lose an app, a request or a
  server. Checked by TLC (`cargo xtask specs`, or `tools/check-specs.sh`) whenever a spec changes. Each model
  has a `<Name>MC.cfg` that must hold and, for each naive version worth keeping, a `<Name>MC.must-fail.cfg`
  (or `<Name>MC.must-fail-<what>.cfg`) that must break, so the check keeps its teeth.
- `features/`: user promises as Cucumber features, in the user's words. Run by cucumber-rs against the fakes
  (and Playwright for the dashboard). A scenario whose surface does not exist yet is tagged `@pending`.

| Spec | What it models | Checked |
| --- | --- | --- |
| `Placement.tla` | Apps placed on servers as agents ask for work (`crates/application/src/placing.rs`), each server and app a team's (decision 0041): agents asking about their team's builds, choosing from loads that may move between one agent's read and another's, passing by a server that is at work on a build (decision 0247), recording the placement of one new app at a time with a compare-and-set, claiming builds of the apps placed on them and ending those | **Yes**, every CI run that touches a spec: every state of `PlacementMC` (2,560 of them: four servers and two apps in two teams, two builds each, loads that move twice), with every build claimed, and of `PlacementAtWorkMC` (25,968: one team, three apps, and two servers of which one may be at work for ever), with a build of every app claimed. Five naive versions must break: recording the placement with a plain write, weighing every team's servers (an app starves), also asking about every team's builds (another team's server builds it), choosing without asking who is at work, and placing every waiting app on the server that asks (either way an app waits for a server that never comes back) |
| `Idempotency.tla` | Writes sent with an idempotency key (`bins/control-plane/src/idempotency.rs`, decision 0031): several requests with one key from one caller, at once or one after another, some with another body; each takes the key, runs, and records its answer; a run that fails before its write gives the key back, one that fails after it began does not; the control plane crashing mid-request | **Yes**, every CI run that touches a spec: every state of `IdempotencyMC` (1,624 of them: three requests, two bodies), with every request answered unless a crash cut it off. Three naive designs must break: checking for the key and taking it in a second step, giving a crashed request's key back, and giving the key back after any failure |
| `Replicas.tla` | Replicas of one app on one server (decision 0035): the agent starting a new revision's replicas and checking their health, publishing the healthy ones, scaling in, and stopping what it no longer wants; the router reading the routing table, matching each request to a revision and sending it to a published replica of it; requests completing throughout; production moving to the new revision | **Yes**, every CI run that touches a spec: every state of `ReplicasMC` (1,226 of them: one replica serving, a deploy that may start two, one request matched or in flight at a time). Six naive agents must break: one that stops without draining, one that publishes before the health check, one that moves production before a new replica is published, one that may unpublish and stop the last healthy replica, one that unpublishes the old revision as soon as production moves, and one that asks the router only what its table names |
| `ServerLifecycle.tla` | A server Weft makes in a team's cloud account, from the reservation under the account's limit to the machine's removal (decision 0038): two control planes reserving, asking the provider (whose answer may be lost), recording the machine and crashing between any two steps; first boots that call in or never do; placement, draining, retiring, the boot deadline's tombstone, destroying, a person removing a server whatever phase it is in, and the account's owner deleting a machine at the provider; every pass listing the provider to settle lost answers. The phases it moves through equal `crates/domain/src/server_phase.rs`'s table (a conformance test) | **Yes**, every CI run that touches a spec: every state of `ServerLifecycleMC` (18,816 of them: one team, two servers, two control planes, a limit of one, one crash), of `ServerLifecycleTeamsMC` (57,232: two teams with a server each, passes for either team) and of `ServerLifecycleAccountsMC` (1,980: a team's second account, in every mode the two may be set to), with liveness. Ten naive versions must break, one of them in two ways: one that frees the reservation when the answer is lost, one with no boot deadline, one that gives up on a silent server without the tombstone, one that never lists the provider, one that forgets a quiet server in no list with an app placed on it, one that keeps its place for ever once it is retired, one whose pass for one team settles and destroys another's servers, one that looks only at the account it adds servers in, one that gives up on servers in a dry run, and one where a person's removal destroys at once, with no tombstone and no settling, which loses an app just placed and forgets a machine that runs |
| `Deploys.tla` | Production deploys of one project (decision 0040; `crates/application/src/deployments.rs`): deploys made in order, builds finishing ready, failed or skipped (decision 0068) in any order, the control plane that hears one finish deciding whether it goes live and applying that with a compare-and-set, a person rolling back and promoting at the same time, a control plane stopping once the queue has a build's end or before production has moved, its server reporting again or gone for good, and the queue handing out what nobody was told | **Yes**, every CI run that touches a spec: every state of `DeploysMC` (218,526 of them: three deploys, two acts by a person, two revisions kept) and of `DeploysReportsMC` (43,734: two deploys, two acts, one end lost on the way, one server gone and one report repeated), with liveness. Eight naive designs must break: promoting every ready build as it finishes, checking "newer" but letting a build override a rollback, judging "newer" against an earlier read, taking a repeated report as done though production never moved, promoting on every repeated report, waiting for a report whose server is gone, calling a build ready that the queue alone knows of, and letting a promotion made late pass a person's own |
| `GoingLive.tla` | What a page, or an agent that waits for its deploy, shows of a deploy of production, and when it may stop asking (`going_live` in `crates/domain/src/revision.rs`, `untilNext` in `web/dashboard/src/deployments.tsx`): the control plane keeps that the build is ready and moves production to it after, a person may put production elsewhere meanwhile, and a read lands at any moment | **Yes**, every CI run that touches a spec: every state of `GoingLiveMC` (14 of them), with liveness. Two broken versions must break: one that asks only while the deployment is building, and one that asks until it is live |
| `Rebuild.tla` | A server building again a routed revision it has no build of (decisions 0036 and 0039; `crates/application/src/rebuilds.rs`): its data folder lost and made anew, the agent saying what it lacks, two control planes reading the clock's round and queueing a rebuild late, the queue's insert-if-absent and its one-pending rule, attempts that fail outright or lose their lease, rounds passing; and a revision deployed from a folder, with no commit to build from (decision 0096), whose copy comes to the team's bucket late, again or never, and which another server may write over | **Yes**, every CI run that touches a spec: every state of `RebuildMC` (51,805 of them: two folders, three rounds, two control planes, two failures) and of `RebuildFolderMC` (20,061, with no commit: two folders, two rounds, two control planes, one failure), with liveness. Three naive designs must break: keying by folder alone, keying by round with nothing holding a folder to one job at a time, and building the branch where the bucket has no copy |
| `Promotion.tla` | Production pointed at a deployment whatever it was made as (decision 0036; `crates/application/src/promoting.rs`, `crates/application/src/rebuilds.rs`): promotes and rollbacks between one made as production's and one made as a preview, production moving or failing over to another server, or never placed, and each server asking to build again what it is routed to and lacks, which none can for a preview deployed from a folder | **Yes**, every CI run that touches a spec: every state of `PromotionMC` (1,854 of them: three servers, three promotes, two moves), with production's server always coming to have the build of what production serves where it can be built again. A rebuild judged by what the deployment was made as alone, a promote that places nothing, and one that places a folder's preview where it cannot be built, must break |
| `BuildServers.tla` | The deploys of one app, the older first, each built on another of the team's servers and run on the server the app is placed on, which carries the label build or not (decision 0094; `crates/application/src/builds.rs`): the deploy's job claimed by the app's server alone; a prebuild queued beside it, claimed by an online build server that is not at work while the deploy's job waits, and kept in the team's bucket (an upload may fail); build servers going offline and coming back and losing their lease; every server going to work on other jobs and coming back; a revision that builds or fails wherever it is built; and any server of the team writing something of its own where the build is kept (decision 0227) | **Yes**, every CI run that touches a spec: every state of `BuildServersMC` (34,084 of them: one deploy, an app's server with and without build, two build servers, two attempts, three times one goes offline or comes back, twice a server goes to other work) of `BuildServersTwoMC` (68,876: two deploys, an app's server with and without build, one time each) and of `BuildServersSlipsMC` (18,084: two deploys, one of them with a deployment and a job that disagree), with every deploy that has a job ending. Fourteen naive versions must break: ready when the prebuild is done, the app's server not waiting for the prebuild, building again after it failed, waiting for it with no build server online, taking the deploy's job once every build server is away though one still holds the prebuild, claiming the prebuild after the deploy's job was taken, running whatever the bucket holds, and, where the app's server carries build, building at once though another holds the prebuild, waiting for one that is only queued, taking the newer deploy while the older one is with its builder, and, whether it carries build or not, building the newer one ahead while the app's server builds the older, counting one whose job was never queued, holding the job of one that has ended, and counting one kept ready no more though a server is at work on it still |
| `FolderUpload.tla` | One folder's upload, deployed from the CLI (decision 0096; `crates/domain/src/upload.rs`, `crates/application/src/uploads.rs`): the archive sent by a URL that stops working within the hour, several deploy requests naming it at once through two control planes, each marking the record deployed by compare-and-set, the build fetching the archive and removing it then its record once over, and the control plane's sweep removing an upload nobody deployed after its hour or one whose build never ended after a day, the archive first, then the record, a removal that fails tried at the next pass | **Yes**, every CI run that touches a spec: every state of `FolderUploadMC` (672 of them: three deploy requests, a sweep that may fail, the project deleted at any moment). Five naive versions must break: a deploy that checks then sets, a deploy that takes an upload past its hour, a sweep that removes the record before the archive, a URL that works past the hour, and a deletion of the project that deletes the record |
| `GoneProject.tla` | What is written for a project as it is deleted (decision 0193; `crates/adapters/postgres/src/project_deletion.rs`, `pool.rs`, `moves_booking.rs`, `spreads.rs`): the deletion's one transaction, statement by statement, beside requests that read the project before it went and place its app, book its move, spread it or switch its move, each in a transaction of its own under the pool's lock, any of which may stop part way | **Yes**, every CI run that touches a spec: every state of `GoneProjectMC` (42,598 of them: two claims, a booking and a switch, each made twice) and of `GoneProjectSpreadMC` (5,690: a claim, a booking and a spread), with every request and the deletion ending. Three naive versions must break: a write that asks nothing, one that asks whether the project was deleted without holding its row, and one that holds the row and asks in the same statement |
| `DiskReports.tla` | One server's report of what its apps wrote to disk, sent twice at once (decision 0082; `crates/adapters/postgres/src/disk_writes.rs`): each kept in one transaction of two statements, the first holding the rows it names and taking back those with nothing written, the second writing the others | 20,982 states, whatever the two reports say of three rows and whichever were there before, with both kept in the end. Two naive versions must break: one that takes the rows in the order each report has them, and one whose first statement holds only the rows it takes back |
| `Lifecycle.tla` | One app across two servers (`crates/domain/src/lifecycle.rs`): build, serve, idle, checkpoint and upload, freeze, a wake that may land on the other server, the local restore when a request beats the upload, the cold-start fallback, crashes, redeploys, a lapsed subscription; requests arriving in every state and the router's hold timeout | **Yes**, every CI run: every state of `LifecycleMC` (689 of them, three requests, two servers), with held requests always answered. Marking Frozen before the upload is confirmed must break |
| `Autoscaler.tla` | The server pool (`crates/domain/src/autoscale.rs`): two control-plane instances each deciding (scale out, drain, undrain, destroy, relieve a busy server by moving one of its apps to another active server, decision 0093, or move an app from a full server to an emptier one to even them out, decision 0246) from what they read and applying later, while the scheduler places waiting apps and moves apps off draining servers, new servers boot, and a move that evens out is switched or cancelled. Thresholds and load are abstracted: any proposal the policy's guards allow. Each server takes some kinds of app, and a person may change which at any time (decision 0024). An app deployed from a folder in a team with no bucket has its only build on its server, and a deploy may make any placed app one, or one no more (decision 0071) | **Yes**, every CI run that touches a spec: every state of `AutoscalerMC` (53,964 of them: three server ids against a limit of two, two apps of one kind, two instances) and of `AutoscalerKindsMC` (17,760: a production and previews, either from a folder at times, one instance), with every waiting app placed while a server takes it; and of `AutoscalerEvenMC` (14,800: a settled pool of two unequal servers, two apps, one from a folder at times, two instances), with evening out coming to an end. Seven naive versions must break: applying decisions without the re-check (past the limit), re-checking all but a relief (its app lands on a server destroyed meanwhile), re-checking all but a relief's label (its app lands on a server that takes its kind no more), re-checking all but whether a server has an app's only build (that server is drained), evening out whenever the other server is emptier (an app goes back and forth for ever), booking such a move without looking again (the emptiest server becomes the fullest), and choosing a cancelled app again at once (no other ever moves) |
| `CloudLimit.tla` | An account's server limit changed while servers are reserved under it (decision 0073; `crates/ports/src/clouds.rs`, both stores): control planes reading the account and then reserving a server, servers removed, and a person setting the limit, disconnecting the account or connecting it again at any moment | **Yes**, every CI run that touches a spec: every state of `CloudLimitMC` (4,614 of them: two planes, three server ids, limits of one to three), deadlock checking on. Three naive versions must break: a reservation against the limit its plane read before, a limit set below the servers kept, and an account disconnected on a look at its servers taken before |
| `Allowance.tla` | How many projects, or servers, a team adds in a day on a hosted control plane (decision 0088; `crates/ports/src/allowance.rs`, both stores): control planes taking a slot in the team's allowance and then adding the thing, giving the slot back when it is refused after all, or stopping between the two; things removed; time passing | **Yes**, every CI run that touches a spec: every state of `AllowanceMC` (32,325 of them: two planes, three things, two a window of two ticks, the clock to four). Two naive versions must break: a count and a write in two steps, and a count of what is there now |
| `Takedown.tla` | Taking an app down and putting it back (decision 0089; `crates/ports/src/abuse.rs`, both stores, `crates/application/src/names.rs`): the operator taking a project down and restoring it, the reputation check on every control plane taking down what Web Risk lists, control planes' DNS passes reading where apps run and publishing part way through each other's, a deploy let through before the takedown going live after it, the listing coming and going, and what the project's team was last told | **Yes**, every CI run that touches a spec: every state of `TakedownMC` (330 of them: two planes making passes, two running the check), with passes fair. Three naive versions must break: a check that reads and writes in two steps, a takedown that removes the name once while the zone ignores takedowns, and a change told to the team in a step after it |
| `ServerOffline.tla` | A server going offline and coming back, told to its team once each (decisions 0074 and 0177; `crates/ports/src/tells.rs`, both stores, `crates/application/src/offline.rs`): control planes looking at the server with no lock between them while its agent goes quiet, goes for a minute and calls again, and failing it over when its router does not answer either, each failover whose move took telling the team it went offline then | **Yes**, every CI run that touches a spec: every state of `ServerOfflineMC` (232,108 of them: two planes, the agent calling again up to three times, its router answering or not, a write of the store's failing), deadlock checking on. Five naive versions must break: a change made before its entry is written, a plane that writes what it decided from its own read, a store that takes the plane's read of the last call, a server judged back by the minute alone, and a failover that tells nothing |
| `ServerFailover.tla` | A failed server's apps started on the team's other servers (decision 0177): control planes reading where apps are, which servers' agents are quiet and whether the server's router answers, choosing an app and a target with room, and asking the store to fail it over, while the server's agent dies or is cut off and comes back, its router stops and answers again, and every control plane goes down and comes back; agents firing crons only from a table fetched in the same check | **Yes**, every CI run that touches a spec: every state of `ServerFailoverMC` (13,812 of them: two planes, two apps on one server, two servers with room for one each, four changes), with every app off a dead server in the end. Five naive versions must break: a store that takes the plane's read of who is quiet, one that does not check where the app is, one that does not count room again, an agent that fires crons from its last table while cut off, and a control plane that fails over as soon as it is back from an outage |
| `Spreads.tla` | A busy production served from several of a team's servers (decision 0178): a control plane spreading the app from its home to other servers and ending spreads, deciding on what it read and applying later, each spread starting, serving, leaving and gone, while a server drains, any one server dies and the failover moves a dead home, a deploy lands, an authority gives each server the app's certificates when it likes or never, and a request reaches a server by stale names and is passed on by routers acting on stale tables | **Yes**, every CI run that touches a spec: every state of `SpreadsMC` (371,794 of them: one plane, an app homed on one of three servers, one request, three changes), with every request ending and the app settling where the store says. Seven naive versions must break: a store that does not check the chosen server again, a spread that serves without the certificates its home has, a spread gone with no leaving, one gone while a name or a router may still send to it, a drain that leaves spreads serving, a failover that keeps the spread on the new home, and a router that sends on a request sent to it |
| `SpreadTable.tla` | One server's routing table built while the store changes (decision 0178; `TeamReading::read` in `bins/control-plane/src/http/routing_read.rs`), which `Spreads` reads in one step: where the app is placed and where it spreads read one after the other, as `bins/control-plane/src/routing_reads.rs` reads the stores in memory (Postgres is asked for both in one statement, `crates/adapters/postgres/src/routing_look.rs`), as moves switch, spreads start, serve, leave and go, and a failover makes a serving spread the home in one transaction | **Yes**, every CI run that touches a spec: every state of `SpreadTableMC` (44 of them: one app and one server). Reading the placements first must break |
| `SpreadMoves.tla` | Whom each router believes about a visitor while the home of a spread production moves (decisions 0071 and 0178; `routing_read.rs`, which reads the table's parts, and `routing_spreads.rs` and `routing_moves.rs`, which build it, in `bins/control-plane/src/http`, held to it by `routing_spread_moves_tests.rs`): the move booked, staged, cancelled, switched and over, there and back; the old home, the new one, a spread, and a server that forwards a custom domain from an earlier move, each acting on a table it read earlier and that was built in two reads; the home failing at any time and the spread becoming the home; and visitors sent on from router to router meanwhile | **Yes**, every CI run that touches a spec: every state of `SpreadMovesMC` (53,588 of them: one app, two homes, one spread and one forwarding server), with liveness. Five naive versions must break: the new home and the spread learning each other at the switch, the old home forgetting the spread there, the new home learning of the forwarding server there, the old one forgetting it there, and the new home named as running the app from the booking on |
| `CallsAcross.tla` | How a call in a private network that crosses to another server gets through a move of the app it calls (decisions 0167 and 0071; `answer` in `bins/router/src/calls.rs` and `send` in `crossing.rs`, held to it by `calls_across_tests.rs`, with three routers): a caller on a server with no part in the move and one on an end of it; the move booked, staged, cancelled, switched, started and over, there and back; the app stopped on one server and started on the other, or never; each router acting on a table it read earlier and that was built in two reads, one of them perhaps from before the booking; the call held, told that the app moved, sent again, given up after its wait, or its answer cut off | **Yes**, every CI run that touches a spec: every state of `CallsAcrossMC` (163,312 of them: one app, three servers, one call at a time), with every call ending. Six naive versions must break: refusing a call that crossed while the app moves (the code of today), the old server passing it on, sending it again after the app may have had it, sending it to a server the sender's table does not name, sending it to the app before it has arrived, and holding it for as long as the old server forwards |
| `SpreadCallers.tla` | Which server a router believes about which app called, in a private network, while that app spreads and moves (decisions 0167, 0178 and 0071; `Places` in `bins/control-plane/src/http/routing_calls.rs`, held to it by `routing_calls_tests.rs` and `routing_spread_moves_tests.rs`, and `runs_on` in `bins/router/src/crossing.rs`, by `crossing_tests.rs`): a spread starting, serving, leaving, gone or ended at once; a move booked, cancelled, switched and over, there and back; the home failing and the spread becoming the home; copies of the app coming up and stopping on each server; the router acting on a table it read earlier and that was built in three reads; and calls on their way meanwhile, by the production and by a preview of the same project on another server | **Yes**, every CI run that touches a spec: every state of `SpreadCallersMC` (49,596 of them: one production, its two homes and one spread, one preview, one router), with every call ending. Seven naive versions must break: believing the home alone, a spread only while it serves, a move's new server from the switch on, its old one until the switch, a spread's server about every app of the project, any server of the team, and a table that reads the placement before the spreads |
| `CallMoves.tla` | A call in a private network to an app that moves between servers, made by an app on the server it leaves or on the one it moves to (decisions 0167 and 0071; `answer` in `bins/router/src/calls.rs`, held to it by `calls_moves_tests.rs`): each router looking again and again at a table it read earlier and that was built in two reads, holding the call, sending it to the other server or matching it to its app; the move booked, staged, cancelled at any point before the switch, switched and over; the app stopped on one server and started on the other. `Moves` has the same of a visitor | **Yes**, every CI run that touches a spec: every state of `CallMovesMC` (1,816 of them: one app, two servers, one call at a time), with every call ending. Five naive versions must break: refusing a call while the app moves, sending a forwarded app's call to where the same table places it, holding a call on the new server until the app arrives though it still runs on the old one, sending on a call that has crossed, and stopping the app though a call is matched to it |
| `AlertOutbox.tla` | One alert mailed to a team's confirmed addresses (decision 0100; `crates/ports/src/alerts.rs`, both stores, `crates/application/src/alerts.rs`): control planes claiming it under a lease, mailing the addresses not yet mailed one at a time, each only while their own lease has time left, telling the store after each, a relay refusing a mail, control planes crashing, or stalling past their lease with a mail sent and not yet told, letting go of a claim whose lease ran out, and the alert given up after its last claim | **Yes**, every CI run that touches a spec: every state of `AlertOutboxMC` (3,938 of them: two control planes, two addresses, three claims, one crash or stall), with every alert ending. Two naive versions must break: mailing every address on each claim, and sending after its own lease ran out |
| `LogsLeaving.tla` | Log lines on their way to PostHog (decision 0262), in either of the control plane's two buffers, which share nothing: its own lines (`bins/control-plane/src/posthog_logs.rs`) and those from servers (`bins/control-plane/src/server_lines.rs`). Requests on many threads putting lines in one buffer that never waits, each that finds it full, or that is not let in because its server is past its limit or no line could be made of it, counted a step later; one loop sending batches, each tried once, that PostHog takes, refuses or never answers; and the loop telling of what was dropped, at most once a minute, while requests go on or stop | **Yes**, every CI run that touches a spec: every state of `LogsLeavingMC` (2,589 of them: six lines, a buffer of two, batches of two), with every line sent or told of. Three naive versions must break: reading the count and setting it to nothing in two steps, putting the line that tells of it in the buffer too, and telling only as a batch ends |
| `LinesSwitch.tla` | The agent's own switch for its lines (decision 0939; `bins/agent/src/lines_leaving.rs`): threads that see it on and put their line in one buffer a moment later; one thread sending what waits; a team changing its mind at the control plane; and that word reaching the agent in the answers to a claim and to a batch, which are on their way side by side, late, or never | **Yes**, every CI run that touches a spec: every state of `LinesSwitchMC` (2,676 of them: two threads, three lines, a team that changes its mind up to four times), with every agent of a team that leaves it off stopping. Three naive versions must break: putting a line in without looking at the switch again, keeping what waited for the next time it is on, and letting the answer to a batch turn it on. `lines_leaving_tests.rs` holds the agent to them |
| `RouterLines.tla` | The router's own lines on their way to the agent beside it (decision 1336; `bins/router/src/lines_leaving.rs`, `bins/agent/src/router_lines.rs`): two routers that each look a socket's path up and hand a line over a moment later; an agent that makes the socket after it saw the switch on, reads it, keeps a line a step later and takes the socket away; a switch that turns at any moment; an agent that ends and is started again, or stands still for ever with the socket in its hand | **Yes**, every CI run that touches a spec: every state of `RouterLinesMC` (14,812 of them: two routers, three lines, a socket with room for one, a switch that turns four times, one restart). Four naive versions must break: a router that waits for room, a line kept because the switch is on as it is read, a socket kept through a turn nobody saw, and an agent that leaves the file of the one before it. `router_lines_tests.rs`, `lines_leaving_tests.rs` and `tests/lines.rs` hold the two programs to them |
| `AliasSwap.tla` | A project's production alias (`crates/domain/src/alias.rs`): builds finishing ready, failed or skipped, two actors each reading the alias and promoting or rolling back with a compare-and-set, a bounded rollback history, and image garbage collection alongside | **Yes**, every CI run that touches a spec: every state of `AliasSwapMC` (98,191 of them: three revisions, two actors, one revision kept for rollback), deadlock checking on. A collector deleting from what it read earlier must break |
| `PreviewRemoval.tla` | When a branch's preview goes, and that nothing production needs goes with it (decision 0258). Built so far: a removal's own step, `remove_branch` of `crates/ports/src/deployments.rs`, and the routing tables, both held to it by `crates/testkit/src/deployment_store_removed.rs` for the fake and Postgres, and by `tests_removed.rs` on Postgres beside other writers; a person's or an agent's request, which reads the newest and removes up to it (`remove_preview` of `crates/application/src/previews_removing.rs`), held to it by `previews_removing_tests.rs`, with a deploy after each of its reads; and what a promote, a rollback and a build that ends make of a removed deployment (`promotable` and `go_live_if_newest` of `crates/application/src/deployments.rs`), held to it by `deployments_removed_tests.rs`, with a removal after each of their reads, and by `builds_removed_tests.rs`; and GitHub's deletions, pushes and changed variables with the pass 7 days on (`crates/ports/src/deleted_branches.rs`, `bins/control-plane/src/http/github_deleted.rs`, `bins/control-plane/src/deleted_branches.rs`), held to it by `crates/testkit/src/deleted_branches.rs` for the fake and Postgres, by `tests_deleted_branches.rs` on Postgres beside pushes and other control planes, and by `github_deleted_tests.rs`; and the bucket's passes (`crates/ports/src/bucket_passes.rs`, `crates/application/src/bucket_clearing.rs`, and `may_keep` of `sealing.rs`), held to it by `crates/testkit/src/bucket_passes.rs` for the fake and Postgres, and by `bucket_clearing_tests.rs`, with anything between the steps of two passes: pushes of a new commit, of one the branch had, delivered twice, or that build nothing, each calling a waiting removal off, looking and writing its deployment as separate steps; GitHub saying the branch was deleted, once or twice, and 7 days passing; a person removing the preview, deploying the branch by hand or changing a variable; builds that end after their deployment was removed; promotes and rollbacks that read the alias, then write it; a preview promoted, which production waits for a build of its own of, and that build made again as a variable changes; the server and the bucket's passes each deleting builds (which are gone, `gone` of `crates/ports/src/deployments.rs`, is held to `Gone` by `deployment_store_removed.rs`), and an archive that arrives late; two control planes, either of which may stop between two steps | **Yes**, every CI run that touches a spec, in six models: every state of `PreviewRemovalMC` (241,575 of them: GitHub, a person and production, two deployments of the branch) and of `PreviewRemovalBuildsMC` (405,485: a person, production and the builds), and, with liveness, of `PreviewRemovalGitHubMC` (22,345: without production), of `PreviewRemovalBucketMC` (3,424: one deployment), of `PreviewRemovalPromoteMC` (7,726: a promoted preview) and of `PreviewRemovalPromoteAgainMC` (15,458: its build made again, one control plane). Sixteen flawed versions must break: a removal by the branch's name alone, after 7 days or as a person asks, a pass that trusts what it read, a pass that takes as much as a person's request in hand, a push that calls a removal off only as it arrives, one that builds nothing and does not call it off, a changed variable that deploys a preview whose removal waits, a push taken as delivered twice by a removed deployment's commit, a removal a promote does not notice, a promote that reads the deployment before the alias, routing tables that do not look at what was removed, a build deleted though production keeps it, a removal that marks production's build of a promoted preview, such a build begun as removed as its preview is, a bucket cleared once, and one whose last pass is a day after the removal |
| `JobLease.tla` | One job handed to agents under leases (`crates/domain/src/job.rs`): agents claiming, renewing, finishing, crashing, and losing the network and coming back after their lease ran out; leases ticking down; the last attempt expiring | **Yes**, every CI run that touches a spec: every state of `JobLeaseMC` (991 of them: two agents, three attempts, two renewals per attempt), with every job settling. Accepting a report from any agent that was working on the job must break, and so must a finished job taking one of the same outcome from any of them |
| `RunOnceMC` (of `JobLease.tla`) | A one-off command's job (decision 0083): the job lease with one attempt, as `JobKind::Run` is queued | **Yes**, every CI run that touches a spec: every state of `RunOnceMC` (163 of them: two agents, one attempt, two renewals), with every run settling and never two servers at work on it. A run tried as often as a build must break |
| `BackgroundJobs.tla` | One background job delivered to its app (decision 0057; `crates/domain/src/background_job.rs`): agents claiming it once it is due, POSTing it to the app and reporting the answer; failures and leases that run out putting it back to wait out a backoff; the last attempt's failure making it dead; agents crashing, losing the network and answering long after; production moving between servers; a slow app answering a delivery its successor already replaced | **Yes**, every CI run that touches a spec: every state of `BackgroundJobsMC` (881 of them: two agents, three attempts), with every job settling. Three naive control planes must break: one that takes a report from any delivery still under way, one that retries for ever, and one that hands a job out before its backoff has passed |
| `AgentUpdate.tla` | A staged agent update, whose claims are in `AgentUpdateClaims.tla` (decision 0069; `crates/domain/src/rollout.rs`): two control planes keeping the rollout in one record, each working from what it last read and writing by compare-and-set; servers told to take the release in the answer to a claim and acting on it later, reporting healthy or not, failing to start, vanishing, calling in late or never asking for work; the hour each server runs the release before more take it, and the quiet hour after which others stand in for one that never asks; a server that says within its hour that the release broke its apps; an unhealthy report, or silence after taking it, holding the release back from that server's own team, whose servers go back, and unhealthy servers of two teams or the kill switch halting it for everyone, until it has finished, when only the kill switch does. A good release, a bad one, and one that fails on one team's servers or some of each, or runs there and breaks the apps, are explored, and control planes out of every server's reach for a while | **Yes**, every CI run that touches a spec: every state of `AgentUpdateMC` (12,229 of them: three servers of two teams, one first reached by each stage, the last free to vanish, and two control planes), of `AgentUpdateAwayMC` (13,468: the same servers and one control plane that is out of their reach once), of `AgentUpdateTeamsMC` (32,198: four servers of two teams, one that may never ask for work, one free to vanish, one that may call in late) and of `AgentUpdateAppsMC` (8,582: the same four, on some or all of which the release breaks the apps), with halted and held-back servers rolling back and the release reaching every other server it runs on. Advancing without waiting for health reports, advancing before the servers a stage reaches have taken the release, or before they have run it for an hour, counting the quiet hour from the last take, finishing as the last stage begins, writing a stale read over the record, answering "take it" before the record says so, halting for everyone at one unhealthy server, waiting for one that never asks, passing over what servers say of their apps, leaving one that says so late on the release, and holding the control planes' absence against the servers must each break |
| `AgentRelease.tla` | Which release the agents' rollout is of (decision 0069; `crates/application/src/agent_updates.rs`): control planes that name one each, in any order and at once, as when one replaces another or is started again, each reading the one record and then putting its own release's rollout there or going on with the one it finds, by compare-and-set; the kill switch pressed on any of them at any moment | **Yes**, every CI run that touches a spec: every state of `AgentReleaseMC` (4,168 of them: three control planes, two naming one release and one the release before it). Leaving the record as it is when no server has to move to the release named, and putting a control plane's own release back whatever took its place, must each break |
| `RolloutTold.tla` | A team told once that a release broke the apps of a server of its (decision 0069; `TellsOfRollout` in `crates/ports/src/tells.rs`, both stores, `crates/application/src/agent_updates.rs`): control planes hearing the server say so again and again, each working from what it last read of the rollout, while other claims save the record, the server's hour ends, another release is named, a write fails or a control plane stops between any two steps | **Yes**, every CI run that touches a spec: every state of `RolloutToldMC` (29,553 of them: two control planes, two rollouts one after another), deadlock checking on. Two naive versions must break: the rollout saved first and the word written after it, and the word written whether or not the save took |
| `SpreadEnded.tla` | A team that reads in its activity log that a deploy's memory ended a spread of its production (decisions 1028 and 0029; `hand_memory` in `crates/ports/src/figures.rs`, both stores, `claim_for` in `crates/application/src/builds.rs`): control planes handing out one deploy after another, each with more memory, to a spread that has room for it or not, while a claim fails after the hand-out, a control plane stops there, and the autoscaler spreads the production again | **Yes**, every CI run that touches a spec: every state of `SpreadEndedMC` (238 of them: two control planes, two deploys after the first), deadlock checking on, with liveness. Three naive versions must break: the entry written once the claim is done, written also when the claim fails, and written at every hand-out of the deploy that ended the spread |
| `SshKey.tla` | A server's SSH key rotated and revoked (decision 0070; `crates/application/src/ssh_key.rs`): the control plane's store, changed by compare-and-set, and the lines the server's sshd honours, the owner's own among them; two rotations and a revocation at once, each SSH run signing in at one step and changing the file at a later one; a server that may not honour a line added; a revoked key replaced by one for the owner to add by hand | **Yes**, every CI run that touches a spec: every state of `SshKeyMC` (2,108 of them: two rotations and a revocation), with every run ending. Five naive versions must break: tidying every line marked as Weft's, swapping without signing in with the new key, removing the old key signing in with the new one, a rotation that lost leaving its key, and a revocation that removes the key before forgetting it |
| `SshKeyGivenUp.tla` | When Weft gives its SSH key to a server up by itself (decision 0251), beside the rotations and revocations of `SshKey.tla`, which it extends: installs over SSH (stamped, begun in one step of the store while the key they read is still held, signing in twice, ending well or badly or cut off), installs by the script, made at one time and run later or never, the agent's calls with an install's key and with the server's own, the team's choice to keep the key, the stamp a rotation takes when it finds no key, and a turn on each of two control planes that forgets a key that is due and then takes its line off, or does not come to it | **Yes**, every CI run that touches a spec: every state of `SshKeyGivenUpMC` (85,437 of them: an install over SSH, one by the script, a rotation and a revocation) and of `SshKeyGivenUpTwoMC` (35,240: two installs over SSH and one by the script) and of `SshKeyGivenUpRotatedMC` (9,695: an install over SSH, one by the script and a rotation that nobody follows with a revocation), all with liveness. Ten broken versions must break: giving up while an install runs, reading that the key is due and forgetting it in two steps, an install that begins without asking whether its key is still held, counting an install as failed while it can still sign in, not looking at the mark, taking `install_keys.used` as the mark, giving up after an install that failed, a rotation that forgets the choice to keep the key, one that moves the mark of the key it replaces, and an install cut off that counts as running for ever |
| `AuthSession.tla` | Preview sessions at a router (`crates/domain/src/session.rs`): people signing in through the control plane, being removed from the org, revocations reaching the router while the control plane goes up and down, requests decided by the router alone | **Yes**, every CI run that touches a spec: every state of `AuthSessionMC` (72 of them, two people), with every revocation arriving. Two naive routers must break: one that caches whom it let in, one that fails open during an outage |
| `AskedAtGitHub.tla` | A yes given at GitHub to one request of a browser's session (`bins/control-plane/src/http/asked_at_github.rs`, `use_up` in `codes.rs`; held by `asked_at_github_tests.rs` for the command line, `oauth_github_tests.rs` for an MCP client and `add_member_tests.rs` for a member): signing the command line in, full access for an MCP client, adding a member. A browser that may hold a session of somebody else than who sits there, GitHub naming whoever is signed in there or nobody, a request coming back twice at the same moment with whatever answer the browser holds, its time running out, the person leaving the team while at GitHub, and the control plane crashing between taking the nonce and doing what was asked | **Yes**, every CI run that touches a spec: every state of `AskedAtGitHubMC` (22,888 of them: two requests, two people, three browsers, one crash), with every request ending. Six shortcuts must break: the session alone, not comparing whom GitHub named, looking the nonce up and keeping it in a second step, a yes that says who and not what for, not looking at the team and the time again once the nonce is taken, and one request kept for a browser |
| `MembershipRefresh.tla` | GitHub organisation membership read again on a refresh (decision 0072; `crates/domain/src/account.rs`): a person signing in through GitHub, which says whether they are in the organisation; the control plane signing preview grants from what their session read; the router letting requests in on a grant alone; GitHub dropping them from the organisation, and taking them back, at any time and telling nobody; the clock running on | **Yes**, every CI run that touches a spec: every state of `MembershipRefreshMC` (4,410 of them: one person, a window of two ticks, sessions of five, the clock to eight), deadlock checking on. Two naive versions must break: grants that run out with the session, and grants that are short but signed from whatever the session read at sign-in |
| `KeptAnswers.tla` | What a browser keeps of the dashboard's answers between visits (epic #398): two tabs reading the mark of the browser's sign-in, asking the control plane, drawing what is kept, keeping what comes and closing half-way; people signing out in a tab and in again, the same or another; the session ending elsewhere; its member moved to another team or left on none; a page with several answers, any of which may say so | **Yes**, every CI run that touches a spec: every state of `KeptAnswersMC` (211,589 of them, the two tabs taken as alike: two people, two teams, two sign-ins, two questions, one move), and of `KeptAnswersGoneMC` with liveness (31,991, nobody moved). Ten designs must break: kept by login, written without looking at the mark again, cleared only by the tab that signs out, read and written in two steps, answers that do not name their team, an answer that puts a missing mark right, a page of the old team left showing, a member on no team taken for an error, an old team's answers removed without keeping the word that did it, and an answer not shown because the browser has no mark |
| `HeldClaim.tla` | The agent's held claim (decision 0043): control planes sharing one store, each holding the claims that reached it and hearing of another's changes through the store later (Postgres `NOTIFY`); writes on any of them, each a change in the store and an announcement owed; a claim that records its control plane's counter, reads the store, and waits for the counter to move or its hold to run out; an agent that claims again without reading its table after a hold that ran out; an answer at once from a control plane that compared nothing; and a job in its answer, which the agent works on for as long as it takes, reading its routing table meanwhile | **Yes**, every CI run that touches a spec: every state of `HeldClaimMC` (4,552 of them: two control planes, two writes), with liveness and no fairness for the hold running out or for a job ending. Five naive designs must break: reading the store before subscribing, announcing to one's own control plane only, announcing before writing, reading no table while a job runs, and claiming again without a read after any answer. `the_table_is_read_after_every_other_answer` (`bins/agent/src/table_tests.rs`) holds the agent to the last |
| `AppsWhileBuilding.tla` | A server's apps while a build job runs there (decisions 0043 and 0036; `bins/agent/src/building.rs`, `unbuilt.rs`): the job building a revision, starting its processes before any routing table names them, reporting, and reading the table again; production rolled back at any moment to a revision whose build is not here, which another job builds again; the table read for the router meanwhile, and written with a revision it can serve; and the house-keeping, reading which revision is being built and then the table, starting what crashed and stopping what no table routes | **Yes**, every CI run that touches a spec: every state of `AppsWhileBuildingMC` (1,400 of them: the revision that serves, one being deployed and one rolled back to), with liveness and no fairness for the job. Six naive versions must break: keeping no house while a job runs, sparing nothing, reading the table before what is being built, saying the job is done before the table is read again, writing whatever is routed, and taking a build for here while its job runs |
| `SignUp.tla` | Open sign-up (decision 0041; `Accounts::team_of` in `crates/application/src/accounts.rs`): a person's requests running at once (two tabs, the dashboard's reads, `weft login`), each reading which teams they are on and, finding none and nobody asking them, founding a team (`AccountStore::found_team`); a member of another team asking them onto it, and taking that back; them saying yes to it (`InvitationStore::accept`), or starting a team of their own instead; a co-member removing them from every team, meanwhile; the team named for their login founded, or not, by an account that had the login before them | **Yes**, every CI run that touches a spec: every state of `SignUpMC` (1,546 of them: two requests, each running again and again), with liveness. Five designs must break: a team with a new id for each request (two requests at once make two teams), joining them up only as they sign in (removed from every team, they stay on none), and adding whoever is on no team to the team named for their login, as it was, which put a removed founder back on it and an account that takes a login on the team its last owner left; and a member adding them outright, as it was, so they act for a stranger's team they never said yes to |
| `MinuteReports.tla` | The minutes servers send of their apps, one transaction for each report (decision 0054; `record_projects` in `crates/adapters/postgres/src/metrics.rs`): reports of the same projects at once, each locking the rows it writes and then the old ones it deletes, whichever server wrote them; one server's report there twice, naming its projects the other way round; control planes whose clocks differ, so that a row one report writes again is too old for another; a report stopped at any step and sent again | **Yes**, every CI run that touches a spec: every state of `MinuteReportsMC` (3,363 of them: three reports, two projects, two stops), with every report kept and every old row gone in the end. Two designs must break, each with reports that wait for each other: rows written in the order a server names them, and a delete that waits for a row another report is deleting. `a_report_sent_twice_at_once_is_kept_whole` and `an_old_minute_another_report_is_forgetting_is_left_to_it` (`crates/adapters/postgres/src/tests_metrics.rs`) hold the code to both |
| `LogBatches.tla` | The log lines servers send, one transaction for each batch (decisions 0008 and 0053; `append_projects` in `crates/adapters/postgres/src/logs.rs`): batches of the same projects at once, each adding its lines and then taking what is past the newest of each project and of each build, and naming them the other way round; a batch stopped at any step and sent again; one more batch once the others are kept | **Yes**, every CI run that touches a spec: every state of `LogBatchesMC` (16,336 of them: three batches, two streams, one stop), with every batch kept, the newest lines of each stream there throughout, and nothing past them left by the last batch. Three designs must break: a delete that waits for a line another batch is taking (they wait for each other), one count for all the streams a batch names (a loud one takes the lines of a quiet one), and lines kept one by one, not with their batch (sent again, they are there twice). `crates/adapters/postgres/src/tests_logs.rs` holds the code to the first and the last, and `drops_the_oldest_lines_of_each_project_by_itself`, in every store's contract, to the second |
| `LastMember.tla` | The last member of a team sign-up made (decision 0219; `AccountStore::remove_unless_last`): three members removing each other and themselves at any moment, each removal judged and made by the store, and whoever is on the team adding anyone back | **Yes**, every CI run that touches a spec: every state of `LastMemberMC` (7 of them). One design must break: who is left read first and the removal made after, as it was (two who remove each other are both removed). `of_members_who_remove_each_other_at_once_one_stays`, in every store's contract, races them, and `a_member_removed_as_they_remove_the_other_is_the_last_and_stays` holds one removal open on Postgres as the other is asked |
| `CronFiring.tla` | A project's cron jobs fired by agents (`bins/agent/src/crons.rs`): each agent checking once a minute against the routes it has just read, a watermark written before any call, production moving to another server with a deploy, or by a move while both servers route it (and the one it left forwarding for good, where a custom domain still reaches it), agents crashing and starting again, a server's clock ahead for a while and then set right | **Yes**, every CI run that touches a spec: every state of `CronFiringMC` (49,165 of them: two servers with their clocks right, five minutes, a deploy and two moves) and of `CronClockMC` (5,166: one server, its clock set twice). Five naive agents must break: one with no watermark, one that keeps its watermark in memory only, one that takes any watermark past its clock for minutes covered, one that fires wherever production is routed, one that holds a moving app's crons back as it does its processes
| `FreezeWake.tla` | Freezing an idle app and waking it on one server (`bins/router/src/lifecycle.rs`, `bins/agent/src/freezing.rs`, `crates/domain/src/wake.rs`): the router deciding an app is idle and asking the agent to freeze it, requests arriving, being held, and leaving with their visitor while held, the wake, the agent's reconcile loop, a start that fails, the router restarting with commands still out, and the agent restarting (an upgrade), which forgets the router's hello and cuts the commands out | **Yes**, every CI run that touches a spec: every state of `FreezeWakeMC` (9,334 of them: three requests, the router starting twice, the agent twice), with every held request answered, an app nobody waits on free to freeze again, and a restarted agent hearing the router again. Six naive designs must break: a visitor who leaves while the app wakes counted as held for ever, the agent freezing on its own timer, a reconcile loop that starts a frozen app, a wake sent before its freeze is answered, commands without the router's boot, and a router that never says hello again to an agent that restarted |
| `RouterHandover.tla` | A server's router moving to a new release (decision 0115; `bins/router/src/handover.rs`): the old router starting the new one when the release changes, the new one taking the listening sockets from it, serving and saying so, the old one then stopping, answering what it took, writing its last load report and going, and the new one carrying its counts on from that report; a new router that dies before it serves, and the old one carrying on; visitors connecting at any moment, waiting in the sockets' queue while any router holds them and refused when none does | **Yes**, every CI run that touches a spec: every state of `RouterHandoverMC` (1,424 of them: three connections), with every visitor answered and one router taking connections in the end. Three naive versions must break: systemd's restart (the old router gone before the new one binds), an old router that stops as soon as it has handed the sockets over, and a new router that reports as soon as it serves |
| `StartChecks.tla` | The container each runtime makes and removes as it starts, to be sure it can make any (`crates/adapters/runc/src/check.rs`): runtimes with folders of their own whose containers' cgroups are made under one parent, each killed at any step of its check and started again, while the `runc run` a killed one started goes on alone, reading its bundle, entering its cgroup, readying its root and writing its state | **Yes**, every CI run that touches a spec: every state of `StartChecksMC` (14,400 of them: two runtimes, each killed once) and of `StartChecksAgainMC` (12,987: one killed twice, beside another), with liveness, deadlock checking on. Five broken versions must break: one name for every check, one for every check of a folder, clearing nothing away, clearing away only what runc lists, and clearing away what runc knows before the bundles |
| `Snapshots.tla` | A frozen app's snapshot on its server's disk, as the agent takes and restores it with CRIU (decision 0052; `bins/agent/src/freezing.rs`, `snapshots.rs`): freezing checkpoints the app's process and then records the image as whole, waking restores it or starts the app afresh, the reconcile loop stopping a frozen app's process and clearing what nothing will restore, the app's memory moving on as it serves and the process exiting, a checkpoint or restore that fails, and the agent crashing between any two of its steps (in a checkpoint, leaving it half written) while the container outlives it | **Yes**, every CI run that touches a spec: every state of `SnapshotsMC` (987 of them: the app serving twice between stops, the agent crashing twice), with every wake ending. Two naive orders must break: recording the snapshot before the checkpoint is whole, and forgetting it only after restoring it |
| `Names.tla` | Weft's names in DNS (decision 0050; `crates/application/src/names.rs`): every control plane reconciling the published zone to the one derived from where apps run, with no lock between them; a pass reading what is published, then where apps run, then writing each name that differs; apps deployed, moved and removed meanwhile; writes that fail, that succeed with their answer lost, or that are cut off between a name's mark and its addresses; the zone owner's own records beside ours | **Yes**, every CI run that touches a spec: every state of `NamesMC` (79,349 of them: one name of ours and one of the owner's, two places an app can run, two control planes, three changes, two failures), with liveness. Three naive designs must break: a plane that trusts its own record of what it wrote, a pass that removes every name it does not want, and a name's mark made after its addresses |
| `CertificateOrders.tla` | When a router asks for the certificate of a name Weft publishes itself (decision 0210; `crates/domain/src/certificate_orders.rs`, `crates/application/src/names.rs`, `bins/router/src/tls_status.rs`): the names passes of two control planes bringing the provider to where the app runs and then the store's record to what they found or wrote there, cut off anywhere, a control plane gone for good, the provider refusing the name or its name servers answering later than its API; the app moved or removed meanwhile; the router going by the recorded word, and the authority refusing each order made before DNS answers | **Yes**, every CI run that touches a spec: every state of `CertificateOrdersMC` (219,713 of them: one name, one router, two control planes, one move, one fault), with liveness. Four naive versions must break: a router that goes by its own lookup, 15 minutes after each later refusal, a word recorded before the provider has the name, and a pass that records only what it changed |
| `EdgeCertificates.tla` | When a router asks again for the certificate of a name at the team's edge address, refused while that address led to another server (decisions 0086 and 0210; `RoutingTable.edge_at`; `crates/domain/src/certificate_orders.rs`, `bins/router/src/tls_status.rs`): the address moving, as often as it likes, between servers that pass the authority's challenge on and servers that are dead, the provider saying yes before it has moved it and failing to; the table naming the server a read found it at; an order's beginning and its answer as two steps, with the address moving between them | **Yes**, every CI run that touches a spec: every state of `EdgeCertificatesMC` (82,560 of them: one name, the router of its app's server, two servers that work and two that are dead), with liveness. Four naive versions must break: a new word that changes nothing, a refusal that remembers the word of when its answer came, a word given at the provider's yes, and no count of the hour |
| `Uptime.tla` | Uptime checks of one project's production (decision 0055; `crates/domain/src/uptime.rs`, `crates/application/src/uptime.rs`): every control plane running the loop with no lock between them, each claiming the minute's check in the store before making it, results moving the project's standing with a compare-and-set after any delay and in any order, control planes crashing with checks in flight | **Yes**, every CI run that touches a spec: every state of `UptimeMC` (30,876 of them: two control planes, four minutes, down after two failures, one crash), with liveness. Three naive designs must break: moving the standing before its alert is written, checking without claiming the minute (every control plane checks every minute), and applying each result as it arrives (a late success says production is up after newer checks found it down) |
| `Moves.tla` | Moving an app from one server to another (decision 0071; `crates/domain/src/moves.rs`, `crates/application/src/moving.rs`): the move booked onto the target by compare-and-set, its build staged there, the leaving router holding the app's requests while its agent stops it and reports so, naming the move, the placement switched by compare-and-set, the app started on the target (its router holding requests as during a wake), the names following the placement and resolvers keeping the old answer for their TTL, the leaving router forwarding until they have forgotten it; moves cancelled while booked or staged and booked again, the leaving server running the app again; requests arriving at whichever server a resolver may send them to, another app placed meanwhile, a person stopping the drain at any point (`weft servers undrain`), and the autoscaler destroying the drained server; and either server dying at any point, the failover cancelling a move that holds room and touches it and starting what it held on a third server, or the first once it takes apps again, ending a move that had switched in the same compare-and-set (decision 0177; `crates/application/src/failover.rs`). The phases it moves through equal the domain's table (a conformance test) | **Yes**, every CI run that touches a spec: every state of `MovesMC` (4,288 of them: two requests, two moves, another app being placed, room for one app on each end of the move and two on a third server) and of `MovesFailMC` (22,532: the same with one request, and A or B dying at any point), with liveness. Eight naive versions must break without failures: starting on the target as soon as the build is staged, stopping before the router holds, forgetting the app at the switch, ending forwarding early, destroying the drained server while it forwards, a booking that holds no room, a switch that is not a compare-and-set on the move, and a report that names no move; and three with them: a failover that leaves a move holding room as it is, one that refuses an app whose move has switched, and one that moves the app but leaves its move as it was |
| `UnroutedMoves.tla` | A move no agent reports on (decision 0071; `crates/application/src/unrouted_moves.rs`), beside `Moves`, which takes each report for granted: a drain of a server that holds an app with no deployment that worked, one taken down and put back at any point, one whose first build is under way, one from a folder whose only build is on that server, one deployed again while nothing moves it, or one that never starts on the target | **Yes**, every CI run that touches a spec: every state of `UnroutedMovesMC` (418 of them: one app, taken down, put back or deployed again at most twice), with every move ending and the drain with it. Six naive versions must break: booking a move without asking whether the app has its only build here, carrying one on what the look at every move remembered, waiting for the agents alone, waiting for a start that never comes, carrying an app whose first build is under way, and carrying one whose only build stays behind |
| `AppMemory.tla` | How much memory an app has set aside, and how that changes while it is deployed or moved (decision 0257; `crates/application/src/{builds,builds_end,moving}.rs`, the lock in `crates/adapters/postgres/src/pool.rs`, `bins/agent/src/limits.rs`; the code follows with epic #371): a person changing the setting at any time and rolling back once, deploys that go live, fail, or are handed out again when their lease lapsed, their reports late or repeated, a move because the app's server lacks the room, after which every deploy handed out before has the booked figure and the say stays where it is, a drain's move, either cancelled at any point, or its server failing, after which the app has the figure it had or the default, another app placed, growing and leaving at any time, and the agent holding a process to its figure while what it uses changes | **Yes**, every CI run that touches a spec: every state of `AppMemoryMC` (88,542: two servers, two apps, three figures, three deploys) and of `AppMemoryTargetsMC` (55,581: three servers, two deploys, a process that uses any amount it may), with liveness: no server promises more than it has, set aside and booked; a change of figure never stops the live version; no less is set aside than it went live with, or was given with another server since; no agent is told to hold it to more than is set aside; no report but that of the deploy with the say changes the figure; a deploy gets the figure the setting says as it is handed out, unless a move holds room then or a newer deploy was handed out before; a server that cancelled a move for memory is passed over for that deploy alone; the room such a move found stays until its deploy is handed out; and once nobody changes the setting, the newest deploy is live with its figure set aside and its process held to exactly that, or it failed, or it is ready behind a rollback, or it waits because only servers that cancelled a move for it have room, or none. Twelve naive versions must break: looking for room and setting it aside in two steps, setting less aside as a deploy starts, any deploy's report setting the figure, changing it while a drain's move holds the old one, lowering a process below what it uses, booking again where a move was cancelled, handing the waiting deploy to the server the app is leaving, telling the agent what is set aside while the live deploy was given less, setting a live deploy's figure at its first report or never, leaving the deploy with the say its own figure when the app has moved for memory, so its next report gives the room back, setting the live deploy's figure aside again after the app got another server with the default, and handing a deploy out with the figure the app has whatever the setting says |
| `SpreadMemory.tla` | How much memory a production has set aside on each server it is spread over, and how that changes as it is deployed (decisions 1028 and 0257; the steps of deploys, moves and spreads in `crates/application/src/{builds,builds_end,moving}.rs` and `crates/adapters/postgres/src/{pool,moves,spreads}.rs`, `bins/control-plane/src/http/routing_memory.rs`; the code follows with epic #371): its home, which `AppMemory` holds alone, and two other servers, one with an agent that takes no figures until it is updated, deploys handed out with any figure, that go live, fail, lapse or are rolled back, a spread starting, serving, leaving and gone at any time, the home moved by a drain, or for a deploy it has no room for, or its server failing, after which the app may have another figure, and another app coming, growing and leaving | **Yes**, every CI run that touches a spec: every state of `SpreadMemoryMC` (212,023: three deploys, a lapsed lease, a failure of the home) and of `SpreadMemoryMovesMC` (78,372: two deploys, any figure at first, a failure and a move, for a drain or for memory), with liveness: no server promises more than it has; none is told more than is set aside there; nothing that serves has less than the live version was given, but a spread after the home got another figure with a server, until a deploy has a figure of its own again; the home has less on the server it is on only when a deploy with a figure of its own is live; every server is told the live deploy's own figure where that is less than what is set aside there, and else just what is set aside; a spread loses memory only to that figure, and nothing while a move holds room; the home and the spreads get less in one step; a deploy, a move or a failover ends a spread only where that has no room or an older agent; and in the end every spread that serves has what the home has, or what its older agent holds it to. Twelve naive versions must break: the spreads given more in a later step than the home, a spread without room serving on with less, the spreads given less as a deploy starts, only the home given less once it is live, the figure of the home's new server set aside for the spreads with no deploy, a server told the live deploy's figure only while the home has more, the mark that says a figure is a deploy's own kept when the home's new server gives less, that mark not set again by the next deploy, a server told the figure that came with the home's new server, a deploy ending a spread that has room, a spread that starts passed by when less is set aside, and the switch of a move for memory leaving the deploy with the say its own figure and mark |
| `EdgeAddress.tla` (what its servers do is in `EdgeAddressServers.tla`) | A team's edge address (decision 0086): the provider's floating address on one of the team's servers, the holder; which server it may move to, the standby first, and whether the routing table that server's router serves by had its part in the edge by then; agents cut off and routers stopped, each apart from the other, servers starting to drain and, once drained, retired, from when their agents are given no table any more, and then destroyed; tables fetched, each saying what the record says at that moment; two control planes each reading the record and the servers, choosing the holder and the standby, writing the record by compare-and-set and then asking the provider to move the address to the holder, which it says yes to before it has done it and may fail to do, and whose answer may be lost; the record saying at which server a pass last read the address; the address read again after a yes with no lock and no move asked for, and what was found written by compare-and-set; and a look with no lock, in two steps, at an address that rests at its holder by the record, which writes nothing | **Yes**, every CI run that touches a spec: every state of `EdgeAddressMC` (419,742 of them: three servers, two control planes, two changes), of `EdgeAddressToldMC` (207,903: one control plane, three changes, and a start with the address still on its way to its first holder), of `EdgeAddressRegionsMC` (50,754: one of the three servers in another region than the address) and of `EdgeAddressLastMC` (11,692: two servers, both of which may go), with liveness. Twenty-two naive versions must break, seventeen of them in `EdgeAddressToldMC`: what each does is under "What `EdgeAddress` claims" |
| `EdgeAsked.tla` | The address a provider makes for a team's edge, from the moment it is asked for (decision 0086): the answer lost, the address made after the call was given up, a refusal to route it or to take it back, a store whose answer was lost and a control plane that stops at any step, beside the edge's own pass and another account being connected in this one's place | **Yes**, every CI run that touches a spec: every state of `EdgeAskedMC` (24: three things going wrong), with liveness. Five naive versions must break: one that keeps nothing before it asks, one that takes a lost answer for no address, one whose pass does not wait for edge mode to be turned on, one whose pass does not read the edge, and one that leaves the account without reading it |
| `EdgePasses.tla` | One plain request at the routers of a team's servers (decisions 0086 and 0167; `to_pass` in `bins/router/src/edge.rs`), sent by a visitor or by an app on one of them, which calls from that server's address as its router does: each router passing it on by its own table, over the channel between routers or over plain HTTP, while the app moves, keys are said and each table is read late | **Yes**, every CI run that touches a spec: every state of `EdgePassesMC` (276,390 of them: three servers with keys, one move), of `EdgePassesOneMC` (550: one key between two servers) and of `EdgePassesNoneMC` (1,164: three with none). Three naive versions must break: taking every request from a server's address for its router's, taking it for an app's once that server's key is listed though this router has none, and always taking it for an app's |
| `EdgeLooks.tla` | One visitor's request at the router of the server that holds the edge address, which looks at its routing table for whether to pass the host on, then for the host's route, and again while it holds the request of an app that moves, and which signs what it passes on with the key a table lists for the server it goes to (decisions 0071, 0086 and 0167; `match_route` in `bins/router/src/matching.rs`, `Peer` in `peers.rs`), while the agent writes one table after another between any two looks | **Yes**, every CI run that touches a spec: every state of `EdgeLooksMC` (36 of them). Three naive versions must break: telling a request whose route is gone that there is no app, looking for a pass once more in whatever table is the newest by then, and looking for the chosen server's key there |
| `TableLooks.tla` | What a router's look at its routing table sees while another caller reads a change to it, and whom that turns away (`Watched` in `bins/router/src/watched.rs`; decisions 0056, 0086, 0167 and 0176), which the other models of the router read in one step: the agent writing one table after another, each listing who asks or not, or without the project they ask for; a connection an edge server passes on, a call another server's router brings, an app's call, a connection for a host passed on, one of an address over its share, a request with an `X-Forwarded-For`, an authority's challenge, a request a project's gate or firewall judges, or one for a route the table has, looked up step by step beside another caller who takes the lock, reads and keeps a table | **Yes**, every CI run that touches a spec: every state of `TableLooksMC` (229,581 of them, one look of each kind). Fifteen naive versions must break: deciding each of twelve looks by one that waits for nobody, waiting in the look every request takes, letting in whoever comes while a change is read, and letting in whoever a change that takes their project away has no rule for |
| `MovedCertificates.tla` | Which server a visitor of a moving app is led to, so that none arrives where there is no certificate (decisions 0071 and 0086; the lead is `crates/application/src/moves_led.rs`, which a property test holds to this over any order of the two servers' words, their silence and the time; the edge address and the names lead by it, `crates/application/src/names.rs`): the switch and the lead (`led_at`) as two steps, the edge address at any of the three servers or no edge and Weft's names instead, each router acting on a table it read earlier, a names pass reading, publishing and recording, resolvers keeping the old answer, the old server's agent going quiet and coming back while its router serves on, that server dying, its word on its certificates naming none of an app it is handing over, 24 hours passing, and an authority that refuses for as long as it likes, whose challenge goes from router to router | **Yes**, every CI run that touches a spec: every state of `MovedCertificatesMC` (139,386 of them: one app, one move), with liveness. Nine naive versions must break: leading to where the app is placed, a holder that answers for an app only arriving there, forwarding that ends by the names' move alone, a dead server that leads on, a move with no limit, a names pass that records by a lead it read after it had published, a new server that passes a challenge back, a lead by a word that says nothing of the app, and a new server told the old one's key only from the switch |
| `EdgeGivenBack.tla` | When a team's edge address is let go (decision 0086), given back as edge mode is turned off or left with the last server that carried it: the names pass reading whether the names belong at the address and publishing where they point, the publisher out of reach at any moment, resolvers that go on answering what they last read, the last server going quiet, coming back and retired while another takes the address over and fails, and the edge's own pass giving the address back | **Yes**, every CI run that touches a spec: every state of `EdgeGivenBackMC` (3,234) and of `EdgeGivenBackUnpublishedMC` (438: a control plane that publishes no names), with liveness. Four naive versions must break: one that gives the address back two minutes after it was turned off whatever became of the names, one that waits for a names pass where none runs, one that destroys the last server as soon as none holds the address, and a names pass that records of the edge as it finds it what it saw of the edge as it read it |
| `SharedMoves.tla` | Two apps of one revision leaving a server (decision 0071; `bins/agent/src/moves.rs`, `moved.rs`): production and the preview it was promoted from, which a server runs once for both, each moved by a move of its own, one or both leaving, in either order; the agent running the revision while any route of it runs there, started again after a crash, and saying the leaving one stopped once the router says it holds that move's requests, or, for the last to leave, once nothing of it runs and the router sends it nothing. A cancelled move, a dead server and the resolvers are `Moves.tla`'s | **Yes**, every CI run that touches a spec: every state of `SharedMovesMC` (1,965: a visitor of each, two crashes at any point), with liveness. Two versions must break, on four claims: the one before 22 December 2026, which took a route's part for the whole revision's, on three (the move never ends, production that crashed is not started again, and its visitors are held for good where it leaves first); and one that says the leaving app stopped without the router's word, on the fourth (a visitor is answered in two places) |
| `PlanStanding.tla` | A team's plan as Stripe's webhooks report it (decision 0087): Stripe changing the subscription and sending an event for each change, again until it is answered and now and then after, so events arrive twice, late or out of order, or never; control planes keeping each event before they answer and handling it after, two at once and perhaps both the same one, or looking with none, each stopping or failing part way; and a referral's reward storing the same row | **Yes**, every CI run that touches a spec: every state of `PlanStandingMC` (49,248 of them: two control planes, two changes, one event lost, one stop, one reward), with liveness. Six naive versions must break: storing the event's own copy, reading Stripe without the lock, answering before the event is kept, taking a kept event out before it is handled, never looking without an event, and a reward without the lock |
| `ReferralReward.tla` | The credit a referrer gets once the team they referred has paid (decision 0198; `ReferralRewards` follows it, and `referral_pass.rs` of the control plane runs the pass): a control plane handling Stripe's event, which may never arrive, and a pass that looks without one, each writing on the referral which customer the credit is for, looking whether that customer has it, sending it and marking the referral, and stopping at any step, so that what it sent lands after it is gone; Stripe forgetting an idempotency key, the referrer getting another customer, and a customer deleted at Stripe | **Yes**, every CI run that touches a spec: every state of `ReferralRewardMC` (18,948 of them: one control plane with the event, one pass, three customers, and one each of stops, changes of customer and deletions), with liveness. Five naive versions must break: trusting the key and never looking, crediting whoever the referrer's customer is now, not writing the customer that takes a deleted one's place, a try that may take longer than Stripe keeps a key, and nobody looking without an event |
| `ReferralPass.tla` | Whom that pass asks Stripe about next (decision 0198; `take_waiting` of `ReferralStore`, which `bins/control-plane/src/referral_pass.rs` calls every half minute): control planes that stop and start again at any time, each taking a few of the referrals that wait and asking about them one after another; people signing up, paying at any time and perhaps with no event; Stripe refusing or not answering | **Yes**, every CI run that touches a spec: every state of `ReferralPassMC` (709 of them: two control planes, one referral at a time, of two) and of `ReferralPassManyMC` (7,168: one control plane, two at a time, of three), with liveness. Three naive versions must break: the place in the round kept in memory, reading whom to take and marking them in a second step, and the oldest made going first whenever they were taken |
| `Checkout.tla` | A team asking for a Stripe Checkout link (decision 0087): two requests at once through two control planes, each reading the session it kept from Stripe and giving it again, or making a new one, a promotion code ending the one still open first; people paying at links they were given, links expiring, plans lapsing unpaid, paid again or ending, and the webhook storing the standing late | **Yes**, every CI run that touches a spec: every state of `CheckoutMC` (413,596 of them: two requests, three sessions, one stop). Three naive versions must break: asking without the lock, deciding by the store's standing instead of Stripe's, and leaving the first link open when a promotion code makes a second |
| `StripeEndpoint.tla` | The list of events that Weft's webhook endpoint at Stripe sends (decision 0261; `crates/application/src/stripe_endpoint.rs`), which Stripe only takes whole: an older and a newer control plane that need different events, each reading the list, writing it back with what is missing, stopping or being refused between the two, and checking again; and a person adding and removing events meanwhile, from any list to begin with | **Yes**, every CI run that touches a spec: every state of `StripeEndpointMC` (3,387 of them: two control planes, three events, two changes by a person), with liveness. Three versions must break: writing only the events needed, checking only at the start, and the claim that no event is ever taken away |
| `FreeGate.tla` | A team with no card has one app live at a time (decision 0087; `crates/application/src/free_gate.rs`): deploys asked for together before any is live, taken, built and ended by its servers at once, their project deleted, the plan started and lapsed and the control plane stopped between any two steps | **Yes**, every CI run that touches a spec: every state of `FreeGateMC` (33,019 of them: three apps, one of them deployed twice), with liveness. Three naive versions must break: judging a deploy only as it is asked for, not judging it as it ends, and judging it then with no turn |
| `PreviewRemovalQueue.tla` | A build that waits when the deployment it is of is removed (decision 0258; `crates/application/src/builds_unbuilt.rs`, `settle` in `crates/application/src/prebuilds.rs`), a deploy's own or one made again on a server that lacks it: two control planes, each asked for work, reading what was removed and then what production keeps, claiming or ending the job and then ending the deployment; the removal, production pointed at it or letting go of it, a prebuild that fails, a lease that runs out, a report lost and a control plane stopped between any two steps | **Yes**, every CI run that touches a spec: every state of `PreviewRemovalQueueMC` (766 of them), with liveness. Three naive versions must break: a job handed out on what was read before it was claimed, one ended as failed, and what production keeps read before what was removed |
| `PreviewRemovalServer.tla` | How a server deletes the builds that are gone (decision 1000; `bins/agent/src/gone_builds.rs` and `builds_here.rs`), held to it by `gone_builds_tests.rs` and `one_off_tests.rs`: one address with two deployments, the control plane routing it to either and each going for good; the server fetching that table and writing down what it serves, the one before standing in for one not built yet; a job handed over before the server knows of it, whose build succeeds or fails; processes started and stopped; and beside all that the question which builds are gone, a second look as a deletion begins, files deleted one after another, commands that run in a copy of a build, and an agent that stops between any two steps | **Yes**, every CI run that touches a spec: every state of `PreviewRemovalServerMC` (16,114 of them), with liveness. Seven flawed versions must break: a build counted as used by what the control plane routes and not by what the server serves, no second look, a deletion begun while a table is fetched, a job that begins while a build is deleted, a command that does, a command begun on what is left of a build, and only whole builds asked about |
| `DnsChallenges.tla` | The values of an ACME DNS-01 challenge for the previews wildcard (decision 0101; `crates/application/src/challenges.rs`, `crates/application/src/names.rs`): the routers of several servers each storing a value of their own at the one name, waiting until it is published, having the authority check it and taking it out again, or dying with it stored until its lease runs out; every control plane bringing the published values to the stored ones with no lock between them, a pass reading what is published, then what is stored, then adding and removing one value at a time | **Yes**, every CI run that touches a spec: every state of `DnsChallengesMC` (19,287 of them: two routers, two control planes), with liveness. Two naive designs must break: a pass that sets the name to exactly what it read as stored, and a router that has the authority check its value as soon as it is stored |
| `PrerenderCache.tla` | A build output's prerendered functions cached by the router (decision 0148; `bins/router/src/prerender.rs`): visitors asking for a page and its page data, which share a group, each rendered while they wait when it has no entry, or answered stale and rendered again behind them; the app asking for a revalidation after changing its data, answered once the render is stored; the app's data changing and time passing | **Yes**, every CI run that touches a spec: every state of `PrerenderCacheMC` (132,126 of them: two keys of one group, the data changing twice, two revalidations, the clock to three), with liveness. Three naive designs must break: every request starting a render, a revalidation answered by a render already on its way, and a render a group mark started marking the group again |
| `CallerPorts.tla` | How the router knows which app calls a peer in a private network (decision 0167; `bins/agent/src/caller_ports.rs`, `bins/router/src/callers.rs`): the agent giving each app a port on the server's loopback in the file the router reads, the app's forwarder sending its calls there, the router reading the file and applying it a step later and writing back what it listens on for whom, apps stopping (frozen or replaced) and starting again on the same port, and a port taken back once its app is gone and given to another | **Yes**, every CI run that touches a spec: every state of `CallerPortsMC` (120 of them: two apps and one port, so it always changes hands), with every app given a port running in the end. Two naive agents must break: one that takes a port back while the app's forwarder still sends to it, and one that starts the forwarder before the router has said it listens on the port for that app |
| `AppPorts.tla` | When the agent tells the router where a web app listens (issue #303; `bins/agent/src/starting.rs`, `listener.rs`, `app_ports.rs`, `restarts.rs`, and Weft's own host of a server, `crates/adapters/frameworks/src/server-host.mjs`): the agent asking the app's port until something answers and reading a step later whose socket listens there, while the app begins to listen or ends by itself, and another program takes the port or lets go of it, as the agent's own check that the port was free did | **Yes**, every CI run that touches a spec: every state of `AppPortsMC` (130 of them: another program takes the port twice, the app ends twice), with the app serving in the end and an end never left in the table. The agent as it was must break: one that takes an answer for the app's when nothing listens there any more, one that takes another program's answer for that of an app that ended, and a server host that leaves its port for good to what answered there for a moment |
| `SecretKey.tla` | Changing `WEFT_SECRET_KEY` while every app serves (decision 0176): control planes on one database restarted one by one through three phases (accepting the new key beside the old, switched to sealing under it, the old key dropped), people writing sealed values through any of them, a switched control plane's pass reading a value under the old key and writing it back sealed under the new one a step later, and servers calling any control plane, a switched one handing each a key under the new key | **Yes**, every CI run that touches a spec: every state of `SecretKeyMC` (3,833 of them: two control planes, two values, one server, three writes), with liveness. Three shortcuts must break: switching a control plane while another holds the old key alone, writing back without the compare-and-set, and dropping the old key once every control plane is switched without asking what is left |
| `InstallKey.tla` | A server's install key (decision 0180): installs made one after another, each with a key stamped when it was made, an agent that calls with its install's key until it is handed the server's own key, answers lost, requests from before an install served after it, and a thief holding a copy of every install key (a cloud's user data, an install's file) | **Yes**, every CI run that touches a spec: every state of `InstallKeyMC` (22,384 of them: two installs, one lost answer, a thief), with liveness. Three shortcuts must break: spending an install key the moment it is accepted (a lost answer locks the agent out), sealing up to the newest install made rather than the newest used (a request from before an install locks out the next), and letting the own key seal nothing (a key read from the install opens the server for ever) |
| `CallKey.tla` | A server's call key (decision 0181): an agent that signs every call with a key pair of its own, a store that binds one public key per server, installs made one after another with a new pair or the old one kept, answers lost, requests from before an install served after it, a server installed before call keys whose agent takes a release that signs, and a thief holding every install key made and the server's own key, never the agent's private key | **Yes**, every CI run that touches a spec: every state of `CallKeyMC` (28,012 of them: three installs, two lost answers, a fresh install and one from before call keys, a thief), with liveness. Four shortcuts must break: binding whichever key presents an install key last (a copy presented after the agent got in takes the server over), admitting the own key unsigned once a key is bound (a copy of the kept key opens the server for ever), refusing an install key once sealed even signed with its bound key (installed again with the key kept, a lost answer locks the agent out), and never binding a new key once one is bound (installed again with a new key, the agent is refused) |
| `DomainProof.tla` | A custom domain another team's project holds, moved to the team that proves in DNS it owns it (decision 0182; `crates/application/src/domains.rs`, the domain store's `move_to`): the owner's add reading the holder and its proof and moving the domain by a compare-and-set from the project it read, a squatter adding the domain whenever it is free and removing it, its removes arriving late | **Yes**, every CI run that touches a spec: every state of `DomainProofMC` (28 of them: the squatter adding or removing the domain four times), with liveness. Three shortcuts must break: a remove that takes the domain from whichever project holds it (the squatter's late remove takes it from the owner), a move that does not compare the project it read (the owner is told the domain is its when the squatter's remove had freed it and nothing moved), and a move for a team whose proof was never read (the squatter takes it back) |
| `DomainLooks.tla` | The last known verdict on a custom domain (decision 0098; `bins/control-plane/src/domain_verdicts.rs`): calls that read where production is and ask later, looks on the side and looks a person waits for, each reading DNS at one moment and ending at a later one or dying, while DNS changes, production moves, the domain is removed and added again, and a verdict nobody asks for goes |
| `DiskFloor.tla` | The floor of free disk an agent keeps (decision 0185; `bins/agent/src/disk_floor.rs`): the floor's thread stopping an app that writes while the disk is under the floor, the agent's turn starting what the routing table routes and forgetting revisions gone from it, the router freezing an idle app and waking it at the next visit, either of an app's two replicas crashing, the agent restarting with only what it wrote down, and a deploy moving the route to a new revision | **Yes**, every CI run that touches a spec: every state of `DiskFloorMC` (70 of them), with liveness: a stopped app never runs again while its revision is routed, and a deploy after it runs. Four shortcuts must break: stopping the processes before writing the app down (the turn between the two starts it again), a turn that reads what is written down and starts what it read was not a step later (the floor between the two is undone), a freeze and a wake that take no notice of it (the router freezes it as idle and the next visit starts it), and a floor that keeps what it stopped in memory alone (the agent restarts and its turn starts it again) |
| `ImageStores.tla` | The stores a server builds images in (decision 0220; `crates/adapters/buildah/src/store.rs`, `prune.rs`): the builds of two projects pulling one base image, noting in their own store that they read it, building on it and dropping the note, two prunes looking who reads it and removing it whenever they have its store alone, a pull failing, and a build or a prune stopping at any moment, which lets go of its locks | **Yes**, every CI run that touches a spec: every state of `ImageStoresMC` (427 of them), with liveness: a base image a build noted is there until that build ends, no store is removed while a build uses it, and every build ends. Three shortcuts must break: a prune that looks who reads the base image before it has its store alone and removes it by what it saw, a build that lets go of the base image's store before it notes that it reads it (either way a prune takes it from under the build), and a prune that takes no lock (it removes a store a build is in) |
| `ShareLinks.tla` | Stopping one share link (decision 0186; `crates/domain/src/access.rs`, `bins/router/src/preview.rs`): a link the control plane signed and each router checks alone, a person revoking it at any time, a router reading the routing table at any time, the control plane listing the link among the project's revoked links as its own clock reads, a visitor bringing the link at any time, and the two clocks differing by up to a bound | **Yes**, every CI run that touches a spec: every state of `ShareLinksMC` (114 of them: a link that runs out at 3, clocks two apart), with liveness: a router that has read a table built after the revocation never lets the link in again, whatever either clock reads, and every revocation reaches the router. Two shortcuts must break: a table that drops a revoked link once the control plane's clock says it has run out (a router whose clock is behind lets it in again), and routers that read no list, as share links were before (decision 0020) |
| `ServiceOps.tla` | Backups and restores of one marketplace service (decision 0214; `crates/domain/src/marketplace/work.rs`, both stores): people beginning them at any point, each with a number of its own and an end, the service's server reading what it is asked to run, running it and saying how it ended, the word arriving late or never, the server dying at any point, and work past its end being over. The steps a service takes equal the domain's table (a conformance test) | **Yes**, every CI run that touches a spec: every state of `ServiceOpsMC` (1,628 of them: three backups or restores in any order), with every one of them ending. Four naive versions must break: beginning one wherever the service stands, a server's word that does not say which work it is of, work with no end but that word, and a server that goes on past the end it was told |
| `AppKeys.tla` | Production's own key, rotated alone and never one a preview holds (decisions 0187 and 0248; `crates/domain/src/app_key.rs`, `crates/application/src/{promoting,production_keys}.rs`, `bins/control-plane/src/http/app_key.rs`): a person rotating the key at any time, which deploys production again, servers claiming a build of any deployed revision at any time, the first time or again, each reading the project's generation and then recording it for the revision unless one is recorded, a revision going live once a copy is built unless production serves a newer one, and a person promoting a preview, promoting one of production's own or rolling back at any time | **Yes**, every CI run that touches a spec: every state of `AppKeysMC` (8,966 of them: two servers, two rotations) and of `AppKeysPromotedMC` (3,486: one server, one rotation, three promotes or rollbacks) and of `AppKeysPushedMC` (609: a person's own deploys among three promotes or rollbacks), with liveness: production never serves an app holding the previews' key, a promoted preview comes to be served unless a person chose something else since, a promote answers with a build that will go live, every built copy of a revision holds the key its revision records, so a job delivered with that key is taken wherever it lands, no revision records a generation ahead of the project's, and after each rotation production comes to serve an app holding a key the control plane takes. Five shortcuts must break: each claim recording what it read over what was recorded (a revision rebuilt after a rotation holds the new key beside a copy holding the old), a rotation that deploys nothing (production keeps the refused key), production pointed at the preview itself, a promoted preview's build going live over a later choice, and a promote answered with a build that a later deploy passed over |
| `FactoryClaims.tla` | One issue or pull request that several of the factory's agents claim and move at once, all as one GitHub account (`tools/factory/claim.py`): askers reading the item and the "eyes" reaction, removing a claim that ran out, putting on their own and reading the item again, any of them gone after any step; one that was told the wrong account; movers putting on a "rocket" as their lock, reading the item again, taking the old state label off, then the lock, and putting a new label on; the item put back into the old state | **Yes**, every CI run that touches a spec: every state of `FactoryClaimsMC` (70,155 of them: three askers, one mover), `FactoryClaimsAccountMC` (158,987: two askers, one told the wrong account, one mover, put back once) and `FactoryClaimsMovesMC` (5,573: three movers, put back once), with liveness. Ten naive versions must break: any answer to the reaction taken for a yes, whatever claim is there removed, the item not read again, claims that never run out, whose reaction it was not looked at, no lock but what GitHub says of the old label, whatever lock is there removed, the item not read again once locked, a lock that ends when the label is put on again, and the new label on before the old is off |
| `FactoryRestarts.tla` | One pull request whose label should start its next agent, while starts are lost or late (decision 0255; `tools/factory/restart.py`, `tools/factory/claim.py`): each time the label is put on one start goes out, which arrives within 45 minutes, any time later or never, and then claims, or is not answered and gives its claim back; the script on GitHub putting the label on again after an hour without a claim, stopped after any step and run again; the coordinator doing the same once after 45 minutes, under another account, so that GitHub lets both hold a lock; an agent moving the item on | **Yes**, every CI run that touches a spec: every state of `FactoryRestartsMC` (182,505 of them: two starts that slip, the script stopped once), with liveness. Eight naive versions must break: no scheduled run, a label left off by a run that was stopped, a lock that only its own account sees, no second look once it has the lock, a claim without a look at the locks, a claim without a look at when the label was put on, a claim left there by an agent that GitHub did not answer, and a label put back whoever took it off |
| `FactoryMerge.tla` | The merger looking at a pull request and merging it while others push to it and merge others (`tools/factory/merge.py`): it reads the newest commit, then where `main` is, then what there is to know of it, some of which is about a newer one after a push in between, then asks GitHub to merge the commit it read, which GitHub refuses once another is the newest; commits that pass some time after their push or never; CI that ends either way, is cancelled by a push or run again; the wait for it, which asks for nothing else and ends in a new look; the `main` that CI joined the commit with, and the check on the two joined as they are now, which passes, fails or does not end; `stop-all` opened and closed | **Yes**, every CI run that touches a spec: every state of `FactoryMergeMC` (60,519 of them: one push, `stop-all` opened twice, two merges of others) and of `FactoryMergePushesMC` (42,443: two pushes, `main` staying where it is), with liveness. Five naive versions must break: a merge that does not name the commit, a merger that does not look again after GitHub refused, one that merges after its wait on what the look before it said, one that never asks whether `main` moved, and one that merges right after the check without a new look |
| `BuildTime.tla` | The clean builds of one pull request (`.github/workflows/build-time.yml`) while it is pushed to and labels go on and off it, and what is read of them (`ci()` in `tools/factory/merge.py`, `checked()` in `tools/factory/brief.py`): GitHub starting a run for each event, some time after it, and first ending the one that is going in the same group; builds that end well or, too slow and not signed off, badly; the sign-off's label going on and off, and others that change nothing | **Yes**, every CI run that touches a spec: every state of `BuildTimeMC` (6,532 of them: one push, the sign-off on and off, two other labels), with liveness. Four naive versions must break: the workflow and the script as they were, a cancelled run that still counts after a newer one, a job left out in the group of the run that is going, and one left out under the builds' own name |
| `WarmDependencies.tla` | `main`'s compiled dependencies, kept as files of one GitHub release for cloud sessions, each archive with the bundle of its attestation beside it (decision 0253; `tools/lib/warm-name.sh` names an archive): pushes that change the toolchain and the manifests, go back to an earlier state of them or leave them, each starting a run; one run at a time asking whether its archive and bundle are there, building, clearing away what is left under its name, sending the bundle and then the archive, and removing the old ones, cut off at any step; archives from before there were bundles; and a session looking for an archive, downloading it and then its bundle while either may go, and unpacking it or building without it | **Yes**, every CI run that touches a spec: every state of `WarmDependenciesMC` (272,298 of them: four pushes, up to three names, two archives kept), and with liveness of `WarmDependenciesEndsMC` (18,928: three pushes, one archive kept), deadlock checking on. Seven naive versions must break: runs that put up at the same time, a broken-off file that counts as there, a session that unpacks what it got without looking, a run that asks before its turn, an archive sent before its bundle, a bundle removed before its archive, and a bundle that a cut-off run left and nobody clears away |
| `WarmCheckout.tla` | Runs of `tools/warm.sh` in one checkout, which share `target` and the folder `target.warm` beside it: each taking the lock or ending, looking for a `target`, clearing away what lies beside it, downloading, checking, unpacking and renaming; each program that breaks off; a run stopped at any step, with what it started, without it, or by a signal at which it clears away first; and a build that makes a `target` of its own meanwhile | **Yes**, every CI run that touches a spec: every state of `WarmCheckoutMC` (25,293 of them: three runs), with liveness, deadlock checking on. Five naive versions must break: no lock, a lock that what a run starts does not hold, unpacking as `target` itself, looking for a `target` only before the lock (in two ways), and heeding a signal during the rename |
| `LiveLook.tla` | Looks at the site after each deploy (`.github/workflows/live.yml`, `.github/deploy/live-look.sh`) while others push and their deploys go out: CI passing or failing each commit, Deploy runs one at a time that let go to a newer push, succeed, or fail and put the site back, and looks that start any time later, take a while, and ask for the newer Deploy runs only once they failed | **Yes**, every CI run that touches a spec: every state of `LiveLookMC` (7,240 of them: three commits, each broken or not), with liveness. Five naive versions must break: a look with the newest `main`, one after a run that put nothing live, one whose every failure counts, one that takes a newer deploy that put the site back for one that was never there, and looks that end one another |
| `ReleaseRuns.tla` | Runs of the Release workflow (`.github/workflows/release.yml`) started at any time, for one version or two, as releases or rehearsals: GitHub running one of a concurrency group at a time, a newer waiting run taking the place of an older one, each run asking whether its version is out, building, publishing and adding the Mac's CLI, failing at any of them, and one run's failed jobs run again without asking | **Yes**, every CI run that touches a spec: every state of `ReleaseRunsMC` (26,533 of them: three runs, two versions), with liveness. Four naive versions must break: no group, a group that ends the run that is going, one group for every version, and rehearsals in their version's group |
| `ReleaseSection.tla` | One pull request that brings a release's section back to `main`, opened by several calls at once (`by_pull_request` in `tools/factory/release.py`): each reading the pull requests and the branch, pushing, opening the pull request, reading which labels it had and putting on `needs-qa`, and gone after any of these, while somebody makes a branch of that name and an agent moves the pull request on | **Yes**, every CI run that touches a spec: every state of `ReleaseSectionMC` (1,716 of them: three calls, two of them gone midway), with the pull request handed over in the end. Three naive versions must break: a forced push, no look at what the branch changes, and no look at the labels there were |
| `ReleaseServers.tla` | The pull requests that move the hosted servers, opened by several calls at once from a branch each (`servers`, `servers --back` and `section` in `tools/factory/release.py`): each reading which are open, opening its own, reading again and saying which is to be closed, and gone after any of these, while anybody calls again | **Yes**, every CI run that touches a spec: every state of `ReleaseServersMC` (40,578 of them: two that go forward, a way back and a section, one of them gone midway) and of `ReleaseServersWaysBackMC` (2,685: two ways back and one that goes forward, two of them gone midway). Two naive versions must break: no second look after opening, and each call keeping its own |
| `ReleaseFinish.tla` | The comment that a release is out, on each issue it closed, written by several calls at once (`finish` in `tools/factory/release.py`): each reading which issues miss it, then for one after another looking again, writing, reading what is there and deleting its own when it came second, and gone after any of these, while anybody calls again | **Yes**, every CI run that touches a spec: every state of `ReleaseFinishMC` (48,501 of them: three calls for two issues, one of them gone midway), with every issue told in the end. Four naive versions must break: no second look before writing, no look after it, a call that deletes its own whichever was first, and one that goes on after it deleted its own |
| `ReleaseBranch.tla` | A release's branch, opened by several calls at once (`branch` in `tools/factory/release.py`): each reading the branch, pushing its own commit and hearing of it, and gone between any two of these, while somebody opens the branch by hand, first at the commit to release and then with a section on top | **Yes**, every CI run that touches a spec: every state of `ReleaseBranchMC` (762 of them: three calls, two of them gone midway), with the branch opened in the end. Three naive versions must break: a push as git does it by itself, a forced push, and an answer that does not look for the section |
| `MainDeploys.tla` | What happens between a push to `main` and weft.sh (decision 0215; `.github/workflows/{ci,deploy-build,deploy}.yml`, `.github/deploy/{find-build,not-older}.sh`): pushes at any moment, for ever or until they stop; CI and the build of each commit, which take any time, end in any order and may fail; a Deploy run after every CI run, whatever its verdict, that waits for the build; and GitHub's queues, where one run goes, one waits, and a newer one takes the place of the one that waits | **Yes**, every CI run that touches a spec: every state of `MainDeploysMC` (7,554 of them: three commits that matter at once), with liveness, and of `MainDeploysAgainMC` (173,416: a person runs CI again twice, on any of them). Five broken versions must break: a push that ends the CI run that is going, one that ends the build of a commit CI passed, a Deploy run with nothing to deploy that takes the place of one that waits, one that ends the Deploy run that is going, and a deploy that does not look at what is live. `MainDeploysJobMC` (284,698 states) has the job that runs a red CI run again (decision 0267, `tools/factory/main_again.py`) with liveness, whether or not GitHub starts a deploy after such a run, and `MainDeploysJobAgainMC` (51,882) a person beside it. Three broken jobs must break: one that does not look for a newer run, one that leaves a newer run it cancelled, and one that leaves the deploy to GitHub |
| `MacRuns.tla` | The runs of `.github/workflows/mac.yml` on `main`, as #1009 and #1011 build them: pushes at any moment, for ever or until they stop; GitHub's queue, where one run goes, one waits, and a newer one takes the place of the one that waits; each run ending green, red or with no Mac; and a run that no Mac took, which looks for a newer run and then, in a step of its own, starts one of `main`'s newest commit with a count one higher, up to six | **Yes**, every CI run that touches a spec: every state of `MacRunsMC` (358 of them: any number of pushes, six runs in a row), with liveness. Three broken versions must break: a run that asks for its own old commit again, one that forgets the count, and a push that ends the run that is going. `MacRunsBlindMC` (358) asks without a look, and holds too |
| `ScenarioClouds.tla` | The cloud account a dashboard scenario connects, beside the autoscaler (`noClouds` in `web/dashboard/tests/steps/fixtures.ts`): scenarios one after another in one team, each connecting an account whose autoscaler is on and turned off a call later or left on, the test server going quiet, and passes that read the account at any time and add a server any time after, to whichever account is there by then; a server the scenario makes, removed in two steps by it or its clean-up, and passes that finish it between the two | **Yes**, every CI run that touches a spec: every state of `ScenarioCloudsMC` (122 of them), with liveness. Four naive versions must break: turning the account off and nothing else, an account that stays on after its scenario, a scenario that fails for a server a pass finished, and one that knows only the servers it removed itself |
| `PreviewComment.tla` | The comment on a pull request that says how its preview stands (decisions 0032 and 0084; `update_comment` in `bins/control-plane/src/pull_requests.rs`): a build and both smoke reports each telling of a change at once, in any control plane, reading the newest deployment, writing the comment for as long as GitHub takes, and looking again | **Yes**, every CI run that touches a spec: every state of `PreviewCommentMC` (3,125 of them), with liveness. Two naive versions must break: each writes once, and each writes twice at most |
| `FirstCall.tla` | A server's first call, which is the event `server_connected` (decision 0028; `ServerStore::called`, `heartbeat` in `bins/control-plane/src/http/agent.rs`): calls that name one server, of its team and of another, under way at once at any number of control planes, each writing the server's record or turned away, and sending the event if its write was the first; a stop before the send, a send that fails, and a server buried before it ever called | **Yes**, every CI run that touches a spec: every state of `FirstCallMC` (three calls of one team, two of another), with liveness. Two naive versions must break: looking for the record and writing it in two steps, and sending before it is known whose the server is |
| `TeamActive.tla` | The event that says a team still runs an app, once a UTC day (decision 0028; `crates/application/src/team_active.rs`, `bins/control-plane/src/team_active.rs`): control planes looking at one team with no lock between them, each reading whether it is active and which day it is, taking the day in the store in one step and sending; midnight, the store dropping what was taken a day ago, a stop or a send that fails between any two steps; the team turning active and not | **Yes**, every CI run that touches a spec: every state of `TeamActiveMC` (39,076 of them: two control planes, three days, two stops), with liveness. Three naive versions must break: what was sent kept in the process alone, looking for the day and writing it in two steps, and sending after midnight what was taken before it |
| `TestPorts.tla` | The ports that copies of one test pick when they run at the same time on one machine (`tools/lib/e2e-up_test.py`, held to it by its `test_copies_that_begin_at_the_same_number_never_have_a_port_in_common` and `test_no_port_is_picked_while_another_test_may_be_starting_a_program`): each copy going through the blocks of numbers once from any of them, binding a block's mark, binding each port of it and letting it go; then its tests side by side, using a port and letting go of it again, and starting programs that have the copy's sockets for a moment; or ending at any moment | **Yes**, every CI run that touches a spec: every state of `TestPortsMC` (19,256 of them: two copies, three ports each, and just the blocks for them), with every copy getting its ports. Four naive versions must break: picking a port with no mark, letting go of the mark once a port was looked at, blocks that begin at any number, and picking ports while the tests start programs |
| `OutageEvents.tla` | The event `server.offline`, queued once for each webhook that listens (decision 0236; `servers_offline` in `bins/control-plane/src/hooks.rs`, `emit_missing` in `crates/application/src/webhooks_deliver.rs`, `missing` and `enqueue` of both stores): servers going offline while control planes look with no lock between them, each look reading at once which events the webhook misses and then queueing those one by one, each judged again as the webhook's row is held; deliveries ending, a person turning the webhook on and off, and looks that end on the way | **Yes**, every CI run that touches a spec: every state of `OutageEventsMC` (14,232 of them: two control planes, three outages, room for two deliveries, two looks that end on the way), with liveness, deadlock checking on. Five naive versions must break: queueing what the read found without asking again, not asking again whether there is room, taking an event whose delivery ended for missing, reading for a webhook that does not listen, and asking about an outage at the first look alone |
| `WebhookLease.tla` | One webhook's delivery sent by control planes that each claim it under a lease (decisions 0209 and 1288; `claim`, `read`, `post` and `keep` in `crates/application/src/webhooks_deliver.rs`, `deliver` in `bins/control-plane/src/hooks.rs`, `claim` and `end` of both stores): each waiting for a place at the database before it reads the webhook, and again before it keeps how the POST ended, either wait longer than the lease; endpoints that take it, refuse it or never answer; and control planes that stop at any step | **Yes**, every CI run that touches a spec: every state of `WebhookLeaseMC` (1,934 of them: two control planes, a lease twice as long as a POST may take, three troubles), with liveness, deadlock checking on. Four naive versions must break: POSTing however little of the lease is left, POSTing with exactly a POST's time left, a store that takes an end from whoever brings it, and one that never hands out a claim whose lease ran out |

## What `Idempotency` claims

- `AtMostOnce`: however many requests carry one key, and however they interleave, it changes something once at
  most. Taking the key must be one atomic insert-if-absent; `IdempotencyMC.must-fail.cfg` checks first and
  takes later, and two requests both run.
- `FreshIsTheRun`, `ReplayIsTheRun`: a fresh answer is a run that changed something, and a replay is that
  run's answer, for the same request.
- `MismatchNeverRuns`: a different request under a used key never runs.
- `EveryRequestSettles`: every request is answered unless a crash cut it off. A cut-off request keeps its key
  in flight; `IdempotencyMC.must-fail-expiring.cfg` gives it back and the retry writes a second time. So does the key
  of a request that failed after its write began (its answer could not be read back, say):
  `IdempotencyMC.must-fail-forgiving.cfg` gives that one back, and production is rolled back twice.

## What `Promotion` claims

- `LiveIsPlaced`: what production serves is placed on one server, which runs its background jobs. A promote that
  places nothing (`must-fail-unplaced`) leaves a project whose first production was made as a preview on none.
- `BuiltWhereItRuns`: a server builds a deployment again only where an app it runs as is placed.
- `ProductionServes`: the server production is placed on comes to have the build. `must-fail-own` judges a rebuild by
  what the deployment was made as, and production's server never gets a promoted preview's. A preview deployed from a
  folder is left out: it has no commit, so a server production runs on already, or moves to, never has its build.
- `PlacedWhereItServes`: a promote that places production places it where the build is, or where it can be made.
  `must-fail-anywhere` places a folder's preview wherever production fits, where it never serves.

## What `ServerLifecycle` claims

- `NeverOverMax`: no team pays for more machines than the limit it set on its account. A reservation is kept
  until the provider says no or a listing shows no machine; `must-fail-forget` frees it when the answer is lost,
  and a second machine is made beside one that was made after all.
- `NoneForgottenRunning`: the control plane never forgets a machine that is still running, whoever asks for its removal:
  `must-fail-byhand-forgets` is a person removing a reservation whose answer was lost, its machine asked for by an empty
  id, "not found", and forgotten. Each team has an
  account of its own, and the autoscaler's pass for a team lists that account and acts with its token on that
  team's servers alone (`ServerLifecycleTeamsMC`: two teams, two control planes whose passes are for either).
  `must-fail-crossteam` settles and destroys every team's servers against the one account its pass lists: the
  other team's reservation, whose machine runs in its own account, is freed as "not found", and its machine is
  "removed" from an account it was never in, then forgotten while still billed.
- `NoAppLost`: a machine is only removed with no app on it. A server that never called in is given up on with a
  tombstone written only where no record exists; `must-fail-unfenced` destroys it from what it read, after its
  agent called in and took an app.
- `NoneForgottenInUse`: a server is forgotten only with no app placed on it and, where its agent called in, once it
  is retired, so that nothing is placed on it later. `must-fail-quiet` is a server whose creation went unanswered,
  whose agent called in and took an app, and whose machine was then deleted at the provider: a person's removal found
  it in no list and forgot it, its app still placed there.
- `EveryPlaceGivenBack`: a retired server is destroyed, if its machine still runs, and gives up its place under the limit
  in the end, whichever of its team's accounts it is in and whatever that account's mode. `must-fail-kept` keeps that same
  server for its record, and its place is held for ever; `must-fail-oneaccount` looks only at the account it adds servers
  in, and what was retired in another is billed for ever.
- `PhasesFollowTheTable`: every server moves only along `Transitions`, which `server_phase.rs` mirrors.
- `EveryMachineManaged`: every running machine ends up recorded or removed, never billed unseen;
  `must-fail-noreconcile` never lists the provider, and a crash after the create leaves one nobody manages.
- `NoDeadServerForever`: a machine whose first boot never calls in is removed in the end where its account's mode is
  on, and stops holding the autoscaler in "a server is booting"; `must-fail-nodeadline` has no deadline.
- `OnlyPeopleGiveUp`: no pass gives up on a server in an account in a dry run or whose scaling is off;
  `must-fail-anymode` does.

## What `Deploys` claims

- `ServesReady`: production serves a ready revision that was built, or nothing before the first; `must-fail-guess`
  takes a build that succeeded for ready though its report was lost, and one the project's rules skipped goes live.
- `NeverOlderOnItsOwn`: a build finishing never takes production back to older code; `must-fail-naive`
  promotes every ready build, and a slow build of an earlier push replaces a newer one. `must-fail-stale`
  judges "newer" against production as it was when the build finished, not the alias its compare-and-set
  read, and the same happens.
- `RollbackHolds`: after a rollback, production stays where the person put it until a person promotes
  something; `must-fail-nopin` lets a build that was still running put the bad code back.
- `PromoteHolds`: a build that stood ready as a person promoted an older one never goes live by itself later;
  `must-fail-gives-way` judges a promotion made late by "newer" alone.
- `EndsOnNewest`: left alone, production ends on the newest deploy that built, whatever order builds finished in, and
  whether or not a control plane stopped between keeping a build ready and moving production; `must-fail-once` takes
  the server's repeated report as done, and production stays on the older build for good, as it does with
  `must-fail-reports`, which waits for a report from a server that is gone.
- `EveryEndIsTold`: the queue lets go of every build that succeeded in the end, whoever stopped on the way.
- `NeverReplays`: a report repeated once the job queue was told of its build's end moves nothing; `must-fail-again`
  promotes again, over a person who has put production elsewhere since.

## What `GoingLive` claims

- `StopsOnTheTruth`: a page that asks no more shows the deployment as it stays; `must-fail-building` asks only while it
  builds, reads it between "ready" and production moving, and never says that production serves it (#1277).
- `SaysItIsLive`: once production serves it, the page says so without being loaded again.
- `StopsAsking`: no page asks for ever; `must-fail-for-ever` asks until it is live, which one that a person passed over
  never is.

Not modelled: what a person does to production after it went live, which an open page reads as it is next loaded.

## What `Rebuild` claims

- `BuiltWhereItLanded`: a build counts only in the folder it was made in; one finished after its folder was lost
  is not there.
- `WorksOnlyForItsFolder`: the agent never builds for a folder it does not have.
- `OneAtATime`: a folder's rebuild is never queued or running twice at once, even when one control plane read
  the clock a round before another; `must-fail-twice` keys by round with no pending key, and both queue one.
- `EventuallyBuilt`: the server ends up with its build, whatever failed and however often its folder was lost;
  `must-fail-noretry` keys by folder alone, as decision 0036 first did, and a rebuild that gave up is never asked
  for again. One deployed from a folder has it once its sealed copy is in the bucket to stay, however late that is.
- `RunsWhatWasDeployed`: the server never runs what was not built from the revision; `must-fail-branch` builds the tip
  of the branch where the bucket has no copy of a folder's build.

## What `BuildServers` claims

The model's build servers are those that may build for the app's server: labelled `build`, their agents building for
others, and not known to have another kind of processor (`may_build_for`, decision 0094). Queueing the prebuild, claiming
it and waiting for it all ask that function, so `EventuallyEnds` holds for a team with servers of both kinds. For an app's
server that carries `build` they are those known to have its kind (`may_build_for_busy`), and it waits for none of them.

- `ReadyMeansTaken`: a deployment is ready only once the server that runs it has its build; `must-fail-ready` makes it
  ready as the build server finishes, and production goes live on a server with no build.
- `RunsOnlyWhatWasBuilt`: the app's server runs a build a server made of the revision, whatever another server wrote
  where it is kept; `must-fail-unchecked` runs whatever is there.
- `CompilesOnlyWhenItMust`: the app's server builds from source only when no build server was online as it took its
  job, or the bucket did not get the build server's, or no longer holds it; `must-fail-eager` lets it take its job while a
  prebuild is still to come, and `must-fail-retry` has it build again a revision whose prebuild failed. One that carries
  `build` also does when nobody held a prebuild as it took its job.
- `PrebuildsOnlyWhileWaiting`: a build server never builds a revision whose server has already taken its job;
  `must-fail-stale` lets it claim the prebuild late.
- `NeverBoth`: the app's server never works a deploy while another server holds its prebuild. `must-fail-both` has one that
  carries `build` come back from other work and build at once, and `must-fail-away` has one without it build as soon as
  every build server is away, though one of them still has its lease. With `PrebuildsOnlyWhileWaiting` it is what the
  queue holds to in the step that hands a job out (`Job::may_be_handed_out`): the `JobQueue` contract has a case for each
  way the other job may stand, and `crates/adapters/postgres/src/tests_jobs_beside.rs` has two servers ask at once.
- `OneDeployAtATime`: two deploys of one app are never at work at once, on whichever servers and whichever labels the app's
  server carries; `must-fail-newer` has the app's server leave the older one to its builder and build the newer one
  meanwhile. A newer deploy waits until the older one has ended, not only until its job is taken: the app's server may be
  building it, which `must-fail-overlap` forgets. One whose deployment was kept ready still counts while a server is at
  work on it, which `must-fail-kept` forgets. `crates/application/src/helping_walk_tests.rs` walks this claim,
  `NeverBoth` and `EventuallyEnds` over the code, in every order of five steps, with both ways a deployment and its job
  may disagree.
- `EventuallyEnds`: every deploy that has a job ends, ready or failed, whatever its build servers do; `must-fail-waits` has an app's
  server without `build` wait for the prebuild while every build server is away, and `must-fail-queued` has one that
  carries it wait for a prebuild that is only queued while every other server is at work or away.

What `EventuallyEnds` rests on: the app's server is free again in the end. For one that carries `build` the others may stay
at work, or away, for good. One without it waits, as before, for a prebuild that is queued for servers at work, so there each
of them is taken to finish its other work in the end.

`BuildServersTwoMC` has the two deploys apart, with fewer comings and goings. In `BuildServersSlipsMC` the older one's
deployment and job disagree once (`Slips`): its job was never queued, or it is queued again and the deployment is kept
ready by a report that was only late. `must-fail-lost` has the first count for good, and `must-fail-over` has a server that
hands its builds over hold the job of the second for good: no newer deploy is built then. How far the models go: the app stays on its
server, and one that is not placed yet is left out (decision 0094).

## What `Replicas` claims

- `NoneDropped`: no request reaches a replica that is not serving, finds no replica to go to, or is cut off by a
  stop. A replica leaves by being unpublished first, and is stopped once the router has read upstreams without
  it and nothing is in flight there; `ReplicasMC.must-fail-nodrain.cfg` stops it at once. The old revision stays
  published while the router may still send to it: its table names it, or a request matched to it has not been
  sent yet. `must-fail-unrouted` unpublishes it as soon as production moves, and `must-fail-tableonly` asks the
  router only about its table; in both, a request the router matched to the old revision before reading the new
  table finds nothing to go to.
- `RoutesOnlyHealthy`: the router only has replicas that passed their health check;
  `ReplicasMC.must-fail-unchecked.cfg` publishes them once started.
- `AlwaysServing`: the revision the router routes to always has a healthy replica published, through every
  rolling deploy and scale-in. Production moves only once a new replica is published (`must-fail-early`), and the
  agent never unpublishes the last healthy replica of the revision production serves (`must-fail-lastone`). The
  model's first check found an agent stopping the new revision's only replica right after the switch.

The model reads the router's state at the moment the agent acts. In the code, the agent acts on the router's
last report instead. That is sound because the report is one moment: the router reads its table and counts
matched requests under one lock, and its upstreams and in-flight counts under another, and the report holds
both.

Crons need no claim here: the agent fires each one once a minute through the router (`CronFiring.tla`), which
sends it to one replica, so replicas cannot run it twice.

## What `Lifecycle` claims

- `OneLiveInstance`: an app is never running on two servers, including when a wake places it elsewhere.
- `LiveOnlyAtHome`, `ServingIsLive`, `NothingLiveWhenStopped`: the router serves only what has a process
  behind it, and nothing runs for an app that is building, frozen, waking or failed.
- `FrozenHasValidSnapshot`: Frozen implies a valid snapshot exists. The naive freeze (mark Frozen when the
  checkpoint starts, upload after) breaks it, and `LifecycleMC.must-fail.cfg` keeps that version.
- `HeldOnlyWhileWaking`, `HeldRequestsAreAnswered`: a held request is served or gets a retryable error, never
  dropped.

Every state change in the model goes through `Go(event, to)`, which only takes steps in the `Transitions` set;
`crates/domain/src/lifecycle_conformance.rs` fails unless that set equals the Rust `TRANSITIONS` table. Its
assumptions are at the top of the file: the agent reports a process stopped only once it is, an upload is
confirmed only once the object is durable, and the control plane never re-places a live app.

## What `AliasSwap` claims

- `ProductionIsReady`: production always points at a ready revision whose image exists.
- `RollbackAlwaysPossible`: every revision kept for rollback still has its image.
- `NeverDark`: once production points somewhere, it never points nowhere again.

The collector must decide each deletion against the alias as it is (`ProductionAlias::retains`, in the same
transaction as the delete). Deleting from the set it read earlier breaks both safety claims: a promote in
between makes it delete the image production now serves, or the one a rollback would return to.
`AliasSwapMC.must-fail.cfg` keeps that version.

## What `PreviewRemoval` claims

What must never happen:

- `RemovedIsNotRouted`: no routing table names a removed deployment at its branch's address, and the branch does not fall
  back to an older one.
- `ProductionKeepsItsBuilds`: the build of what production serves or can be rolled back to is deleted neither from the
  server nor from the bucket.
- `GoneForGood`: a removed deployment that production does not keep is never one production is pointed at again. So a server
  or a pass may delete a build some time after it was told, without asking again, as `AliasSwap`'s collector may not.
- `TakesOnlyWhatWasThere`: a removal takes no deployment made after it was asked for, and nothing once the branch was
  pushed since, also by a push that builds nothing. Each is held to its own request.

And in the end:

- `DeletedGoes`: a branch that is deleted and not pushed again has no preview, but for one a person deployed by hand since.
- `PushedStays`: a branch whose last word from GitHub is a push that builds has a preview, unless its build failed or a
  person removed it since that push.
- `PromotedGoesLive`: production comes to serve the build of a preview a person promoted, whoever removes the preview
  meanwhile, unless that build failed or a person chose something else since. So does the build a changed variable makes.
- `GoneIsCleared`: a deployment that is gone has its build on no server and not in the bucket, also when it came late.

The flawed versions, each in a `must-fail` config of its name:

- `PreviewRemovalMC`: `by-name` takes a deployment made by hand during the 7 days, and `asked-by-name` one made after a
  person's request read the newest. `trusting` removes what it read as
  due, though a push called it off in between. `any-request` takes what a person's request in hand names. `quiet` has a push that builds nothing leave it waiting. `unnoticed`
  leaves the alias's version as it is, and `read-first` has a promote read the deployment before the alias: either way
  production is pointed at a deployment that is gone. `unfiltered` makes the routing tables without looking at what was
  removed.
- `PreviewRemovalGitHubMC`: `same-commit` takes the push that brings a removed preview back for one delivered twice, and
  builds nothing. `called-off-once` leaves a removal waiting that was written down while a push was in hand; the next
  deletion keeps it, and it names an older deployment, so the newest never goes. `redeployed` has a changed variable
  deploy the preview again while its removal waits: nothing takes the new one.
- `PreviewRemovalBuildsMC`: `hasty` deletes a build as soon as its deployment is removed.
- `PreviewRemovalPromoteMC`: `marked` has a removal mark production's build of the preview too. Removed while it builds, it
  is gone, and the promote is lost without a word.
- `PreviewRemovalPromoteAgainMC`: `copied` begins that build as its preview is now. Made again by a changed variable after
  the preview was removed, it is gone from the start, and production keeps the old values.
- `PreviewRemovalBucketMC`: `once` clears the bucket once, and `since-removal` counts the day until the last pass from the
  removal, which may be long over when production lets go: the archive arrives after either's last pass.

One spec, checked in parts, since all of it at once has over 19 million states: the builds read what is removed and what
production keeps, and decide neither, and production has no say in which previews go. A person's removal stands for the
pass's beside a promote: both mark by the same step.

Taken as given: an archive arrives within a day of its URL, which works for 15 minutes; a removal, the deletion that is
written down, and a push's deployment with the calling off are each one transaction. The last word from GitHub is the one
Weft wrote last: a deletion that arrives late, or a push, is not told from one that came in order (decision 0258). So
`DeletedGoes` says nothing of a deletion that arrives while the push before it is still handled: writing its deployment,
the push calls it off, and the preview stays until somebody removes it. A push whose control plane stopped was not
answered, and nothing is claimed of it. Two deliveries of one push handled at once may both deploy, as today. What
production is pointed at directly stands for its own build of a preview, or for a deployment from when the branch was
the production branch: `promote` takes no other (decision 0248). The model lets any deployment be one of those, and any
be promoted as a preview too. A build goes live as a promote does; `Deploys` says when one does, and `AppKeys` which
build a promote asked for again is answered with. One that production waits for is told of again until it is live.

Not modelled: the moment a project's production branch changes, two branches whose names make one address, a server that
lacks a build and makes it again (never one that is gone; one asked for just before is deleted as any other build is, as
the server asks again), the server's own routing table and processes, and a build that waits in the queue as
its deployment is removed.

## What `JobLease` claims

- `AttemptsWithinLimit`: a job is never tried more often than allowed.
- `AcceptedOnce`: a job's outcome is accepted once. An agent that lost its lease cannot report over its
  successor; the control plane accepts a report only from the agent holding a live lease (`Lease::finish`).
- `OneServersWord`: what is known of a finished job is the word of the one server it ended under, whose report may
  come twice (its answer lost). `JobLeaseMC.must-fail-finished.cfg` keeps the version that took a matching report from
  any server that had worked on it.
- `FinishedStays`: a finished job stays finished.
- `EveryJobSettles`: every job ends, succeeded or failed after its attempts ran out.

Two things the model taught. Renewals are capped per attempt (`max_renewals`, a job's time limit): without
the cap a hung agent renews for ever and `EveryJobSettles` fails (checked by removing it). And claiming needs
strong fairness: an agent whose network keeps flapping makes a job claimable only now and then.
`JobLeaseMC.must-fail.cfg` keeps the naive control plane that takes any working agent's word.

## What `RunOnceMC` claims

- `NeverRunTwice`: never two servers at work on one run. A build that loses its server is tried again elsewhere,
  while the quiet server may still be building; a migration run twice that way is worse than one not run, so a run
  allows one attempt (`Runs::start`), and one whose server goes quiet fails.
- `EveryJobSettles`, `AcceptedOnce` and `FinishedStays` hold for a run as for a build.

`RunOnceMC.must-fail.cfg` keeps a run tried three times, as a build is: an agent cut off past its lease is still at
work when another agent claims the run.

## What `BackgroundJobs` claims

- `AttemptsWithinLimit`: a job is never delivered more often than it allows.
- `DecidedOnce`: its outcome, done or dead, is decided once.
- `DecidedByLastAttempt`: by the last attempt made, never by a delivery its successor replaced. The store takes a
  report only for the attempt it holds (`BackgroundJob::report`), and still takes it after the lease ran out while
  no successor has been handed the job, so a slow answer spares a second delivery.
  `BackgroundJobsMC.must-fail.cfg` takes any delivery's word.
- `DoneMeansAnswered`: done only when the app answered 2xx.
- `NeverEarly`: a job is handed out only once its backoff has passed (`BackgroundJobsMC.must-fail-early.cfg` hands it
  out at once).
- `SettledStays`, `EveryJobSettles`: done or dead stays so, and every job gets there. Retrying without a limit
  never ends for a broken handler (`BackgroundJobsMC.must-fail-endless.cfg`).

What it does not claim: that the app sees a job once. A delivery whose lease ran out is not stopped, so a slow
handler can run beside its successor; deliveries are at least once, and each carries the job's id for the app to
notice a repeat.

## What `AgentUpdate` claims

- `BadNeverPassesCanary`: a bad release never passes its current rollout stage.
- `BrokenNeverPassesCanary`: nor does one that runs on every server and breaks the apps there, unless a server that took
  it stopped calling, or no control plane could be reached, before it could say so in its hour.
- `NoStageSkipped`: no stage is passed before as many servers run the release as it reaches, but for those of a team it
  is held back from. They are the very ones it reaches, unless one of those never asks for work or the control planes
  were out of reach: others may stand in then.
- `EachStageLastsItsHour`: no stage is passed while a server it waited for has not run the release for an hour.
- `NobodyBeyondInTheHour`: no server beyond the stage takes the release while one that runs it is in its hour.
- `NotFinishedInTheHour`, `LastStageLastsAnHour`: the rollout has not finished while a server that took the release before
  that is in its hour, nor within an hour of its last stage's beginning.
- `OneTeamDecidesForItself`: one team's servers alone, whatever they say of the release, however many they are and
  whenever they say it, never halt the rollout for another team's servers and never send one back.
- `FinishedStays`: once the rollout has finished, only the kill switch halts it, and a server that then takes the
  release and fails holds it back from nobody, its own team included.
- `AwayIsNobodysFault`: a release that runs on every server, none of which is gone, is never halted or held back but by
  the kill switch, though the control planes are out of reach for a while and servers go back meanwhile.
- `CanAlwaysGoBack`: every server running the release can return to the version it ran before.
- `HaltStopsEverything`: the kill switch halts every stage and stays pressed; once halted, the rollout stays
  halted, no stage advances and no server is told to take the release.
- `HaltedRollsBack`, `HeldBackRollsBack`: a halted rollout ends with every server still calling in back on its
  previous version, one whose answer to take it was on its way included, and one held back from a team with every one
  of that team's: where a control plane has one team, one unhealthy server sends every server back.
- `LateGoesBack`: a server that took the release once the rollout had finished, and said that it broke its apps, ends on
  its previous version too, though the release is held back from nobody. Checked in `AgentUpdateAppsMC` alone: no second
  control plane or absence changes what one server is told.
- `ReachesAllItRunsOn`: a release not halted reaches every server it runs on that asks for work, but for the teams it is
  held back from and the servers that said it broke their apps.

What it does not claim: that no server takes the release once it is halted. An answer to take it may be on its
way as the kill switch is pressed; that server takes it, and is told to go back at its next claim. Nor that a bad
release is caught when the agent's own checks pass it: "bad" is a release that fails them or does not start, and one that breaks apps is caught where the servers say so. Nor how
long anything takes: that a server's hour and the quiet one pass is a step here, and how long they are is the
code's (`SOAK_SECONDS`, `QUIET_SECONDS`). It takes for granted that a server that asks for work does so within an hour of
its stage's beginning while a control plane is there. Nor that two teams whose servers both lie are not
one person: they halt a rollout that has not finished, when they are a quarter of the teams that took it.

`AgentUpdateMC.must-fail.cfg` advances a stage once its servers have the release, without waiting for their
health reports: a bad release gets past the canary. `Rollout::advance` waits for every updated server to
report healthy. `AgentUpdateMC.must-fail-eager.cfg` is the first version of `advance`, which waited only for the
servers that had taken the release: once the canary was healthy, the early stage was passed before any early
server had tried it. `advance` now waits for every server the stage reaches. `AgentUpdateMC.must-fail-no-hour.cfg`
is `advance` before 23 December 2026: a stage moved on as its servers called in. `AgentUpdateMC.must-fail-quiet-from-take.cfg`
adds the hour alone: the quiet hour, counted from the last take, is over before it, so whoever asks takes the release beyond
the stage. `AgentUpdateMC.must-fail-lost.cfg` writes back what a control plane read, changed, over whatever
another wrote since: an advance read before the kill switch is written after it, and the rollout runs on. The
store changes a rollout by compare-and-set. `AgentUpdateMC.must-fail-answer.cfg` tells a server to take the
release whether or not the record took it: the kill switch pressed in between leaves a server on the release that
is never told to go back. A control plane answers "take it" only after its write of that succeeds.
`AgentUpdateAwayMC.must-fail.cfg` holds the control planes' absence against the servers: one that went back as nobody
answered it, or that had no one to call, halts a release that runs everywhere.
`AgentUpdateTeamsMC.must-fail.cfg` is the rule before 21 December 2026: one unhealthy server halted the rollout for
every team's, whenever it took the release, so any team's server could send every other's back from a release they had
long run. `AgentUpdateTeamsMC.must-fail-idle.cfg` waits for a server a stage reaches as long as it calls in: one that
never asks for work keeps the release from everyone. `AgentUpdateTeamsMC.must-fail-finishes-at-once.cfg` lets the quiet
hour in which others stood in for such a server count for the last stage it opens: the first server to take the release
there finishes the rollout, and no failure after it halts anything. `AgentUpdateAppsMC.must-fail-deaf.cfg` is the rule
before 24 December 2026: the hour is waited and nobody listened to, so a release that breaks every app goes on past the
canary. `AgentUpdateAppsMC.must-fail-leaves-late.cfg` sends back only the servers of a halted rollout or a team it is held
back from: one that says so after the rollout finished stays on the release.

## What `AgentRelease` claims

- `NamedLastWins`: the release rolled out is the one named last, whichever control plane hears a claim after that. A
  control plane names its release with the first claim it hears, and again once it is started again.
- `NamedAgainStartsAfresh`: a release named again after another starts afresh, halted before or not.
- `HaltStands`: a halted release runs again only if a control plane named it, after another release, since the halt. One
  that named it before and is still there does not start it, nor does one that is started while it is halted.

What it does not claim: anything of the servers, which are `AgentUpdate`'s.

`AgentReleaseMC.must-fail.cfg` leaves the record as it is when no server has to move to the release named, as the control
plane did before 22 December 2026: naming the release before and then the halted one finds it halted still.
`AgentReleaseMC.must-fail-stays.cfg` has a control plane put its own release back whatever took its place: beside a new
one that names the release before, it undoes the kill switch.

## What `RolloutTold` claims

- `NeverTwice`: a team is never told twice of one server in one rollout. A release named again after another is a
  rollout of its own.
- `NeverUntrue`: it is never told of a server that the rollout does not hold as unhealthy for its apps.
- `HeldIsTold`: a server the rollout holds as unhealthy for its apps has been told of, in the end.
- `SaidIsHeard`: a server that keeps saying so within its hour does not stay healthy there for ever.

What it does not claim: when a server counts as unhealthy, and who goes back, which are `AgentUpdate`'s.

The store saves the rollout at the revision it was read at and writes the word in the same step, both or neither.
`RolloutToldMC.must-fail-split.cfg` saves first: a control plane that stops before the word leaves a server every later
claim finds unhealthy already, and nobody told (`changes_nothing_when_the_word_cannot_be_written` in the store's
contract). `RolloutToldMC.must-fail-blind.cfg` writes the word whether or not the save took: two control planes that read
the same rollout both tell (`of_two_saves_from_the_same_read_one_alone_tells` there, and the application's
`control_planes_that_hear_of_broken_apps_at_once_tell_the_team_once`).

## What `SpreadEnded` claims

- `EndedIsTold`: every spread that a deploy's memory ended is in the team's log, in the end.
- `NeverMore`: no entry tells of a spread that did not end, or tells of one twice.

What it does not claim: when a spread has no room, and what it has, which are `SpreadMemory`'s.

The store writes the entry in the step that ends the spread, both or neither, since the next hand-out finds no spread to
end. `SpreadEndedMC.must-fail-claimed.cfg` writes it once the claim is done, and one that fails before that leaves nobody
told. `SpreadEndedMC.must-fail-returned.cfg` writes it when the claim fails too: a control plane that stops in between
still loses it. `SpreadEndedMC.must-fail-asked.cfg` writes it at every hand-out of that deploy, so the claim after a
failed one tells it again. The store's contract is held to it (`weft_testkit::tells_of_spreads_contract`), and the
application's `a_claim_says_which_spreads_the_deploys_memory_changed_and_the_log_why_one_ended_also_if_it_fails_after`.

## What `FreezeWake` claims

- `NoneDropped`: no request is ever sent to, or being served by, a stopped process.
- `FrozenStaysDown`: a frozen app stays stopped until it is woken, whatever the reconcile loop does.
- `HeldAnswered`: every held request is served or gets a retryable error, through the protocol and not the
  router's timeout (which has no fairness in the model).
- `HeardAgain`: a command the router sends an agent that has restarted is carried out in the end. The agent
  answers a command before any hello since it started `unheard` (not `stale`, which is a boot other than the one
  it heard), and the router says hello again and sends it once more.

The router's modes change only through `GoMode`, which takes only the steps in `ModeTransitions`;
`crates/domain/src/wake_conformance.rs` fails unless that set equals the Rust `MODE_TRANSITIONS`. The model
assumes the app does not crash: a crash drops what it was serving whatever Weft does.
`FreezeWakeMC.must-fail.cfg` keeps an agent that freezes on its own idle timer (it stops the app under a
request the router just sent); `-forgetful` a reconcile loop that ignores the frozen record; `-unordered` a
router that sends a wake while its freeze is out (the agent may take them in either order); `-unfenced` an
agent that acts on a freeze from a router that has since restarted and opened the app again; `-deaf` a router
that takes `unheard` as `stale` and never says hello again, as it did until a hand test found it: after the agent
restarted, every freeze and wake was refused until the router restarted, so it took idle apps for frozen while
they ran and told their visitors they could not start.

## What `Snapshots` claims

- `RestoresOnlyTheLatest`: a restore brings back the memory the app had when it last went down, never older. A
  wake removes the snapshot's record before it restores the image, so no snapshot is restored twice;
  `SnapshotsMC.must-fail.cfg` removes it after, and a crash between leaves a record of memory the app has since run
  on from, which comes back once the app is stopped and woken again.
- `RestoresOnlyWholeImages`: a restore is made only from an image its checkpoint finished. The record is written
  after the checkpoint; `-early` writes it before, and a crash in the middle of the checkpoint leaves a record of a
  half-written image.
- `WakesEnd`: a wake that has begun ends, with the app running and frozen.json cleared, whether it restored the
  snapshot or started the app afresh.

## What `CronFiring` claims

- `AtMostOncePerServer`: no server calls a cron for the same scheduled minute twice, restarts and a clock put back a
  little included. Each time a server's clock goes back further, a minute it had covered may be called once more.
- `OnlyProductionFires`: only a server that has held production calls crons, and never ahead of the time unless its
  clock is.
- `OnlyItsHomeFires`: only the server production is placed on as it checks calls its crons, not the other server of a
  move, nor the one it left while that forwards for it (`must-fail-routed`, the agent until 21 December 2026).
- `ItsHomeAlwaysFires`: and that server calls them for every minute it checks in, one it is leaving included: the
  server it moves to has covered those minutes already (`must-fail-arrived`).
- `SettledProductionFires`: once production stays on a running server whose clock is right, its schedule fires,
  whatever that clock said before. `CronClockMC.must-fail.cfg` keeps the agent before 21 December 2026, which took a
  watermark left by a clock far ahead for minutes covered, and called nothing until the time passed it.

Not claimed, because it does not hold: once across servers. In the minute production moves, the old server
(by routes read just before the move) and the new one can both call the same cron; TLC finds that trace.
Vercel says the same of its crons (a call may arrive more than once), so a cron handler should be
idempotent. `CronFiringMC.must-fail.cfg` keeps an agent that asks "does the schedule match now?" on every
check, and calls a minute again and again; `CronFiringMC.must-fail-forgetful.cfg` keeps one whose watermark
is in memory only, and calls a minute again after a restart within it.

A cron that runs a command (decision 0095) is due by the same check and watermark, so these claims hold for it as
written; that its command never runs twice at once on one server is one agent's lock, held by a test
(`bins/agent/src/cron_commands.rs`), not a race between processes.

## What `Names` claims

- `NeverInvented`: a name points only where its app ran at some time, or nowhere.
- `TheirsUntouched`: a record someone else keeps in the same zone is never changed or removed.
- `Converges`: once apps stop moving, every name ends up pointing where its app runs, and stays there,
  whatever writes failed, lost their answers or were cut off on the way; and Weft's mark is at a name just when a
  record of Weft's is, so nothing is left that a later pass would not know for Weft's.

Not claimed, because it does not hold: that a name never points at an old server. A pass that read where an
app ran before it moved, or before another control plane wrote the newer answer, writes what it read. The
next pass of any plane corrects it, and resolvers keep an answer for a minute
(`RECORD_TTL_SECONDS`) anyway, so DNS was never going to follow a move faster. `NamesMC.must-fail-cached.cfg`
keeps a plane that works from its own record of what it published rather than reading the zone each pass: a
write whose answer was lost leaves a removed app's name pointing at its old server for good, which is the
record a takedown has to remove. `NamesMC.must-fail-unscoped.cfg` keeps a pass that removes every name it
does not want, the zone owner's mail records included. `NamesMC.must-fail-address-first.cfg` keeps the DigitalOcean
publisher as it was, a name's mark made after its addresses and removed before them: cut off between the two, it left
an address no later pass knew for Weft's, pointing at a server for good.

## What `CertificateOrders` claims

- `NeverFiveAnHour`: no five orders of the name are refused in any 60 minutes, both ends counted, the hourly one made
  just before the word came included. Let's Encrypt forgives a name five an hour.
- `OnlyWhatWasPublished`: no word says what no control plane ever published at the provider.
- `AsksAtOnce` (a property of every step): a router that has a word leading to it, and has not been refused, asks at its
  next look: time never moves on over it.
- `RecordComesTrue`: once the app stops moving, the store's record is what the provider has, and that is where the app
  runs, also when the control plane that published the name died before it recorded it.
- `CertificateComes`: the router of the server where the app comes to rest holds its certificate.

The word is the store's record of where a name is published, which the router's table carries. After a refusal the router
waits a minute, and 20 minutes after each later one in a row; with no word, or one that leads to another server, an
hour. In the model a step of time is 10 minutes, so an hour is 6 steps and a later wait 2, and the first wait is 1 step,
shorter than a later one as a minute is. `CertificateOrdersMC.must-fail-deaf.cfg` has the router go by its own lookup:
its resolver remembers "no such name" from before the name was made, and the order waits for the hour.
`CertificateOrdersMC.must-fail-quarter.cfg` waits 15 minutes after each later refusal: orders at 0, 1, 16, 31 and 46
minutes are five in an hour. `CertificateOrdersMC.must-fail-early.cfg` records the word before the provider has the
name, so it says what nobody published. In `CertificateOrdersMC.must-fail-unrecorded.cfg` only a pass that changed
something at the provider records: the control plane that made the name dies before it does, every later pass finds
nothing to change, and the name has no word for good.

The control plane is held to it by `crates/application/src/names_recorded_tests.rs` (a pass cut off, a name refused, two
control planes) and `bins/control-plane/src/names_rest_tests.rs` (their loops wake each other, and come to rest). The
router's waits are held to it in `crates/domain/src/certificate_orders_tests.rs`: over any order of words, passes and
refusals, a name is asked for at exactly the looks `Due` says, and never five times in an hour.

Not claimed, because it does not hold: that the word is never out of date. A pass that read before another control plane
wrote records what it knows, and the next pass puts it right. Not modelled: several servers that ask for one name, each
of which counts its own orders; wildcard certificates; renewals, which go by no word; a router started again, which
forgets its refusals; and a name with no word that the router's lookup finds here, which is asked for on the ladder of
decision 0018 as before.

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

## What `Uptime` claims

- `OneCheckAMinute`: a project's production is checked once a minute, however many control planes run the loop.
  Claiming the minute must be one insert-if-absent; `UptimeMC.must-fail-unclaimed.cfg` checks without it, and
  each control plane checks every minute.
- `AlertsAlternate`: the activity log never says twice in a row that production went down, or came back.
- `FollowsTheNewest`: down means the newest check applied failed; up means the newest `DownAfter` checks did not
  all fail. A result for a minute no newer than the newest applied changes nothing; `UptimeMC.must-fail-unordered.cfg`
  applies each result as it arrives, and a success from a check that was slow to come back says production is up
  after two newer ones found it down.
- `ToldWhatStands`: what the standing says, the last alert says, whichever control planes stopped on the way: the
  alert is written with the change, in one step (`TellsOfUptime` in `crates/ports/src/tells.rs`, whose contract holds
  both stores to it). `UptimeMC.must-fail-split.cfg` moves the standing first, as Weft did until 21 December 2026, and
  a control plane that stops before the alert leaves an outage no later check tells of.
- `DownTakesFailedMinutes`: production is down only after as many minutes' checks failed as it takes.
- `Settles`: every check in flight is applied, or lost with the control plane that made it.

Not claimed: that every minute is checked. A control plane that stops mid-check leaves its minute claimed and
unchecked; the next minute is checked as ever, and failures are counted in a row of the checks there are.

## What `AuthSession` claims

- `RevokedDenied`: a revoked person is denied on their next request once the revocation reaches the router.
- `NoBreach`: no request reaches an app without a policy decision, including while the control plane is
  unreachable: nobody gets in without a session the router has no revocation for.
- `RevocationsArrive`: every revocation reaches the router (the control plane sends it whenever it is up).

In the code (decision 0014) a revocation is a member leaving the team: the router reads the members from
each routing table the agent fetches and checks every request against them, never against a member flag in
the signed grant. `AuthSessionMC.must-fail.cfg` keeps a router that remembers whom it let in and stops
checking them (a revoked person keeps getting in), which is what trusting that flag would be. `AuthSessionMC.must-fail-open.cfg` keeps one that lets requests through
while the control plane is unreachable. The first draft of `RevokedDenied` looked at whether someone had
been let in at any time, and failed for a request allowed before the revocation arrived: the claim is about
the next request, so the model counts at the moment of each decision.

## What `MembershipRefresh` claims

- `LeftWithinWindow`: someone GitHub drops from the organisation is let into nothing the organisation opens once a
  refresh window has passed since, however their sign-ins, grants and requests interleave with the clock.

GitHub tells nobody when someone leaves, so the claim rests on two bounds the code keeps (decision 0072): a grant
runs out a window after GitHub was read (`SignedIn::refresh_by`), and the control plane signs none from a session
read longer ago than that (`SignedIn::fresh`), sending the browser through GitHub again first.
`MembershipRefreshMC.must-fail-session.cfg` keeps grants that last as long as the session, as before the decision:
someone who left keeps getting in for hours. `MembershipRefreshMC.must-fail-stale.cfg` keeps grants of a window's
length signed from whatever the session read: each new grant carries the organisation they left, so short grants
alone are not enough. Checked by hand while writing it, not kept: that people do get in, and that someone who leaves
and joins again gets back in once they sign in again.

## What `KeptAnswers` claims

- `OnlyThisSignIns`: no tab draws an answer that was kept under another sign-in than the one the browser has now.
- `OnlyTheTeamTold`: once the control plane has told a tab which team its session acts for, or that it is on none, the
  tab shows no answer of another team, kept or fresh. That holds for what already showed when it was told.
- `OnlyTheTeamSaid`: once a tab has dealt with an answer that names the team, or says there is none, nothing that was
  asked for before it is kept of another team under the browser's mark, however late it comes and in whichever tab.
- `NeverOlder`: an answer never takes the place of a kept one whose question was asked after its own.
- `NothingHeldBack`: an answer is shown when it comes under the mark its question was asked under, or under none if there
  was none, and no newer one has named the team. The claims above say only what is never shown, so a dashboard that
  shows nothing would keep them all.
- `GoneInTheEnd`: once a sign-in was signed out of, replaced by another, or said by the control plane to be over, what
  was kept from it goes and stays gone, the word on its team too, as soon as a page of the dashboard is opened after
  the last write. That holds too for what another tab wrote just after the sign-out.

Each rule below names the action of `KeptAnswers.tla` it puts in words. Where the two differ, the model is right.

What the control plane has to keep (decision 0259; held by `bins/control-plane/src/http/mark_tests.rs`, and rule 4 by
`team_named_tests.rs` beside it):

1. Each sign-in gives the browser a new mark, together with the session's cookie, also when the same person signs in
   again. No mark is ever used twice (`SignIn`).
2. Signing out clears the mark, and so does the answer that the session is over (`SignOut`, `Refused`). That answer may
   come late and clear the mark of somebody who signed in since: they lose what is kept, and are drawn nothing that was
   kept of anybody else's.
3. Nothing but a sign-in sets a mark. `KeptAnswersMC.must-fail-mended.cfg` has an answer set one that is missing: it
   comes after its person signed out, their mark is back, and the browser draws their answers. A browser without a
   mark keeps nothing, and draws nothing that was kept, until its next sign-in, which is 12 hours away at most. The
   answers that come it still shows.
4. Every answer the dashboard shows or keeps names the team it was made for (`Answer`), in the header `x-weft-team`.
   `KeptAnswersMC.must-fail-guessed.cfg` takes them to be of the team heard last: an answer on its way while its member
   was moved passes for the other team's. Not keeping such an answer is not enough, as it is shown all the same.

What the dashboard has to keep. Held in `web/dashboard/src`: what a tab shows (rules 2, 4, 5, 7 to 9) by `whose.test.ts`
and `use-operation-teams.test.ts`, what is kept (1, 3, 4, 6, 10) by `kept-answers.test.ts`, and that the two are joined, from
the page's first draw on, by `kept.test.ts`. The scenarios of `features/dashboard/moving-around.feature` under "What I have
seen is there at once after a reload and in a new tab" hold it in a browser, against the real control plane:

1. Keep an answer under the mark the tab read before it asked, with the team it names and the time it was asked, never
   under a login (`Ask`, `Write`). `KeptAnswersMC.must-fail-login.cfg` draws what was kept before the same person signed
   in again.
2. When the answer comes, look at the mark again (`Arrive`). If it is not the one read before the question, drop the
   answer: neither shown nor kept. `KeptAnswersMC.must-fail-unlooked.cfg` keeps one person's late answer as the next
   one's. With no mark then and none now, the answer is shown, and not kept, nor is its word on the team (rule 10):
   `KeptAnswersMC.must-fail-markless.cfg` drops it, and a browser that signed in before there were marks shows nothing.
   That the session is over is acted on whatever the mark says (`Refused`): that answer has cleared the mark itself,
   before a script can look.
3. Reading what is kept and writing it back is one step across tabs, and the write gives way to a kept answer to the
   same question that was asked for later (`Write`). `localStorage` alone does not give that step, as the HTML standard
   promises no lock between tabs: hold one around both, a Web Lock for example. In
   `KeptAnswersMC.must-fail-unlocked.cfg` the older of two answers lands on the newer one.
4. Before drawing what is kept, look at the mark in the same go (`Draw`). Draw only what was kept under it, and without a
   mark nothing. A tab that was told its team draws only what is of that team, and one told "none" (rule 9) nothing.
5. A tab that finds another mark than it began with, or none where it had one, begins afresh with what it found: it
   forgets its team and clears what it shows (`ReadMark`).
6. Whoever reads the mark removes what is kept under another, and everything when there is no mark. Every page reads it
   first of all (`Load`, `ReadMark`). The tab that signs out is not enough: in `KeptAnswersGoneMC.must-fail-signer.cfg`
   another tab writes just after it, and that stays for good.
7. The newest question's answer says which team it is, for the whole page. An answer to an older question that names
   another team is dropped: neither shown nor kept, and it takes nothing down (`Arrive`).
8. When the newest question's answer names a team, everything the page shows of any other is taken down at once,
   whichever answer it is: `auth.whoami` is enough (`Arrive`). That holds too for the first answer a page gets, for what
   it had drawn from what was kept. In `KeptAnswersMC.must-fail-left.cfg` each part of the page waits for its own next
   answer, and the old team's projects stand there after the tab was told the new team.
9. A 403 from `auth.whoami` says that the session is on no team (removed from the only one, asked onto one, too new). It
   is an answer that names the team "none", so rules 2, 4, 7, 8 and 10 hold for it (`Answer`). The sign-in and its mark
   are still the same, so nothing else catches this: `KeptAnswersMC.must-fail-stays.cfg` takes it for an error, and what
   was kept of the team stays. A 403 from another operation may only mean that this person may not do that: it says
   nothing here.
10. Keep the newest word on the team beside the answers: the mark it was asked under, the team or "none", and the time
    it was asked (`Write`). A newer word that names another team removes every kept answer of the old one, in the same
    step under the lock of rule 3. An answer older than that word is kept only if it is of the team the word names. In
    `KeptAnswersMC.must-fail-forgotten.cfg` the answers go but the word is not kept, and a late answer brings the old
    team back. The word goes with the mark, as the answers do (rule 6).

Taken as given: a tab reads the mark at once; the tabs share one clock, so the times they asked at can be compared;
looking at the mark and at what is kept, one right after the other, is one step for drawing. So is reading the mark and
removing what is kept under another: do both under the lock of rule 3. Not taken as given: that nothing happens between
looking at the mark and writing. No lock holds the mark still, and the claims hold all the same.

Not modelled: what already stands on a page nobody touches after somebody signs out in another tab. Without a mark such
a page cannot tell that anybody did, so an answer that was on its way to it is shown there too. Not promised: a page
that has not been told its team yet may draw the team its member was on before, or was removed from, until one tab of
the browser has dealt with an answer that says so. A tab closed between hearing that and writing it down leaves it to
the next page, which asks `auth.whoami` again. One answer is followed on the screen and where it is kept; any other
answer of the page or the browser is there for what it says of the team, which is one for all of them.

## What `AskedAtGitHub` claims

- `OnlyWhatGitHubConfirmed`: nothing is granted unless GitHub named the very person who asked, after they asked.
  `must-fail-session` asks GitHub nothing, and `must-fail-anyone` does not compare the person: whoever sits at a browser
  left signed in confirms with a GitHub account of their own.
- `GrantedAsAsked`: what is granted is the request GitHub was asked about, of its kind and for its team. In
  `must-fail-who` the yes says who, and not what for, and grants whatever comes with it.
- `OneYesGrantsOnce`: one yes grants once, though the browser comes back twice at the same moment. `must-fail-looking`
  looks the nonce up and keeps it in a second step.
- `GrantedWhileItStands`: nothing is granted after its time ran out, or for a team the person is no longer on. Comparing
  both before the nonce is taken is not enough (`must-fail-early`): they are looked at again where the thing is granted.
- `NamedInTimeGetsIt`: whom GitHub names in time, still on the team, on a control plane that stays up, gets what they
  asked. `must-fail-one` has the browser keep one request, as the one sign-in cookie does: a second one asked in another
  tab takes the first one's place, and its yes is refused. Each request is kept by itself.
- `EveryRequestEnds`: every request is granted, refused or run out.
- `AskedAgainAfterACrash`: a crash after the nonce was taken loses that request, as its nonce stays taken. The same asked
  again has a nonce of its own, and is granted.

The control plane holds that GitHub's answer is to this very request. The `state` alone does that for a browser that
brings back what GitHub sent; whoever sits at the browser can put the `state` of one request beside the code of another.
The model lets them, and has the control plane refuse it. Its other assumptions: what is sealed cannot be read or changed,
and looking at the team and the clock is one step with granting. Not modelled: GitHub taking each code once, which would
only help, and signing in itself.

## What `CloudLimit` claims

- `NeverOverLimit`: an account never keeps more servers than its limit, however reservations, removals and changes
  of the limit interleave.
- `KeptInAnAccount`: a server is kept only while Weft holds its account, whose token alone removes it.

The store does each reservation, each change of the limit and each disconnect as one step under one lock (Postgres's
advisory lock, the fake's mutex), and the first claim needs both halves of decision 0073: a reservation counts against the limit the store
holds as it reserves, and a change refuses a limit below the servers kept. `CloudLimitMC.must-fail-stale.cfg` keeps
reservations against the limit a control plane read with the account, as before the decision: a limit lowered between
the read and the reservation is passed. `CloudLimitMC.must-fail-unchecked.cfg` lets a limit be set below the servers
kept. The race the first must-fail finds is a test in the Postgres adapter
(`a_limit_lowered_while_servers_are_reserved_is_never_passed`), which fails with the lock taken out.
`CloudLimitMC.must-fail-looked.cfg` reads that no server is kept and then removes the account, as before 22 December 2026:
one reserved between the two was made, and billed, in an account Weft held no token of. Its test is
`an_account_is_never_disconnected_from_under_a_server_being_made_in_it`.

## What `Allowance` claims

- `NeverPastAllowance`: no team adds more than its allowance in any window, however control planes interleave,
  however it removes what it added, and whether a plane gives a slot back or stops holding one.
- `MadeUnderASlot`: nothing is added without a slot taken for it.

The store counts the slots taken in the window and writes one more as one step under one lock (Postgres's advisory
lock for the team and the kind, the fake's mutex), and a slot stays taken when what it added is removed.
`AllowanceMC.must-fail-unlocked.cfg` counts and writes in two steps: two planes both see room for one.
`AllowanceMC.must-fail-existing.cfg` counts what is there now: removing a thing frees its slot, and the team adds
again. The race the first must-fail finds is a test in the Postgres adapter, which fails with the lock taken out.

## What `Takedown` claims

- `OperatorHasTheLastWord`: the reputation check never takes down a project the operator restored; only the operator
  takes it down again.
- `LeavesDNS`: a project taken down leaves Weft's DNS, however other control planes' passes and a deploy that finishes
  interleave with the takedown.
- `ComesBack`: a project put back, with something live, has its name in DNS again.
- `SaysWho`: who took it down is known while it is down, and only then.
- `TeamIsTold`: a team whose app the check took down was told so, and one whose app was put back was told that.

The zone is worked out leaving out what is taken down, so a pass that read before the takedown may publish the name
once more and the next takes it out; the check's takedown is one write the store makes only while the project is
neither down nor restored. `TakedownMC.must-fail-stale.cfg` reads, then writes later: a restore in between is undone.
`TakedownMC.must-fail-imperative.cfg` removes the name once at the takedown while passes ignore takedowns: the next
pass publishes it again, for ever. The race the first finds is a test in the Postgres adapter
(`the_check_never_undoes_a_restore_made_while_it_runs`), which fails against a check that reads and then writes; the
contract every store passes holds the same, one step after another. `TakedownMC.must-fail-split.cfg` tells the team in
a step after the change, which a failing store loses: the next pass finds the app down already and says nothing. The
operator's own takedown is told after it, since asking again takes it down, and tells of it, again.

## What `AlertOutbox` claims

- `MailedOnce`: no address is mailed an alert twice, unless a control plane crashed or stalled past its lease with a
  mail sent and not yet told to the store: once more for each such crash or stall, never more.
- `SentMeansMailed`: an alert ends as sent only once every address was mailed it.
- `ClaimsWithinLimit` and `EveryAlertEnds`: an alert is claimed no more often than it may be, and every alert ends,
  sent or given up; `EndedStays`: once ended, it stays as it ended.

The store takes a claim's word that it mailed an address, and how it ended, only while it still holds that claim (its
count of claims, `tries`), and a claim mails only the addresses the store does not already hold as mailed. A control
plane sends only while its own lease has time left as it reads its clock, and lets go of a claim whose lease has run
out. `AlertOutboxMC.must-fail-resend.cfg` mails every confirmed address on each claim: an address mailed by a claim
whose lease ran out is mailed again by the next. `AlertOutboxMC.must-fail-overrun.cfg` sends after its own lease ran
out: another control plane has claimed the alert meanwhile, and both mail the same address. Writing the model found
that a control plane must let go of a claim it holds past its lease: two that each sat on one deadlocked the outbox.

## What `LogsLeaving` claims

It is the model of each of the control plane's two buffers, its own lines' and that of the lines from servers, which have a
loop and a count each and share nothing.

- `EachLineAccounted`: a line a request wrote is on its way, taken by PostHog, or dropped and counted. None goes unseen, and
  nothing is there that no request wrote.
- `OnceAMinute`: standard error is told of dropped lines at most once a minute.
- `EveryLineSettles`: whatever PostHog does, each line ends as taken or told of, and then all is quiet.

A request never waits by how `Write` is made: it can always be taken. So can `NotLetIn`, a line from a server that is dropped
though there may be room: its server is past its limit, or no line could be made of what it sent. It is counted as one that
finds the buffer full is, in one step by the thread that gave it. `LogsLeavingMC.must-fail-clears.cfg` reads the count
and then sets it to nothing: a line dropped in between is never told of, so the code does both in one step.
`LogsLeavingMC.must-fail-echoes.cfg` puts the line that tells of dropped ones in the buffer as any other: a PostHog that is
down makes lines about itself. `LogsLeavingMC.must-fail-batches.cfg` tells only as a batch ends: what was dropped in the
last minute before all went quiet is never told of, so the loop wakes every five seconds with nothing to send too.

## What `LinesSwitch` claims

- `OffKeepsNothing`: while the agent's switch is off nothing waits to be sent.
- `NothingFromBefore`: what waits was written since the agent was last told to stop, so nothing from before is sent once its
  team turns it on again.
- `OnlyAClaimTurnsItOn`: it is on only while the last answer to a claim said so. The answer to a batch may be older.
- `StopsInTheEnd`: once a team that turned it off leaves it so, the agent stops and sends nothing more, whatever becomes of
  its calls.

`LinesSwitchMC.must-fail-peeks.cfg` puts a line in the buffer on the word of a look a moment before: one lands there after the
switch was turned off. `LinesSwitchMC.must-fail-keeps.cfg` leaves what waited in the buffer, and
`LinesSwitchMC.must-fail-revives.cfg` lets the late answer to a batch turn on what a claim turned off. A batch on its way as
the agent is told to stop cannot be called back: the control plane reads the switch for every batch, and passes none on.
How dropped lines are counted and told of is `LogsLeaving`'s to hold, for this buffer too.

## What `RouterLines` claims

- `RoutersGoOn`: a router that began to hand a line over is done with it, whatever the agent does or does not do.
- `NothingFromBefore`: a line that waits to be sent was written since the switch was last turned on. `turns`, by which that
  is told, is a history that no step reads.
- `LinesGetThrough`: a line on its way to the socket the agent holds ends with one kept, unless the switch turns, or the
  agent ends or stands still.
- `HeldIsThere`: the socket the agent holds is the one the file leads to.
- `GoneInTheEnd` and `ThereInTheEnd`: once the switch stays off there is no file, and once it stays on there is a socket
  whose lines are kept.

`RouterLinesMC.must-fail-waits.cfg` has a router wait for room: an agent that stands still holds it for ever.
`RouterLinesMC.must-fail-trusts.cfg` keeps a line because the switch is on as it is read: one written while it was off goes
out. `RouterLinesMC.must-fail-keeps.cfg` lets go of the socket only on seeing the switch off: turned off and on between two
looks, the old socket stays and nothing from it is ever kept. `RouterLinesMC.must-fail-leaves.cfg` starts an agent without
clearing the file of the one before it.

## What `ServerOffline` claims

- `OnceEach`: the team is never told the same thing twice in a row: offline, then back, then offline, whatever the
  number of control planes looking or failing it over.
- `NeverWrong`: the team is never told a server went offline while its agent was calling (a failover's entry, while
  nothing had failed over), nor that it is back before its agent called again.
- `ToldInTheEnd`: once the agent keeps calling, or stays gone, what the team was last told is what is so.
- `FailureTold`: a server whose apps a failover started elsewhere is told offline, however soon its agent calls again.
- `LogSaysSo`: what the store holds the team was told, the activity log tells them, though the store fails a write.

The store makes each change as one compare-and-set on the server's `offline_since`: a look's offline judged against
its agent's last call as the store holds it then, a back judged against a call since `offline_since`, and a failover's
offline, asked only by a control plane whose move took, judged by what the team was last told alone, `offline_since`
the last call the failure was judged by. The entry is written with the change, in one step (decisions 0074 and 0177):
`ServerOfflineMC.must-fail-split.cfg` makes the change first, as Weft did until 21 December 2026, and a store that fails
before the entry leaves an outage nobody is ever told of (`changes_nothing_when_the_word_cannot_be_written` in the
store's contract, which fails with the two in the old order). One gap is left: a failover whose own telling fails, for
a server that calls again within its minute, is not told (the entries of its apps' moves are); no step of the model's
"correct" mode fails there.
`ServerOfflineMC.must-fail-unlocked.cfg` has each plane write what it decided from its own read: two planes tell the
team the server went offline. `ServerOfflineMC.must-fail-stale.cfg` has the store check what the team was told but
take the plane's word, read before, for the last call: an agent that called in between is told offline. The first is
a test in the Postgres adapter (`twenty_control_planes_looking_at_once_tell_the_team_once_each_way`), which fails with
the condition taken out; the second is a case of the store's contract (`tells_a_team_once_its_server_goes_offline`:
a server whose agent called after the cutoff is not told offline). `ServerOfflineMC.must-fail-minute.cfg` judges back
by the minute alone: a server its failover told offline at half a minute reads back at the next look, its agent still
quiet. `ServerOfflineMC.must-fail-untold.cfg` has a failover tell nothing: flow 176 (`docs/e2e.md`) found a server
failed over and calling again within the minute that was never told offline. The first is a case of the store's
contract (`never_tells_a_team_its_server_is_back_before_it_calls_again`), which fails with `came_back`'s check of a
call since taken out; the second is the scenario "A failed server back within a minute is told offline, then back" in
`specs/features/failover.feature`, and the application's `tells_a_server_back_within_the_minute_back_once_it_calls`,
which fail with the failover's tell taken out.

## What `ServerFailover` claims

- `NeverRoomExceeded`: no server is given more apps than it has room for, however many control planes fail apps over
  at once.
- `NeverWhileCalling`: no app is failed over off a server whose agent the store holds as calling.
- `NeverAfterAnOutage`: no app is failed over off a server that was quiet only because every control plane was down.
- `OnceEach`: each failover moves an app off the server it was on, and an app is moved off the failed server once.
- `NoDoubleCron`: no two servers fire an app's crons at the same moment, even a server cut off from the control
  plane whose apps were started elsewhere.
- `OffAInTheEnd`: once the server stays dead with its router silent and the control planes up, every app ends up on
  another server.

Decision 0177 has the store make each failover one compare-and-set, judged as the store holds things then: the app
still on the failed server, that server's agent still quiet and the target's calling, room on the target counted
again. `ServerFailoverMC.must-fail-stale.cfg` has the store take the plane's read of who is quiet: a plane that read
the server quiet fails its app over after its agent called again. `ServerFailoverMC.must-fail-unlocked.cfg` does not
check the app is still where the plane read it: a second plane moves it again, off a server that is calling.
`ServerFailoverMC.must-fail-roomless.cfg` does not count the target's room again: two planes put both apps on a
server with room for one. `ServerFailoverMC.must-fail-lasttable.cfg` has an agent that cannot reach a control plane
fire crons from the last table it fetched: a server cut off after its apps moved fires them beside the server that
runs them now. `ServerFailoverMC.must-fail-nograce.cfg` has a control plane fail over as soon as it is back from an
outage: it reads every agent quiet before any has had a chance to call, and moves an app off a server that is fine
once its router is restarting. Writing the model found that an agent must fetch the table it fires from in the same
check: one that fired from what it last believed, while it could call, fired an app it had not yet been told had
moved.

The store's side is `MoveStore::fail_over`, under the lock that books and steps moves. Two tests in the Postgres
adapter fail with a lock taken out: `control_planes_failing_over_at_once_never_give_a_server_more_than_its_room`
(roomless and unlocked: without the pool's lock, two to seven of twenty failed servers' apps land on room for one)
and `an_agents_call_lands_wholly_before_or_after_a_failover_off_its_server` (stale: an agent's call writes its
server's row without the pool's lock, so the failover holds that row too, or it moves an app off a server whose agent
has just called). The store's contract holds the rest, one step after another:
`fails_an_app_over_from_a_quiet_server_once`, `fails_over_only_from_a_server_whose_agent_is_quiet` and
`fails_over_onto_room_left_beside_a_servers_apps_and_bookings` among them.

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
server: a visitor it sends there is refused. `SpreadsMC.must-fail-keep.cfg` has a drain leave its server's spreads
serving. `SpreadsMC.must-fail-kept.cfg` has the failover make a spread's server the home and keep the spread.
`SpreadsMC.must-fail-again.cfg` has a router send on a request another router sent it.
`SpreadsMC.must-fail-uncertified.cfg` has a spread serve as soon as its app runs: names lead visitors to a server that
cannot answer them over HTTPS. `crates/application/src/spreads_served_tests.rs` holds the code to the two claims about
certificates. Two planes ran past nine
million states with no invariant broken before they were stopped; the check every run makes keeps one plane, whose
decision and its application are apart, so every other change lands between them.

## What `SpreadTable` claims

- `LeftOutOnlyWhenGone`: a table that leaves an app out of a server was right at some moment while it was built, so the
  server's agent never stops a copy the store has it run all along. `SpreadTableMC.must-fail-placements.cfg` reads where
  apps are placed first, as `table_for` did: a failover that lands before the spreads are read makes the spread's server
  the home, the table names that server as neither, and its agent stops the only copy left. The Rust rule pack's
  `spreads-read-after-placements` holds every reader of the two to this order.

## What `SpreadMoves` claims

- `NoneRefused`: no visitor one router sends on to another is refused there, taken for a call, or left at a server that no
  longer has the app. A router takes the channel only from the keys its table lists, and a visitor only from a server it
  names, and the two routers read their tables at different moments. `SpreadMovesMC.must-fail-switch.cfg` is the control
  plane as it was until 24 December 2026: the new home and the spread learn each other at the switch.
  `SpreadMovesMC.must-fail-forgets.cfg` has the old home forget the spread there, while the spread still sends to it.
  `SpreadMovesMC.must-fail-far.cfg` and `SpreadMovesMC.must-fail-farforgets.cfg` do the same with a server that forwards a
  custom domain to the app: the new home learns of it at the switch, or the old one forgets it there.
- `NoneTooEarly`: nobody sends a visitor to the new home before the switch. `SpreadMovesMC.must-fail-early.cfg` names it as
  running the app from the booking on.
- `SentOnTwiceAtMost`: a visitor goes to the old home and from there to the new one at the most, and never round.
- `EveryVisitorEnds`: each is answered, or lost with a server that failed.

It takes for given that no router is two steps of a move behind: one out of the control plane's reach from before the
booking until after the switch is still refused.

## What `CallsAcross` claims

"A" is the server the app leaves, "B" the one it moves to, "C" any other server of the team.

- `NoneRefused`: no call a network lets in is refused because of the move. One is given up only while the app is on its way
  (staged, or not started yet), so only when the switch or the start takes longer than the call waits; and one is refused
  whose caller's router had not read of the move by the time it switched, nor since: its table does not name B.
  `CallsAcrossMC.must-fail-today.cfg` is the router as it was before #1006: A refuses a call that crossed to it, while it
  lets go of the app and once it forwards it.
- `NoneLost`: the app is reached only on a server that runs it at that moment. `CallsAcrossMC.must-fail-early.cfg` has B
  send a call to the app before it has arrived.
- `AtMostOnce`: the app gets each call at most once. `CallsAcrossMC.must-fail-again.cfg` sends a call again when its answer
  was cut off, though the app has had it.
- `FromItsOwnRouter`: every router that takes a call has it from the router of the server the caller runs on, so nobody is
  believed about an app they do not run. `CallsAcrossMC.must-fail-passes.cfg` has A pass the call on to B.
- `OnlyWhereNamed`: a router sends a call only to a server its own table names for the app.
  `CallsAcrossMC.must-fail-unnamed.cfg` goes where the answer says, whatever the table names.
- `EveryCallEnds`: each is answered or refused, though the move or the app may stand still for ever.
  `CallsAcrossMC.must-fail-keeps.cfg` has A hold a call for as long as it forwards the app.

It takes for given that an app does not switch within the wait of one call after another move of it switched or was over
(such a call is told a second time that the app moved, and refused); that A forwards the app for longer than a call waits,
and until every router has read of the switch; that A runs the app again after a cancelled move before the next one stages it;
that A says the app moved only when it has neither read the call's body nor sent the call to the app; and that the call is
still whole then, as every call is but one with a body, sent before the caller's router had read of the move. Left out: a call
no network lets in, which each router refuses at once; a caller that itself moves or spreads (`SpreadCallers`); an app that
spreads; and a server that fails (`ServerFailover`).

## What `SpreadCallers` claims

- `NoneRefused`: no call is refused that comes from a server the store has run the app from the moment it was sent until it
  arrived. `SpreadCallersMC.must-fail-home.cfg` is the control plane as it was until 24 December 2026: only the home is
  believed, so every call from a spread is refused. `SpreadCallersMC.must-fail-serving.cfg` believes a spread only while it
  serves, though it runs the app before and after. `SpreadCallersMC.must-fail-switch.cfg` believes a move's new server from
  the switch on, which the router may read after it calls, and `SpreadCallersMC.must-fail-forgets.cfg` its old one until
  the switch, which the router may read first. `SpreadCallersMC.must-fail-placements.cfg` reads the placement before the
  spreads, and a failover between the two leaves the only copy out.
- `OnlyWhereItRuns`: a router whose table is up to date believes a server only of an app it runs, or that is moving to or
  from it: none once a spread is gone, or a move is over or cancelled. `SpreadCallersMC.must-fail-project.cfg` believes a
  spread's server about a preview of the project too, and `SpreadCallersMC.must-fail-team.cfg` any server about any app.
- `EveryCallEnds`: each is answered or refused.

It takes for given that no router is two steps behind: it has read of a spread before the app has been built and started
there, and of a move before its switch. A server that a failover starts the app on, with none of it there before, is left out.

## What `CallMoves` claims

- `NoneRefused`: no call made on the server the app leaves is refused, at any point of a move or after one that was
  cancelled, nor one made on the server it moves to that ended before the old one began to let go of the app.
  `CallMovesMC.must-fail-refuses.cfg` is the router as it was until 25 December 2026: a part in a move it did not serve
  was a refusal. `CallMovesMC.must-fail-home.cfg` sends a forwarded app's call to the server the table places it on: a
  table reads the placement before the move, the switch may fall between, and the call goes to the server it is on.
- `NoneLost`: no call is sent to the app on a server that has stopped it. `CallMovesMC.must-fail-uncounted.cfg` has the
  agent stop it though the router has matched a call to it (`RouterLoad::routed`).
- `CrossesOnce`: a call crosses between servers once. `CallMovesMC.must-fail-back.cfg` has the new server's router send on
  a call that came to it before the app did.
- `EveryCallEnds`: each is answered or refused. `CallMovesMC.must-fail-holds.cfg` holds a call made on the new server until
  the app has arrived, which a move that waits for its build never says when.

Left out: a call that crosses to the old server once it has begun to let go of the app, so a caller on a third server
(`CallsAcross`); and a server that fails. Taken for given: a held call's wait is longer than a switch takes.

## What `SignUp` claims

- `OneTeamMade`: however a person's requests interleave, sign-up makes one team for them, and one more once they are
  removed from it. Founding is one step of the store's (`AccountStore::found_team`), which finds them on a team or puts
  them on one; in Postgres a lock of that GitHub account's own is held across both. `SignUpMC.must-fail.cfg` gives each
  request a team with a new id and looks no further, and two requests at once make two teams.
- `RemovedStaysOut`: nobody is on a team they were removed from, however often they ask, unless a member adds them
  again. The team named for a login (`TeamId::own`) is founded once (`teams_founded`); after that a team of one's own has
  a new id. `SignUpMC.must-fail-rejoin.cfg` is the design it replaced: a founder removed by the people they had added
  was back on the team at their next request.
- `NeverTheLoginsLastOwners`: an account that takes a login GitHub freed is never on the team founded under it.
  `SignUpMC.must-fail-login.cfg`, the same design, puts it there.
- `OnlyWhereTheySaidYes`: they act for no team but one sign-up made for them and one they said yes to, however their
  requests interleave with being asked. `SignUpMC.must-fail-added.cfg` is the design it replaced: whoever a member adds is
  on the team at once, so what a stranger makes on their first day is the team's that added them.
- `OnlyTheirOwn`: sign-up only ever puts someone on the team made for them, never on another (the name's prefix,
  `team_gh_`, is one no other team has: a GitHub user called `default` does not join `team_default`).
- `EndUpOnATeam`: someone signed in who keeps using Weft, and answers a team that asks them while they are on none,
  ends up on a team, even after being removed from every team they were on. That is why sign-up happens on any request
  that finds them on none, not only at the GitHub callback: `SignUpMC.must-fail-atsignin.cfg` joins them up only as
  they sign in, and once removed they stay on no team for as long as their session lasts.

## What `Placement` claims

- `OneServerPerApp`: every build of an app is claimed by the same server, so one app runs on one server.
- `BuiltWherePlaced`: and that server is the one the app is placed on.
- `PlacementStays`: a placement, once made, is never changed by agents racing; moving an app is the
  autoscaler's drain.
- `PlacedInTeam` and `BuiltInTeam`: an app is placed on, and built by, only its own team's servers, so no
  other team's server holds its code and variables.
- `EveryBuildClaimed`: every waiting build is claimed, where every job ends (`PlacementMC`).
- `EveryAppBuilt`: every app has had a build claimed, also when one of its team's two servers stays at work for ever
  (`PlacementAtWorkMC`, which claims all of the above but `EveryBuildClaimed`: there the second build of an app on that
  server waits for it). To be placed is not enough: an app can be placed on a server at work and never be built.

With the placement recorded by a plain write, two agents that both read an app as unplaced each record
themselves and each claim a build: `OneServerPerApp` breaks. `PlacementMC.must-fail.cfg` keeps that version.
Weighing every team's servers (`must-fail-teamless`), the loads can point at another team's server, which never
asks about this team's builds, while the app's own servers each leave it to that one: it is never built, and
`EveryBuildClaimed` breaks. Weighing them and asking about every team's builds too (`must-fail-unfiltered`, a
control plane before decision 0041) has another team's server place the app on itself: `PlacedInTeam` breaks.

Two versions of `PlacementAtWorkMC` break `EveryAppBuilt` (decision 0247). When nobody asks who is at work
(`must-fail-busy`, the code before decision 0247), the loads point a new app at the server that never comes back, and the
free one leaves it to that. When the server that asks is given every waiting app it may take (`must-fail-all`), it builds
one for ever and the others are placed behind it.

How far they go: every server has room (the loads stand for memory), and a server whose builds are made elsewhere
(`BuildServers`) counts as one not at work. The loads may point at any server, and when that one is at work any other may
take the app, so a finer order of the servers not at work stays within the model. Placing an app and claiming its build
are one step: the claim that places an app must hand out that app's build and no other. `placing_tests.rs` and
`offers_tests.rs` in `crates/application` hold the code to this, the second with every order in which two servers may ask.

A server that lacks a build of an app placed on it builds it again (decision 0036). Its rebuild job is queued
only for the server the app is placed on, only that server may claim it, and it places nothing. So the model
needs no change: a rebuild is one more build, by the same server, of an app already placed there. A server an
app is moving to builds it again too, before the switch places it there (decision 0071): that is `Moves`'s stage,
which holds room on the target from the booking, places nothing, and runs nothing until the switch.

## What `Autoscaler` claims

- `NeverOverMax`: never more servers than the account's max, booting and draining ones included.
- `AppsOnLiveServers`: never destroys a server that still hosts an app.
- `AlwaysAnActiveServer`: scaling in never leaves the pool with nowhere to put an app.
- `DestroyOnlyEmptyDraining`: a scale-in and a scale-out never act on the same server at once; a server is
  destroyed only while draining and empty, so an undrain or a move that reached it first wins.
- `MovesLandWhereTaken`: no move, a relief's, a drain's or one that evens servers out, goes to a server that does not take
  its app's kind as it is booked, whoever changes the labels meanwhile. An app already there stays.
- `OnlyBuildsStay`, `NoDrainOfOnlyBuilds`: an app with its only build on the server it runs on is never moved, nor is a move
  booked for it, and the autoscaler never drains that server, whenever the app became one (decision 0071).
- `WaitingAppsArePlaced`: every app waiting for a server gets one, unless no active server takes its kind.
- `EvensOntoActive`, `EvensWithinRoom`, `EvensNeverTooFar`: a move that evens servers out (decision 0246) is never booked
  to a server that is not active, over a server's room, or where its target would be fuller than the server the app leaves.
- `EvensStop`: once the pool has settled, evening out comes to an end: from some point on no app changes server.
- `EvensOut`: and it gets there. An app whose moves are cancelled every time does not keep the others from moving.

The last two have a premise, which `SettledSpec` states: from some point on no app comes or goes, no relief is decided, and
no server is added, drained, put back or destroyed. Without it a drain and an undrain that repeat for ever would move apps for
ever, under any rule. Evening out itself goes on under it, and so may a person's changes of the labels.
`AutoscalerEvenMC` checks the two from every state such a pool can be in: any app on either server or on none, a move booked,
decisions made and not yet applied, apps resting. `AutoscalerMC` checks what never happens in the whole pool, where two
instances do all the rest at once. They are two models because the endings are too slow to check over the whole
pool; the rule and its steps are the same definitions in `Autoscaler.tla`. In `AutoscalerMC` no app rests, which only allows more
moves: what never happens there never happens with the 24 hours either. No app comes from a folder there: the two claims about
those are `AutoscalerKindsMC`'s, and `OnlyBuildsStay` is `AutoscalerEvenMC`'s too, since over the whole pool with two instances
they take three times as long and the decision they are about is one instance's.

How far the model goes: an app is of size one and a server has room for two or three, so one app is always at least 30 points.
Decision 0246 shows for any sizes that the moves end. Room is weighed for these moves alone. A move that evens out is
booked and later switched, and once booked it goes on, as any move does, also when its target begins to drain or its labels
change; the target is not destroyed meanwhile. That an app which rests 24 hours is not back before the others had
their turn is taken as given, as fairness: a turn that comes round again and again is taken in the end.

Without the apply-time re-check (`still_valid` in code, `Valid` in the model) every one of the first four safety
claims breaks: two instances scale out past the limit together, or a destroy decided while a server was empty
lands after it was put back to work. `AutoscalerMC.must-fail.cfg` keeps that version. The re-check must be a
compare-and-set in the store (one transaction that reads the pool, checks, and writes), not a read followed
by a separate write. For scaling out it is `CloudStore::reserve` (decision 0025), which people creating
servers by hand go through too; for draining, undraining, placing and destroying it is `ServerStore::stand`,
`place` and `retire`, which share one lock (decision 0025). A relief (decision 0093) is a move booked with
`MoveStore::book`, under the same lock, only onto a server that stands active and is labelled for the app; a change of
labels (`ServerStore::label`) takes that lock too. `Moves` models the move's own steps.
`AutoscalerMC.must-fail-relieve.cfg` re-checks everything but the relief, and its app lands on a server another
instance drained and destroyed after the relief was decided. `AutoscalerMC.must-fail-label.cfg` re-checks everything
but the relief's label, and its app lands on a server that a person said takes its kind no more.
`AutoscalerMC.must-fail-only.cfg` re-checks everything but whether an app has its only build on the server, and drains it
after a deploy from a folder. The code asks right before it books or drains (`BuildsKept`). A deploy that gets in after that
is the model's `Deploy` of an app whose move is booked: the target cannot get the build, and the move is cancelled.

For evening out, `AutoscalerMC.must-fail-even.cfg` moves an app whenever the other server is emptier: a server's only app
goes to the empty one and, a day later, back, for ever. `AutoscalerMC.must-fail-even-unchecked.cfg` books a decision without
looking again: two instances each move an app, and the emptiest server becomes the fullest. So the booking asks the rule again
under the pool's lock, in `MoveStore::book_even`. `AutoscalerMC.must-fail-even-again.cfg` does not let an app rest whose move was
cancelled: it comes first again at once, and no other ever moves.

Every model the PRD lists is written: lifecycle, alias swap, auth session, agent update and autoscaler, plus
the job lease the agent protocol needed, the background jobs apps queue, the cron firing the agents do, the placement agents race for, and
open sign-up. Each gets a row
here in the commit that adds it.

## What `HeldClaim` claims

- `NeverSleepsOnNews`: a held claim never waits while a change it has not read is in the store with nothing on its
  way to wake it. A write made after the claim's read always has an announcement owed or in flight to the control
  plane holding it. Three orders break it: `HeldClaimMC.must-fail-unordered.cfg` reads the store before recording
  the counter (a write between the two is announced to nobody waiting, which is also what an agent that read its
  routing table and then claimed would do, so the claim carries the table's ETag and the control plane compares it
  after subscribing); `HeldClaimMC.must-fail-local.cfg` tells only its own control plane (a claim held by another
  sleeps through the write); `HeldClaimMC.must-fail-early.cfg` announces before the write lands (the woken claim
  reads nothing new and waits again).
- `EveryChangeSeen`: every write reaches the agent, with no fairness given to the hold running out. The timeout is
  there for a lost connection or a notification Postgres dropped while it reconnected, and nothing relies on it. Nor
  is any given to a job ending: `HeldClaimMC.must-fail-busy.cfg` reads no routing table while a job runs, so a member
  removed during a long build could still open previews until it ended. An agent may claim again without reading its
  table after a hold that ran out, since the next claim's look compares it; `HeldClaimMC.must-fail-trusts-any.cfg` does so
  after any answer, and one told that its table changed is told so again and again and never reads it.

## What `AppsWhileBuilding` claims

- `ServedIsHere`: the table the router serves by names a revision whose build is on this server. Production rolled back
  to one that is not keeps the revision it had until a job has built the other again.
  `AppsWhileBuildingMC.must-fail-as-told.cfg` writes whatever the control plane routes, and visitors are answered
  nothing for as long as the job that runs and the build after it take.
- `ServedIsUp`: nor a revision whose processes never started, or were stopped for want of a table that names them. The
  house-keeping spares the revision being built, reading what is being built before it reads the table:
  `AppsWhileBuildingMC.must-fail-unspared.cfg` spares nothing; `AppsWhileBuildingMC.must-fail-table-first.cfg` reads
  the table first, and a job that reports, reads the new table and says it is done between the two leaves it an old
  table and nothing to spare; `AppsWhileBuildingMC.must-fail-early.cfg` says the job is done before the table is read
  again; `AppsWhileBuildingMC.must-fail-too-soon.cfg` serves a revision as soon as its build is on the disk, before its
  job has started it.
- `CrashedComesBack`: what serves is started again when it crashes, however long a build takes, with no fairness given
  to the job. `AppsWhileBuildingMC.must-fail-busy.cfg` keeps no house while a job runs, as the agent did before.
- `RoutedIsServed`: a revision whose build is here reaches the router once it is routed, whatever job runs.

## What `StartChecks` claims

- `NeverRefused`: no start is told that it can make no container because of a container of another's: another runtime's,
  or one that a killed start of its own left.
- `ClearedAway`: what a killed start left goes in the end, whatever it had come to: its bundle, what runc knows of it, its
  container and its cgroup.

`StartChecksMC.must-fail-fixed.cfg` has one name for every check, as it was until #876: runc refuses the second,
"container's cgroup is not empty". `StartChecksMC.must-fail-per-folder.cfg` has one for each runtime's folder, and a start
meets what its own killed one left running. `StartChecksMC.must-fail-unswept.cfg` clears nothing away.
`StartChecksMC.must-fail-by-list.cfg` clears away what runc lists, which has nothing of a container that is still being
made. `StartChecksMC.must-fail-state-first.cfg` clears away what runc knows before the bundles, and a `runc run` in between
the two still finds its bundle.

Taken from runc: it refuses a cgroup that holds a process, and one that cannot ready its root or write its state ends what
it made. Taken for given: `runc delete --force` looks for a state and removes its folder in one step. A state written
between the two would leave a check that ends by itself, and its empty cgroup, which no other start uses. Not modelled: a
server where no container can be made, whose check fails and says why.

## What `SshKey` claims

- `NeverLockedOut`: the key Weft holds for a server is one the server honours, unless Weft has just handed it to
  the owner to add by hand. A rotation adds its key and signs in with it before swapping it in, and removes the old
  key only after the swap; a revocation forgets the key before removing it.
- `OthersKept`: the owner's own line is never removed. Every change adds or removes one exact line.
- `Tidy`: once every rotation and revocation has ended, the server honours no key of Weft's but the one Weft holds.
  A key that left the store is removed by the one run that moved the store away from it, signing in with that key
  itself, which nothing else removes; a rotation that lost removes its own key.
- `Ends`: every rotation and revocation ends; a revocation that keeps losing to rotations stops after three reads.

`SshKeyMC.must-fail.cfg` tidies as a cleanup would, leaving only the new key among the lines marked as Weft's: a
rotation that won but is slow to tidy removes the key of a rotation that came after it, the one the store holds.
`SshKeyMC.must-fail-unverified.cfg` swaps without signing in with the new key: a server whose sshd reads another
file is left with a store key it does not honour. `SshKeyMC.must-fail-dropwithnew.cfg` removes the old key signing
in with the new one: a revocation or a later rotation can remove the new key first, and the old one stays.
`SshKeyMC.must-fail-noundo.cfg` leaves a losing rotation's key on the server. `SshKeyMC.must-fail-removefirst.cfg`
removes a revoked key from the server before forgetting it, so the store holds a key the server no longer honours.

Not modelled: a one-time password. An install with one adds the line of the key it read, so a person who revokes or
rotates in that moment can be left with a line on the server whose private half Weft no longer holds. A turn that gives
the key up (`SshKeyGivenUp`, below) cannot cause that: it gives nothing up while an install runs.

## What `SshKeyGivenUp` claims

Weft gives a key up by itself, in one step of the store, when it is due: the team has not said to keep it,
`install_keys.sealed` is past the key's mark, no install over SSH runs, and the newest one does not stand against it
(decision 0251). What must never happen is said in what the model remembers for itself (which installs' agents have
called, which installs were made before a revocation), not in the stamps the rule goes by.

- `InstallKeepsItsKey`: Weft itself never gives up a key an install over SSH has still to sign in with. A person's
  revocation or rotation may end an install, as before. `must-fail-while-running`, `must-fail-two-steps` (an install
  begins between the look and the forgetting), `must-fail-begin-blind` and `must-fail-overdue-early` break it.
- `KeptStays`: nor one the team said to keep, from the moment the install that said so begins. The choice stays when one
  held key replaces another, and ends when the key is revoked. `must-fail-keep-lost` breaks it.
- `NewKeyWaits`: nor one `rotate-key` made after a revocation, until the agent of an install made after that revocation
  has called with the server's own key. `must-fail-no-mark` breaks it, and so does `must-fail-mark-used`: an install made
  before the revocation, whose agent first calls after `rotate-key`, costs the server its new key.
- `ProvenFirst`: nor one while the newest install over SSH has failed, or has worked and its agent has not called with
  the server's own key, and no newer install's agent has either. `must-fail-after-failed` breaks it.
- `NeverLockedOut` and `OthersKept`, as in `SshKey`. `TidyBeside` is its `Tidy` beside the turns: a key given up is off
  the server too, unless Weft could not reach the server or the control plane stopped before it took the line off.
- `AllEnd`: every run ends. `DueGoes`: a key that goes on being due is forgotten. `OrdinaryGoes`: the rule shuts out no
  ordinary install. One made after the key was stored, the newest there is, which worked if it was over SSH and whose
  agent then calls with the server's own key, ends with no key held, unless the team said to keep it.
  `SshKeyGivenUpTwoMC.must-fail-never-overdue.cfg` breaks it: an install cut off counts as running for ever.
  `SshKeyGivenUpRotatedMC.must-fail-mark-moved.cfg` does too: replacing a held key moves its mark, so the install before
  it counts no more and the new key stays. Only a configuration without a revocation can show that.

There is no clock: an install that never said how it ended counts as failed at any moment after it can no longer sign in.
Not modelled: a one-time password (above); control planes whose clocks differ (decision 0251); and a call the old agent
sent before the server was installed again, which can count for the new agent once that one's install key is accepted
(`InstallKey` has it). "That revocation" is the one the rotation saw. In the moment between the stamp a rotation takes and
its storing the key, another rotation, an install made and another revocation can all fit: that install then counts as
later than the key. No configuration has more than one rotation, so none reaches it; TLC finds it with two rotations
and two revocations.

Nor is it claimed that the agent on the server can still call when the key goes: an older install over SSH whose script
runs last, after a newer install's agent has called, leaves one that is refused (decision 0251 says why the rule stays).

The code is held to it by the contract of `SshInstallStore` (`crates/testkit/src/ssh_installs.rs`), a case for each part of
the rule with its refusal, which Postgres and the fake both pass, and by two sessions on Postgres that begin an install and
give the key up at once, in either order (`crates/adapters/postgres/src/ssh_installs_tests.rs`), and by the order of
an install's own steps (`crates/application/src/server_install_written_tests.rs`): begun before its first sign-in, the one
with a one-time password included, and only while the key it read is held, and ended after its last. A turn's own steps,
and a rotation, a revocation or a removal between them, are in `crates/application/src/ssh_key_given_up_tests.rs`, and the
whole of it in `specs/features/ssh-keys.feature`.

## What `Moves` claims

- `OneLiveInstance`: the app never runs on two servers. The target starts it only once the placement has moved,
  and the placement moves only on the leaving agent's report that it stopped the app for this very move, while the
  move is still staged. A move cancelled before then leaves the app placed where it was, which runs it again.
- `NoneFailed`: no request is refused or lost, wherever a resolver sends it during the move: the leaving server
  serves it, holds it, or forwards it, and the target holds what reaches it before the app is up, as during a wake.
  Once the names point at the target the leaving server forwards until no resolver can still send a request its way.
  A held request is answered (`HeldAnswered`), by the app or with a retryable 503.
- `RoomKept`: no server holds more apps than it has room for. The booking counts against the target's room from
  the moment it is made, so nothing placed during the move takes the room it needs.
- `LiveWherePlaced`, `NothingOnGone`: the target runs the app only where it is placed, and nothing is placed on a
  destroyed server.
- `StepsInTable`: the move's phase changes only by the table `crates/domain/src/moves.rs` holds, and a new move
  starts booked.
- `MoveEnds`, `RunsAgain`: a move that is booked ends, done or cancelled, and after a cancellation the app runs
  where it is placed: the server it never left, or where the failover started it.
- `PhaseFollowsPlacement`: a move that has switched or started has the app placed on its target, and one booked or
  staged has it where it was; and `StepsInTable` holds that a move is done only with the app placed on its target.
- `Recovers`, `AppRecovers` (`MovesFailMC`): an app placed on a server that died runs again on one that did not,
  whatever phase its move was in. `NoneFailed` holds while no server has died: what reaches the one that died, or a
  router whose app the failover started elsewhere, may fail, and what a dead router held is lost with it.

A person may stop the drain at any point (`Undrain`): the server takes apps again, and every claim above still holds,
the move under way going on to its end, since its app may already be stopped on the server it leaves.

`MovesMC.must-fail-overlap.cfg` starts the app on the target as soon as its build is staged: two copies run.
`MovesMC.must-fail-unheld.cfg` stops it before the leaving router holds its requests, and one arriving then fails.
`MovesMC.must-fail-no-forward.cfg` forgets the app on the leaving router at the switch, while the names still point
there. `MovesMC.must-fail-early-end.cfg` stops forwarding once the target runs the app, before resolvers have
forgotten the old address. `MovesMC.must-fail-early-destroy.cfg` destroys the drained server as soon as it runs
nothing, while it still forwards. `MovesMC.must-fail-unbooked.cfg` books without holding room, and an app placed
meanwhile overfills the target. `MovesMC.must-fail-unfenced.cfg` switches on the agent's report whatever became of
the move: a cancelled move is switched, its target overfilled. `MovesMC.must-fail-anonymous.cfg` takes a report
that names no move: a report from a cancelled move switches the next one while the leaving server runs the app
again, and two copies run.

`MovesFailMC.must-fail-uncancelled.cfg` leaves a move that holds room as it is when a server it touches dies: the
failover refuses the app while its move is booked, and both ends dead, nothing ends it.
`MovesFailMC.must-fail-blocked.cfg` refuses an app whose move has switched, as `MoveStore::fail_over` first did
(decision 0177): the target dies after the leaving server's report is on its way, the switch places the app on it, and
the app stays on a dead server for good. `MovesFailMC.must-fail-unended.cfg` moves the app but leaves its move switched
or started: the move says the app is on a target it has left, and would end done, forwarding to a server that is gone.

## What `UnroutedMoves` claims

- `MoveEnds`: a move that is booked ends, whatever the agents never say, so neither server waits on it for good.
  `UnroutedMovesMC.must-fail-silent.cfg` puts no limit on how long the target may take to run the app.
- `DrainEmpties`: a drain empties its server, unless what is left there can run nowhere else.
  `UnroutedMovesMC.must-fail-unseen.cfg` leaves every step to the agents' reports: the drain stops at an app no routing
  table names.
- `DrainEnds`: a drain that cannot empty its server ends with the server taking apps again.
- `BooksWhatCanGo`: no move is booked for an app whose only build is on the server it would leave.
  `UnroutedMovesMC.must-fail-unasked.cfg` books by room alone. A test in
  `crates/application/src/only_builds_tests.rs` holds every booking to it.
- `CarriesOnlyTheUnrouted`: the loop takes no move to its end while a table names its app, though it looks at every move
  at once and takes each one's turn later. `UnroutedMovesMC.must-fail-again.cfg` acts on what the look remembered: an app
  put back since is taken from under the agents. Tests in `crates/application/src/unrouted_moves_tests.rs` hold the loop
  to it.
- `KeepsItsOnlyBuild`: an app whose only build is on the server it leaves stays there.
  `UnroutedMovesMC.must-fail-only.cfg` never looks, and `UnroutedMovesMC.must-fail-building.cfg` moves an app while its
  first build is under way.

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

## What `EdgeAsked` claims

- `NoneLeftBilled`: every address the provider made is in the end held by an edge, given back, or one the team was told
  of as its account was left, whatever went wrong. `EdgeAskedMC.must-fail-unrecorded.cfg` keeps nothing before it asks,
  and `EdgeAskedMC.must-fail-hasty.cfg` takes a lost answer for an address never made while the call may still make it.
- `HeldByItsEdge`: the address of an edge that is on is never given back. `EdgeAskedMC.must-fail-unlocked.cfg` looks while
  edge mode is being turned on, and `EdgeAskedMC.must-fail-blind.cfg` gives back what was asked for without reading
  whether an edge was recorded with it, as `EdgeAskedMC.must-fail-leaving.cfg` does when another account is connected in
  this one's place.

One address is asked for: a second attempt asks for one of its own, by another name. A provider that takes no address
back for ever, or whose token ran out, is not in the model: the team is told instead.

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

## What `TableLooks` claims

- `ListedNeverClosed`: nobody is turned away whom every table lists from the moment they came. Twelve looks turned such
  callers away: while another caller read the table that added them, the look made do with the one before. There is a
  config for each, `TableLooksMC.must-fail-once-<look>.cfg`, which is what the router did:
  - `header`: a connection an edge server passed on was closed (#1299).
  - `crossed`: a call another server's router brought was refused, as from a server that does not run the calling app.
  - `call`: a call from an app, or to an app, that the change adds was refused.
  - `host`: a TLS connection for a host the change begins to pass on was taken for one of this server's own.
  - `share`: a connection from a server the change adds was closed, as from a visitor who holds too many.
  - `forwarded`: the `X-Forwarded-For` of a forwarder the change adds was not believed.
  - `challenge`: an authority's challenge for a host the change begins to pass on was answered 404.
  - `person`: somebody the change adds to a project's access, or to its team, was refused.
  - `token`: a bypass token the change adds was refused.
  - `link`: a grant or a share link under a signing key the change adds was refused.
  - `session`: a session was not taken, as the table before names no sign-in.
  - `address`: an address the change lets in was refused by the project's firewall.

  So whoever the first look does not find is looked for again, waiting for that change, before they are turned away. The
  look for whom an `X-Forwarded-For` is believed from is one look that waits.
- `StrangersClosed`: nobody is let in whom neither the table the router had as they came nor any newer one lists.
  `TableLooksMC.must-fail-trusts.cfg` lets in whoever comes while a change is read. A change may also take the project
  away, with its policy and its firewall: `TableLooksMC.must-fail-gone.cfg` takes that for a project that keeps nobody
  out. So a project is judged only by a table that has it at the host.
- `RequestsNeverWait`: a request for a route the table has, with no `X-Forwarded-For`, waits for no change being read.
  `TableLooksMC.must-fail-waits.cfg` has the look itself wait, whoever asks.
- `WaitsOnlyForAChange`: nothing waits where the table has not changed.
- `Decided`: whatever comes is let in, closed or answered.

The router is held to it by tests in `bins/router/src`: in `edge_looks_tests.rs`
`answers_what_an_edge_server_passes_on_while_another_caller_reads_the_table_that_adds_it`,
`turns_a_stranger_away_without_a_wait_where_the_table_has_not_changed`,
`a_visitors_request_for_an_app_here_waits_for_no_change_being_read`,
`passes_on_a_connection_for_a_host_while_another_caller_reads_the_table_that_passes_it_on` and
`asks_the_server_a_change_another_caller_is_reading_passes_a_host_on_to_for_a_challenge`; both tests of
`calls_looks_tests.rs`; those of `serve_looks_tests.rs`, for a project's gate; in `serve_firewall_tests.rs`
`lets_in_an_address_that_a_change_another_caller_is_reading_lets_in` and
`an_address_neither_table_lets_in_is_refused_and_one_the_table_before_lets_in_waits_for_no_change`; `a_server_a_change_another_caller_is_reading_adds_is_never_closed` in `connections_tests.rs`; and
`believes_who_a_forwarder_a_change_another_is_reading_adds_says_its_visitor_is` and
`checks_under_every_key_a_changing_control_plane_names_and_its_one_key_otherwise` in `state_tests.rs`. Not modelled: a
table that cannot be read or parsed, which leaves the one before it standing; the signature a listed server's header must
carry (`signed_pass.rs`); and a host whose route the change takes away as it begins to pass the host on, which is
answered by the route until the change is read.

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
  `MovedCertificatesMC.must-fail-unlisted.cfg` is the control plane as it was until 24 December 2026: the new server's
  table listed the old one's key from the switch on, so an old server that read the switch first sent visitors on to a
  router that refused it. `the_server_an_app_moves_to_takes_what_the_old_one_sends_on_from_the_booking_until_the_move_is_over`
  (`bins/control-plane/src/http/moves_forwarded_tests.rs`) holds the table to it.
- `NeverPassedTwice`: no server is passed the same challenge by another twice, so none goes round. In
  `MovedCertificatesMC.must-fail-bounced.cfg` the new server passes one it cannot answer back to the old one.
- `MoveEnds`: a move ends, whatever the authority does, if its 24 hours pass while it waits.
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

## What `EdgeGivenBack` claims

- `NobodySentToAStranger`: once the address was given back, for the provider to hand to another customer, no name Weft
  publishes is at it and no resolver remembers one that was. `EdgeGivenBackMC.must-fail-timer.cfg` gives it back two TTLs
  after edge mode was turned off, whatever became of the names.
- `NobodyCutOff`: the last server that carried the address is not destroyed while a name, published or remembered, leads
  a visitor to it. `EdgeGivenBackMC.must-fail-atonce.cfg` destroys it as soon as no server holds the address.
- `GivenBackInTheEnd`, `LastGoesInTheEnd`: an address turned off is given back, and the last server destroyed, so
  neither is billed for ever. `EdgeGivenBackUnpublishedMC.must-fail-waits.cfg` waits for a names pass on a control plane
  that runs none.

The two TTLs run from the first names pass that finished having read the edge with no name belonging at its address:
turned off, or held by no server. It records that only of the edge as it read it, and every change of the edge forgets
it: `EdgeGivenBackMC.must-fail-unfenced.cfg` records it of the edge it finds as it ends, which a server took meanwhile
and which was then turned off, with the names at its address. One pass runs at a time here: that another control plane's
older pass is put right by the next is `Names.tla`'s, within the first of the two TTLs.

## What `SharedMoves` claims

- `LiveWherePlaced`: a server runs the revision only while production or the previews are placed on it, so the two
  placements apart never make more than one copy each: production's workers run on production's server, and a second
  copy runs only where the previews are placed on another.
- `ServedInOnePlace`: no visitor of an app is answered by the server it left once it is placed on the other, but one its
  router had matched before.
- `MovesEnd`: every move that is booked ends, whichever app leaves first and whether the other follows or stays.
- `RunsAgain`: an app that stays, or waits its turn to leave, is started again after a crash meanwhile.
- `HeldAnswered`: a visitor held for a move, or while the process starts again, is answered.

`SharedMovesMC.must-fail-keyed.cfg`, `-keyed-crash.cfg` and `-keyed-held.cfg` are the agent before 22 December 2026: any
route leaving kept the whole revision from running, and the move waited for the router to send that revision nothing,
which it does for as long as the other route is served there. `SharedMovesMC.must-fail-hasty.cfg` says the leaving app
stopped without the router's word: the control plane places it on the other server while this one's router, a table
behind, still answers its visitors here.

## What `PlanStanding` claims

- `NeverGoesBack`: the plan the control plane stores never goes back to a state older than one it already stored: a
  lapsed plan is never shown as on again by a late event, nor an active one as past due.
- `SaidOnce`: the activity log tells of no change twice, however often its event is delivered and whoever handles it.
- `CatchesUp`: once Stripe stops changing the subscription, the stored plan is what Stripe holds, and stays so.
- `AcceptedIsHandled`: every event Stripe had a 2xx for is handled in the end, as Stripe sends it no more.

An event is kept, and only then answered 2xx. It is a prompt only: a control plane takes it, reads the subscription from
Stripe as it is now under the team's billing lock, stores it, and only then notes the event as handled. A control plane
that stops, or that could not go on, leaves the event as it was kept. `PlanStandingMC.must-fail-payload.cfg` stores the state the event carried:
an older event delivered after a newer one overwrites it, lock or no lock. `PlanStandingMC.must-fail-unlocked.cfg`
reads from Stripe without the lock: a read made before a change is stored after the read made after it.
`PlanStandingMC.must-fail-early.cfg` answers 2xx as the delivery arrives: a control plane that stops before keeping the
event has told Stripe that it was delivered, and nobody ever handles it. `PlanStandingMC.must-fail-dropped.cfg` takes a
kept event out of the store as it begins: one that stops then loses it as well.

An event may also never arrive, so a control plane looks without one: when a person opens the plan or asks to pay for
one, when Stripe refuses the plan a quantity, and once the period stored is over. `PlanStandingMC.must-fail-lost.cfg`
waits for events alone: a plan that ended with its event lost stays on for good.

A referral's reward writes the same row (decision 0198): it reads the team's billing, has Stripe make the customer the
credit goes to, and stores the row with it, under the same lock. `PlanStandingMC.must-fail-award.cfg` does so without
it: a plan stored between the two is written over.

## What `ReferralReward` claims

- `OneCredit`: a referral never has two credits on customers that Stripe still has. A credit on a deleted customer went
  with it, and is made again on the one that takes its place.
- `MarkedIsCredited`: a referral marked as credited had its credit made.
- `CreditedInTheEnd`: the referral is marked as credited in the end, also when Stripe's event never arrives.

A try writes on the referral which customer the credit is for, unless one is written already, looks whether that
customer has the credit, sends it if not, and marks the referral. `ReferralRewardMC.must-fail-key.cfg` does not look:
Stripe forgets a key after a day, and a try after that credits again what an earlier one credited and did not mark.
`ReferralRewardMC.must-fail-now.cfg` credits the customer the referrer has now: once they have another one, the look is
at a customer without the credit. `ReferralRewardMC.must-fail-unwritten.cfg` credits another customer in place of a
deleted one and does not write which: after the referrer's customer changes once more, the next try credits a third.

Between a try's look and the landing of what it sent, only the key stops a second credit, so none may be forgotten in
that time (`Bounded`): each try has minutes, and what a stopped one sent is taken to land, or not, well within the day.
`ReferralRewardMC.must-fail-slow.cfg` lets a try take longer. `ReferralRewardMC.must-fail-lost.cfg` has no pass: an
event that never arrives leaves the referrer without the credit for good.

No lock is in the model, as none would help: a try that stops lets go of it while what it sent is still on its way.

`crates/application/src/referrals_once_tests.rs` holds the code to `key`, `now` and `unwritten`, and runs two tries at
once in every order of their steps.

## What `ReferralPass` claims

- `OnceADay`: no referral is taken twice within a day, whichever control planes run and however often they start again.
- `OnlyWaiting`: one that is credited is never taken.
- `PaidIsCredited`: whoever has paid is credited in the end, with no event of Stripe's.

When a referral was last taken is on its row, and taking and marking are one statement. Those never taken go first, the
oldest made first, then the one taken longest ago. `ReferralPassMC.must-fail-memory.cfg` keeps the place in memory, as the
code did: each start begins at the oldest, and where starts come sooner than the end of the round the newest is never
asked about. `ReferralPassMC.must-fail-split.cfg` marks in a second step: two control planes take the same referral.
`ReferralPassMC.must-fail-oldest.cfg` has the oldest made go first always: with more of them than a day has room for, they
are taken again before the newest was once.

What a control plane took and did not ask about before it stopped waits a day. Taken for given: a referral taken time and
again is some time asked about, as not every pass is cut short just before it.

`ReferralStore`'s contract (`crates/testkit/src/referral_store.rs`) holds Postgres and the fake to the order, the day and
two takes at once, and `one_that_starts_again_goes_on_with_those_not_yet_asked_about` holds the loop to `memory`.

## What `Checkout` claims

- `OneLivePlan`: a team never pays for two plans at once, however many people, tabs and control planes ask for a
  Checkout link, and whatever Stripe does meanwhile.

A request takes the team's billing lock, reads the session it kept from Stripe, and gives that link again (still open),
says the plan is on (paid, live), or makes a new session, keeps it in the team's row and only then gives its link; a
plan lapsed unpaid, which paying would bring back, is cancelled before a new session is made. A session made but never
kept was never given to anyone, so nobody can pay at it. `CheckoutMC.must-fail-unlocked.cfg` asks without the lock:
two requests both find no session, each makes one, and both are paid. `CheckoutMC.must-fail-trusting.cfg` decides by
the standing its own store holds: a session paid before its webhook was stored looks like no plan, a second session is
made, and it is paid too.

A promotion code goes on a session as it is made, so an ask that names one ends the session still open at Stripe before
it makes another; one paid meanwhile is not ended, and is the team's plan. `CheckoutMC.must-fail-promo.cfg` makes the
new session beside the open one: both links are paid at.

## What `StripeEndpoint` claims

- `OnlyWhatCrossed`: a write never leaves out an event that was on the endpoint when that control plane read it. Only one
  that somebody added between that read and that write can be lost.
- `AllThereInTheEnd`: once a person stops changing the list, every event that a running Weft needs is there, and stays.

Stripe takes the whole list and has no write that holds only if the list is unchanged. A control plane that finds an event
missing writes back what it read and what is missing, and looks again at a later check, with no lock (decision 0261).

`StripeEndpointMC.must-fail-replaces.cfg` writes only the events it needs: one that it read and does not need is gone.
`StripeEndpointMC.must-fail-once.cfg` checks only as each control plane starts: the older one writes back what it read
before the newer one wrote, and the event only the newer one needs stays gone. `StripeEndpointMC.must-fail-none.cfg` is
the design as it is, held to `NoneTakenAway`, that no event is ever taken away: a person adds one between a read and a
write, and it goes.

Taken as given: a control plane that keeps checking is not stopped or refused before every write. A write whose answer is
lost counts as made. Not modelled: an endpoint set to send every event (`*`), where none is missing, and one that is
disabled or deleted. The tests beside `crates/application/src/stripe_endpoint.rs` hold the check to it, with a stand-in
that changes the list between the read and the write.

## What `PreviewRemovalQueue` claims

- `RemovedIsNotBuilt`: no server begins to build a deployment that was removed.
- `RunsToItsEnd`: the deployment of a build that is under way waits for what its server reports.
- `EndsAsItIs`: a deployment that ends with nothing built is never said to have failed, and one that is ready stays ready.
- `KeptIsBuilt`: what production serves or can be rolled back to is built again where it is missing, removed or not.
- `RemovedEnds`, `GoneLeavesTheQueue`: what waits for a removed deployment leaves the queue, and the deployment does not
  stay building.

This is what `PreviewRemoval` leaves out of the queue. That a push and a changed variable do as `PreviewRemoval` says is held
by `builds_unbuilt_tests.rs` and `redeploys_tests.rs`.

`must-fail-trusting` does not look at the deployment again once its job is claimed. `must-fail-as-failed` ends the job as
failed: a control plane that stops there has the next one tell the team of a deploy that failed. `must-fail-alias-first`
reads what production keeps before what was removed, and drops a build that production was pointed at in between.

## What `PreviewRemovalServer` claims

- `TakesNothingInUse`: nothing is deleted of a build the server serves, in place of another too, of one a process runs
  from, nor of one a job makes, and none of these comes to use one whose deletion has begun.
- `CopiesOnlyWhole`: a command, a person's or a cron's, runs in a copy of a build that is whole and stays so until it has
  ended, or is refused.
- `TakesOnlyWhatIsGone`: nor of one the control plane did not say is gone.
- `GoneIsDeleted`: what is gone leaves the server whole once the server does not serve it in place of another any more,
  also when the agent stopped half way.

This is what `PreviewRemoval` leaves out of the server, whose deletion is two steps there (`ServerAsks`, `ServerDeletes`).

`must-fail-as-routed` deletes the build that stands in for one not built yet, under its visitors. `must-fail-trusting` does
not look again after the answer, and deletes what a job handed over before the removal makes. `must-fail-beside-a-table`
begins while a table fetched before the removal is not written down: the server then serves what it deletes.
`must-fail-beside-a-job` lets a job begin to make a build while the rest of it is deleted. `must-fail-whole-only` never
finds what an agent that stopped half way left. `must-fail-beside-a-command` lets a command begin as its build is deleted,
and `must-fail-half` on what an agent that stopped half way left: it runs in a copy of part of the build.

Taken as given: what is gone stays so (`GoneForGood`), so the question and its answer are one step; and that commands on a
build that is gone do not follow one another for ever with no moment between two.

## What `FreeGate` claims

- `OneFreeApp`: however deploys are asked for, built and deleted, one app at a time is live that went live with no plan
  on.
- `HeldForAnother`: a deploy is held back only while another app is live, never for its own, so the place comes back as
  soon as the app that held it is deleted.
- `StaysLive`: nothing live is taken down by a plan that lapsed or by another app going live; only its deletion does.
  A preview that is removed (decision 0258) is the same to it as a project that is deleted: its place comes back, and
  deployed again it is asked for anew.
- `Ends`: every deploy accepted comes to an end the team is told of; none waits for a card unseen.

A deploy is judged as it is asked for, again as a server takes it, and again as it ends built, in its team's turn, which
it holds until it is live. `FreeGateMC.must-fail.cfg` judges it only as it is asked for, by what is live then.
`FreeGateMC.must-fail-taken.cfg` does not judge it as it ends. `FreeGateMC.must-fail-unlocked.cfg` does, with no turn.

## What `FolderUpload` claims

- `OneDeploy`: one upload is one deploy, however many requests name it at once.
- `BuildFindsItsArchive`: the build of a deploy made from an upload finds its archive, unless the build never ended
  within a day, which the sweep then ends for it.
- `NothingLeaks`: once an upload's record is gone, so is its archive: nothing is left in the team's bucket (or the
  control plane) with nothing to find it by.

A deploy marks the record as deployed by one compare-and-set that also refuses an upload past its hour; the sweep
takes an upload only once it is stale (an hour, undeployed; a day, deployed), and removes its archive before its record,
so a removal that fails leaves the record for the next pass to find. `FolderUploadMC.must-fail.cfg` checks, then sets:
two requests both read the upload as not deployed, and both deploy it. `FolderUploadMC.must-fail-unfenced.cfg` deploys
an upload past its hour: the sweep has just taken its archive. `FolderUploadMC.must-fail-unordered.cfg` removes the
record first: a failed removal of the archive leaves it behind. `FolderUploadMC.must-fail-lingering.cfg` lets the URL
the archive is sent to work past the hour: the archive lands after the sweep removed it, and is left behind; so the
URL lasts 15 minutes, and the control plane refuses an upload sent to it later than that. Deleting the project leaves the
record to the sweep: in `FolderUploadMC.must-fail-forgetful.cfg` it goes with the project's other rows, and the archive,
sent already or by that URL after, stays for good.

## What `GoneProject` claims

- `NothingOfTheGone`: once a project's deletion has committed, no placement, move or spread is there for it, at any moment
  after, whichever request read the project before it went.
- `OnePlacement`: an app has one placement, as before.
- `PlacedUnlessGone`: a project that is not deleted is placed: nothing else is refused.
- `DeletionEnds`, `RequestsEnd`: neither waits for the other for good, a move that switches included, which changes the
  placement's row under the pool's lock.

A write holds the project's row, shared, until it commits; the deletion takes the row for itself first, so one is wholly
before the other. Finding no row, the write asks in a second statement whether the project was deleted.
`GoneProjectMC.must-fail.cfg` asks nothing: a claim places a project deleted since it read it, as the walk of `main` met.
`GoneProjectMC.must-fail-unheld.cfg` asks and holds nothing: a deletion that has not committed is not seen.
`GoneProjectMC.must-fail-one-statement.cfg` holds the row and asks in one statement: it waits for the deletion, and
answers from what there was before it.

Taken as given: a statement of Postgres sees what had committed when it began (read committed). Left out: which server and
its room, and the pass that clears what was left behind, which only hid this.

## What `DiskReports` claims

- `NeverBothWait`: of two reports of one server kept at once, neither waits for a row the other holds while the other
  waits for one of its own, which Postgres ends with "deadlock detected".
- `EveryReportIsKept`: both are kept in the end.
- `Whole`, `LastWrites`: what is left is what the report committed last says, not some rows of each.

`DiskReportsMC.must-fail-as-named.cfg` takes the rows in the order each report has them.
`DiskReportsMC.must-fail-only-gone.cfg` takes them in one order, but its first statement holds only those it takes back:
each report then holds a row the other goes on to write. So the first statement holds the rows the second writes too.

One thing `Whole` leaves out: a row that is new and of which the two reports say different things may stay though the last
took it back, until the next full report, five minutes later. Left out too: a third report at the same moment, a
project's deletion, and two servers, which share no row.

## What `DnsChallenges` claims

- `CheckedWhilePublished`: while the authority may check a router's value, DNS answers it.
- `NothingInvented`: nothing is published at the name that no router stored.
- `EveryLiveRouterDone`: a router that stays alive gets its value checked and takes it out again.
- `NothingLeftOver`: once every router is done, or dead with its lease run out, the name ends up answering nothing,
  and stays so.

A pass changes the published values one at a time, adding each it read as stored but not published and removing each
it read as published but no longer stored: a value is removed only once its router took it out of the store, which a
router does only after the authority answered. A stale pass can put a finished router's value back for a pass; the next
takes it down. `DnsChallengesMC.must-fail-exact.cfg` sets the name to exactly what a pass read as stored, as names are
set: a pass that read the store before a second router stored its value takes that value down while the authority
checks it. `DnsChallengesMC.must-fail-nowait.cfg` has the router ask the authority as soon as its value is stored,
before any control plane published it. Not modelled: that a dead router's lease outlasts a live one's check, which is
time (ten minutes against the 90 seconds an order waits for the authority).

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

## What `CallerPorts` claims

- `NeverTakenForAnother`: every call the router takes on a caller port is the call of the app the port was given to, so
  a private network's peer is never told one app called when another did.
- `GivenAPortRuns`: an app given a port runs in the end: the router reads the file, listens on its port for it and says
  so.

The agent starts an app's forwarder only once the router has written back that it listens on the app's port for that
app, and takes a port back only once the app's forwarder has stopped; a frozen app keeps its port. The router applies a
file it read a step earlier, so its listeners can lag the file: an app waiting for the router's word never sends while
the router still takes its port for the app that had it. `CallerPortsMC.must-fail-early.cfg` takes a port back while the
app's forwarder still runs: the next app given it has the router take the first app's calls for its own.
`CallerPortsMC.must-fail-eager.cfg` starts the forwarder without waiting: the router applies a file it read before the
port changed hands, and takes the new app's calls for the old one's. Checked as well, not kept as a configuration: three
apps and two ports (14,066 states), with the same answer.

## What `AppPorts` claims

- `OnlyWhereItListens`: the router is only told of a port the app itself listened on when the agent looked.
- `AnEndIsSeen`: an app that ended after it was put in the table is not left there: it serves again, or is shown as down.
- `ServesInTheEnd`: however often it ends or loses its port, the app serves in the end.

The agent connects to the port and then reads whose socket listens there, and the two are a step apart: what answered
may have let go of the port between them. It then asks again. `AppPortsMC.must-fail-trusting.cfg` is the agent as it was
until #303, which took that answer for the app's: visitors were sent to a port nothing listened on.
`AppPortsMC.must-fail-refused.cfg` is an agent that is not root as it was until #582: refused what an app that ended had
open, it could not tell whose socket it was, and took another program's for the app's.
`AppPortsMC.must-fail-leaves.cfg` is Weft's server host as it was until #733. It serves an app's default export, unless
the app started a server some way the host does not see, and it took whatever answered on the port for that one. When
that was another program's, which let go a moment later, nobody listened there any more. Now it looks again. The model
has it look for as long as something answers. The code looks for a second, and the agent, which asks every 50 ms, has
found the other program by then and picks another port.

Not modelled: an app that never listens (the start timeout ends it, and it is down), how many ports are tried before a
start fails, and a server whose tables cannot be read, or an app that runs and whose open files are not the agent's to
read, where the agent cannot tell whose socket it is and takes the answer for the app's.

## What `SecretKey` claims

- `EveryValueOpens`: in every phase of a rotation, every control plane opens every sealed value: none is ever sealed
  under a key some control plane does not hold.
- `EveryServerLetIn`: every control plane lets every server in, whichever key its key is signed under.
- `NoWriteLost`: sealing a value again never puts back what a person wrote over it meanwhile.
- `AllUnderTheNewKey`: once every control plane is switched, every value and every server's key comes to be under the
  new key.

A control plane is switched only once every control plane accepts the new key, and it alone seals values and hands
servers keys under it; the pass writes a value back by compare-and-set on the bytes it read; and the old key is dropped
only once the status says nothing is left under it. `SecretKeyMC.must-fail-eager.cfg` switches a control plane while
another still holds the old key alone: that one cannot open what the switched one sealed.
`SecretKeyMC.must-fail-blind.cfg` writes back whatever is there: a value a person wrote while the pass held it goes back
to what it was. `SecretKeyMC.must-fail-early.cfg` drops the old key once every control plane is switched, without asking
what is left: a value the pass has not reached opens nowhere. Not modelled: keys and grants signed for apps and routers,
which follow the same phases (a control plane checks under every key it holds and signs under its own), and the check a
control plane makes as it starts, which refuses to serve while any value is under a key it does not hold.

## What `InstallKey` claims

- `DeadOnceOwnUsed`: once the agent has called with the server's own key after an install, no install key from that
  install or before is accepted again: whoever reads the install afterwards holds a key that opens nothing.
- `NoLockoutWithoutThief`: the agent is never refused its install key unless someone else got in with a copy first, or
  the corner case below happened.
- `GetsIn`: unless someone else gets in with a copy, or the corner case happens, the agent ends up calling with its own
  key and its install key is sealed.

The store keeps two stamps per server: `used`, the newest install key it accepted, and `sealed`, the newest of those
the own key has been used since. An install key is accepted while it is newer than `sealed`, and is answered with the
own key; a call with the own key moves `sealed` up to `used`, never further. So an answer lost on its way leaves the
install key working until the agent has the own key and uses it, and a request the old agent sent before the server
was installed again seals only what was already in use. `InstallKeyMC.must-fail.cfg` spends an install key the moment
it is accepted: a lost answer leaves the agent with a key that no longer works. `InstallKeyMC.must-fail-now.cfg` seals
up to the newest install made: the old agent's request, served after the server was installed again, seals the new
install's key before its agent has used it. `InstallKeyMC.must-fail-never.cfg` lets the own key seal nothing: a key
read from the install later is still accepted. The corner case, which installing again undoes: the server is installed
again while its old agent's request with the own key is on its way, the new agent's install key is accepted, the old
request is served after it, and the answer to the new agent is lost. Not modelled: the signature on each key (a key
nobody signed is refused before the store is asked), and the server being retired, which refuses every key.

## What `CallKey` claims

- `NoThiefOnceIn`: once the agent has been admitted with its own pair bound, nobody without its private key is admitted
  until the server is installed again: not with a copy of any install key, nor with the server's own key, signed with
  another key or not signed at all.
- `NoLockoutWithoutThief`: the agent is never refused unless someone else got in first: not for a lost answer, a
  request from before an install served after it, or an install that keeps its pair or makes a new one.
- `GetsIn`: unless someone else gets in, the agent ends up calling with the server's own key, signed with its pair,
  which is the one bound, and every install key it was given is sealed.

The store keeps decision 0180's stamps and, beside them, the pair bound and the install it was bound for. An install
key binds the pair its call is signed with when its install is newer than the one bound and newer than any the own key
has been used since; the same install's key with the same pair is answered again, sealed or not; anything else is
refused. The own key is admitted with no pair bound, binding the pair it is signed with if it is signed, and with one
bound only signed with it; admitted, it seals as in decision 0180. The thief's tries are served as they are made: one
served later is the same as one made later, since nothing it holds is ever taken away. `CallKeyMC.must-fail-last.cfg`
binds whichever pair presents the install key last: the thief's copy, presented after the agent got in, takes the
server over. `CallKeyMC.must-fail-bearer.cfg` admits the own key unsigned once a pair is bound: a copy of the kept key
file opens the server. `CallKeyMC.must-fail-spent.cfg` refuses an install key once sealed even signed with its bound
pair, decision 0180's rule alone: installed again with the pair kept, the old agent's request seals the new install,
and a lost answer locks the new agent out. `CallKeyMC.must-fail-keep.cfg` never binds a new pair once one is bound:
installed again with a new pair, the agent is refused. Not modelled: the signature's text and its five minutes (a
request is signed or not, with one pair or another), and the server being retired, which refuses every key.

## What `DomainProof` claims

- `Kept`: once the owner's add answers that the domain is its, the domain is in the owner's project from then on: no
  late remove of the squatter's and no add of its takes it away.
- `OwnerGetsIt`: however the squatter adds and removes the domain, the owner's add ends with the domain its own.

The owner's add inserts a free domain; for one another team's project holds, it reads the holder and the proof, and
moves the domain from the project it read by a compare-and-set, reading again when the domain changed hands. A remove
takes the domain from the project that asks only. The squatter's DNS holds no proof for it, so its add takes the domain
only when it is free. `DomainProofMC.must-fail-byname.cfg` removes a domain from whichever project holds it: the
squatter's remove, asked while it held the domain and served after the owner's move, takes the domain from the owner.
`DomainProofMC.must-fail-blind.cfg` moves without comparing: the squatter's remove lands between the owner's read and
its move, nothing is moved, and the owner is told the domain is its. `DomainProofMC.must-fail-trusting.cfg` lets an add
move the domain with no proof read: the squatter takes it back. Not modelled: the proof's value (the owner's DNS holds
its proof, the squatter's holds none), a third team, and a DNS answer that fails, which moves nothing.

## What `DomainLooks` claims

- `OwnAddress`: no call is answered with a verdict made against another address than the one it read.
- `OneLook`: no two looks on the side are under way at one domain and address.
- `GoneStaysGone`: nothing a look found that began before the domain was removed is kept after.
- `NeverBack`: once a look begun since the last change was kept, no older look brings back what was.
- `ComesRight` and `KeepsLooking`: once nothing changes any more, what is answered is and stays what DNS says.

`DomainLooksMC.must-fail-unordered.cfg` keeps whichever look ends last: a slow one that began before DNS changed ends
after a newer one, and the project shows a domain that no longer leads to it. `DomainLooksMC.must-fail-remembers.cfg`
keeps a look begun before the domain was removed. `DomainLooksMC.must-fail-leaks.cfg` still counts a look that died as
under way, and nobody looks again. `DomainLooksMC.must-fail-anyaddress.cfg` answers with a verdict on where production
was. Checked with two looks under way and two changes; it held with three looks too, in a minute. A call that read the
domain before it was removed may leave a verdict after: it shows nowhere, and goes in a day. Not modelled: the half
second a call with no verdict waits, which changes nothing that is kept, and other domains, which share only the lock.

## What `DiskFloor` claims

- `NeverRunsAgain`: an app the floor stopped runs no process again while its revision is routed: not after the agent's
  turn, a freeze and a wake, a crash of a replica, or the agent restarting.
- `DeployRuns`: once a deploy routes a new revision, it runs (or is frozen, or the floor stopped it in its turn).

The floor writes the app down as stopped, in memory and in `filled-disk.json`, and stops its processes in one step,
under the lock the turn, a freeze and a wake take. The turn starts nothing written down and forgets what it wrote of a
revision no longer routed; a freeze of a stopped app does nothing and a wake of one fails.
`DiskFloorMC.must-fail-late.cfg` stops the processes, then writes the app down: a turn between the two starts it
again. `DiskFloorMC.must-fail-unlocked.cfg` has the turn read what is written down, then start a step later what it
read was not: the floor between the two is undone. `DiskFloorMC.must-fail-wakeful.cfg` freezes and wakes with no
notice of it: the router freezes it as idle and the next visit starts it. `DiskFloorMC.must-fail-forgetful.cfg` keeps
it in memory alone: the agent restarts, and its turn starts it again. Not modelled: how full the disk is or which app
writes most (the domain's `grew_most`, tested there), the builds the floor removes, and builds, one-off commands and
crons, which the floor refuses to start.

## What `AppKeys` claims

- `HeldAsRecorded`: every built copy of a revision holds the key its revision records, so a job delivered with that key
  is taken by whichever copy it reaches.
- `NoneAhead`: no revision records a generation the project has not reached.
- `ProductionTakesTheNewKey`: after each rotation, production comes to serve an app holding a key at least that new,
  one the control plane takes, unless a person rolled back or passed over a build.
- `ProductionsKeyIsItsOwn`: no copy of what production serves holds the key every preview holds.
- `PromotedGoesLive`: a promoted preview comes to be served, as production's build of it, unless a person chose something
  else since or a newer one went live.
- `ALaterChoiceHolds`: such a build never takes production from what a person chose after asking for it.
- `AnsweredIsServed`: once nothing is left to build, production serves the build the last promote answered with, or
  something newer that went live or that a person chose since.

A claim reads the project's generation, then records it for the revision unless the revision records one already, and
the copy it builds holds the recorded one: two claims of one revision on either side of a rotation agree.
`AppKeysMC.must-fail-overwrite.cfg` records what each claim read over what was recorded, and the copy holds what it
read: revision 1, built before the rotation, is rebuilt on the second server after it and holds the new key while its
first copy holds the old. `AppKeysMC.must-fail-noredeploy.cfg` rotates without deploying production again: nothing
newer goes live, and production's app keeps the key the control plane refuses. `AppKeysPromotedMC.must-fail-alias.cfg`
points production at the preview itself, whose copies hold the previews' key (before decision 0248).
`AppKeysPromotedMC.must-fail-late.cfg` promotes one of production's own without passing over the build still being made
of a preview: it goes live over what the person chose.
`AppKeysPushedMC.must-fail-reuse.cfg` answers a promote asked again with the build under way, also when production was
deployed after it: that build ends passed over, and the preview is never served. Not modelled: the check itself (a key is taken while its
generation is the project's, which the control plane reads afresh on each call), builds that fail, and an app that served a preview itself before decision 0248, until it is
promoted again (`weft app-key show` says so, as it does of a rollback to a revision from before a rotation).

## What `ShareLinks` claims

- `RevokedRefused`: once a router has read a routing table built after a link was revoked, it never lets the link in
  again, whatever either clock reads.
- `RevocationArrives`: a revocation reaches the router.

The control plane lists a revoked link in each table it builds until its own clock reads a day after the link runs out;
a router lets a link in while its own clock reads under the link's end and the table it holds does not list it. The
model holds while the time a revoked link stays listed (`Keep`) is at least the most the clocks differ (`Skew`): with
`Keep` 1 and `Skew` 2 it breaks. `ShareLinksMC.must-fail-prompt.cfg` drops a revoked link from the table once the
control plane's clock passes its end: a router whose clock is behind reads the next table, finds the link no longer
listed and still good by its own clock, and lets it in. `ShareLinksMC.must-fail-stateless.cfg` keeps no list, as share
links were before: a revoked link opens the preview until it runs out. Not modelled: more than one link or router
(each link and router is judged alone, by its id and its own table), and the signature, which the router checks
before it asks the domain whether the link is revoked.

## What `ServiceOps` claims

- `NoneReadsHalf`: no backup reads the database while it is part what it was and part what is being restored, so none is
  kept as good that holds half of each.
- `OneAtATime`: a service's server runs one backup or restore on it at a time.
- `RunningIsWhole`: a service said to run, or to be backed up, holds a whole database.
- `PendingIsInHand`: a backup's record is pending only while its work is in hand, so none stays so for good.
- `StepsInTable`: the control plane takes no step but `Transitions`', which equals `crates/domain/src/marketplace/status.rs`'s.
- `WorkEnds`: every backup and restore is over at some point, whatever becomes of its server.

`ServiceOpsMC.must-fail-unruled.cfg` is what the foundation shipped (a status written over whichever was there): a second
backup takes the place of the first, whose record stays pending for good. In `ServiceOpsMC.must-fail-unnamed.cfg` a
server says "it is done" and not what is, and a word on work that is over ends the work in hand.
`ServiceOpsMC.must-fail-endless.cfg` waits for the server's word alone: it dies, and the service is `backing_up` for good.
`ServiceOpsMC.must-fail-outlives.cfg` has the server go on past the end it was told, and the next restore writes beside the
last: the server's side of the bargain, which the runtime that is to run these must keep. Not modelled: what the server
reads of its bucket, whose dumps it checks against the digest the record holds, and deleting the service, which ends all
of it.

## What `FactoryClaims` claims

- `OneMine`: of all agents told `mine`, at most one holds a claim that has not run out. A claim runs out after an hour, or
  when the label is put on again.
- `MistakenHasNone`: an agent that was told another account than the one GitHub knows it as is never told `mine`. It
  would not see that claim, so it would never run out.
- `MineInState`: nobody is told `mine` of an item that had left the state by then.
- `OneState`: an item never has two state labels, so of two that move it from one label only one adds its own.
- `ReasonIsActedOn`: a mover that writes down why the fixer gets it has the item to move, so no reason is of a move that
  another made.
- `ClaimedAgain`: the item of a claimer that is gone is claimed again, while it stays in its state and somebody asks
  who was told the right account.

`FactoryClaimsMC.must-fail-deaf.cfg` takes "there already" for a yes, and two get the item.
`FactoryClaimsMC.must-fail-any.cfg` removes whatever claim is there: two read the same stale one, the first removes it and
claims, and the second removes that new claim and claims too. `FactoryClaimsMC.must-fail-once.cfg` does not read the item
again: it was moved on in between, and its next agent finds it held. `FactoryClaimsMC.must-fail-forever.cfg` lets no claim
run out. `FactoryClaimsAccountMC.must-fail-trusting.cfg` does not look whose reaction GitHub says it made.
`FactoryClaimsMovesMC.must-fail-answer.cfg` has no lock and goes by GitHub's answer: two are told that they took the old
label off, and both add theirs. `FactoryClaimsMovesMC.must-fail-any.cfg` removes whatever lock is there, and
`FactoryClaimsMovesMC.must-fail-unread.cfg` does not read the item again once it has the lock.
`FactoryClaimsMovesMC.must-fail-unread-reason.cfg` is that one too: it writes down why for a move that is another's.
`FactoryClaimsMovesMC.must-fail-again.cfg` ends a lock when the label is put on again, as a claim: its mover is still at
work. `FactoryClaimsMovesMC.must-fail-first.cfg` adds the new label before the old one is off.

Taken from GitHub and tried on it on 23 December 2026, not shown: it answers "created" to one of several reactions at once
(eight at once, eight times). It does not answer "not found" to all but one that take a label off: up to six of six were
told yes, which is why a move has a lock. Taken as given: a mover's calls with the lock end within ten minutes. Not
promised: a mover that is gone after it took the old label off leaves the item with no state label, which its answer names
if it can still give one.

## What `FactoryRestarts` claims

- `StartedInTheEnd`: whatever starts slip and wherever the script is stopped, an agent has the pull request in the end.
- `OneAtWork`: never two agents that claim are at work on the commit, also when a late one claims while the label is being
  put on again.
- `OncePerLostStart`: a label is only taken off to be put on again when it was on for 45 minutes, so the script and the
  coordinator never both do it for one lost start.
- `NotPutBack`: what an agent took off stays off.

`FactoryRestartsMC.must-fail-never.cfg` has no scheduled run, and nobody makes up for the second lost start.
`FactoryRestartsMC.must-fail-forgets.cfg` leaves a label off that a stopped run took off.
`FactoryRestartsMC.must-fail-alone.cfg` looks for no lock but its own account's, and script and coordinator both go on.
`FactoryRestartsMC.must-fail-unread.cfg` does not read label and claim again once it has the lock.
`FactoryRestartsMC.must-fail-blind.cfg` claims without a look at the locks, and
`FactoryRestartsMC.must-fail-late.cfg` without a look at when the label was put on: either way the label is put on again after
the claim was made, which ends it, and the next agent claims too. `FactoryRestartsMC.must-fail-keeps.cfg` leaves the claim
of an agent that GitHub did not answer, which the script takes for one at work. `FactoryRestartsMC.must-fail-any.cfg` puts
back a label whoever took it off.

Taken as given: GitHub runs the script again in the end, one run at a time, and ends a run after five minutes; the
coordinator asks for the label within ten minutes of its look, and its calls with the lock end within ten more; not every
start slips. Not modelled: an agent that claimed and then ended without moving the item or taking its claim back, and one
still at work after the hour a claim lasts, both the coordinator's to see; the reviewer beside QA, which claims nothing;
and a label put on or taken off by hand, without the lock.

## What `FactoryMerge` claims

- `OnlyWhatItLookedAt`: `main` gets no commit but the one the merger looked at and found allowed.
- `OnlyWhatPassedJoined`: what goes in passed, by CI or by the check, joined with the `main` that the merger's last look
  saw. `main` can still move between that look and the merge.
- `NeverPastAStop`: nor does it get one while a `stop-all`, or a label that gives the pull request to another agent, was
  there at the last question the merger asked before the merge. One that came while it waited for CI, or while the check
  ran, counts.
- `Merged`: a pull request that may merge, and whose join with `main` passes, is merged once both stop changing, while no
  `stop-all` is open.

`FactoryMergeMC.must-fail.cfg` merges the pull request without naming a commit, and a push after the look goes in unseen.
`FactoryMergeMC.must-fail-once.cfg` does not look again after GitHub refused, and the newer commit stays though it passed.
`FactoryMergeMC.must-fail-stale.cfg` merges as soon as the CI it waited for passed, and goes past a `stop-all` opened since.
`FactoryMergeMC.must-fail-blind.cfg` never asks whether `main` moved, and merges what nothing passed joined with it.
`FactoryMergeMC.must-fail-hasty.cfg` merges right after the check, and goes past a `stop-all` opened while it ran.

`tools/factory/merge_joined_test.py` holds the script to the last two, and `merge_test.py` to the others.

Taken from GitHub: it refuses a merge that names another commit than the newest. Not modelled: a label or a comment that
arrives after the look, which GitHub does not hold a merge to, and a force-push away and back within one look, which only
somebody who may write to the branch can make.

## What `BuildTime` claims

- `OnlyAFailureFails`: the merger takes a commit's builds for failed only when one of them failed, or while the run that
  replaces a cancelled one is still to show.
- `NoBuildForNothing`: only a push and the sign-off's label start builds.
- `NothingHidden`: no run that built nothing is read in place of one that did.
- `Answered`: in the end the newest build is of the newest commit with the labels it has, and has ended.

`BuildTimeMC.must-fail.cfg` is the workflow and the script as they were: every label cancels a run, which counts as failed.
`BuildTimeMC.must-fail-counts.cfg` keeps the labels apart, but a run that the sign-off's label cancelled counts for good.
`BuildTimeMC.must-fail-skip.cfg` leaves the job out by an `if`, in the group of the run that is going, which ends for
nothing. `BuildTimeMC.must-fail-hides.cfg` gives the left out run the builds' name, and it hides one that failed.

Taken from GitHub: it starts the runs of one pull request in the order of its events. Not modelled: a run somebody
cancels by hand, which counts as failed until it is run again.

## What `WarmDependencies` claims

- `OnlyWholeUnpacked`: a session never unpacks an archive that is not whole, or that its own whole bundle does not attest.
- `NeverWithoutBundle`: an archive that a run sent is never there without its whole bundle, wherever a run was cut off. So
  whoever finds one can check it. Only archives from before there were bundles have none.
- `NeverReplaced`: a whole archive with its bundle is never replaced by another under the same name. One goes only as old,
  removed by a run that put up an archive with another name. Only one without its bundle is replaced.
- `SendsUndisturbed`: no run removes a file that another is still sending.
- `KeepsItsOwn`: no run removes the files it has just put up.
- `NoBundleLeft`: a run that is done with tidying leaves no bundle without an archive.
- `NewestIsThere`: once `main` rests and its last run is not cut off, a whole archive for `main`'s newest state is there
  with its bundle, and both stay, also when an earlier run was cut off while sending. `NewestAtRest` says the same of
  every state in which no run is going.
- `SessionGoesOn`: a session unpacks an archive or builds without one. It never waits for a run.

`WarmDependenciesEndsMC` checks `NewestIsThere` and `SessionGoesOn`, with fewer pushes, because that takes TLC five times as
long for the same states. `WarmDependenciesMC` checks the others.

`WarmDependenciesMC.must-fail-together.cfg` lets runs put up at the same time: one takes the file another is still sending
for a broken-off one, and removes it. `WarmDependenciesMC.must-fail-halves.cfg` takes broken-off files for files that are
there, and the whole ones are never made. `WarmDependenciesMC.must-fail-unchecked.cfg` has the session unpack what it got
without looking. In `WarmDependenciesMC.must-fail-asks-early.cfg` a run asks before its turn: an older push's run that was
slower to ask takes the newest one's place, or the archive a run found is removed as old by the run before it.
`WarmDependenciesMC.must-fail-archive-first.cfg` sends the archive before its bundle, and
`WarmDependenciesMC.must-fail-bundle-goes-first.cfg` removes the bundle before its archive: cut off between the two, a whole
archive stays that nobody can check. `WarmDependenciesMC.must-fail-bundle-left.cfg` does not clear away the bundle that a
cut-off run left, and GitHub refuses every later one with that name. `tools/lib/warm-publish_test.sh` has a case for each of
these last three.

Taken as given, though GitHub does not promise it: runs begin to wait in the order of their pushes. Taken from GitHub: of
the runs that wait in a `concurrency` group only the newest stays, and a release refuses a name it has. Not modelled: an
old run started again by hand, and what is inside a file. A bundle attests one whole archive, so the two being whole and of
one run stands for the check.

## What `WarmCheckout` claims

- `NeverHalf`: `target` never holds only a part of the dependencies.
- `OnlyCheckedUnpacked`: the archive never changes between its check and the end of its unpacking.
- `NotTwice`: no run downloads or unpacks what another has put in place.
- `LeftAlone`: a `target` with something in it is never changed, whether a run or a build made it.
- `NothingBeside`, `ClearedAway`: a run that goes through leaves nothing beside `target`, nor what a stopped one left there.
- `AllEnd`: every run ends, and so does all it started.

`WarmCheckoutMC.must-fail-no-lock.cfg` has no lock, and one run renames what another still unpacks. In
`WarmCheckoutMC.must-fail-own-lock.cfg` what a run starts does not hold its lock, and its `mv` does the same after the run
was stopped. `WarmCheckoutMC.must-fail-in-place.cfg` unpacks as `target` itself. `WarmCheckoutMC.must-fail-asks-first.cfg`
looks for a `target` before the lock and not after, and downloads what another run has just put there;
`WarmCheckoutMC.must-fail-left-beside.cfg` is the same version, which leaves what a stopped run left. In
`WarmCheckoutMC.must-fail-heeds.cfg` a signal comes during the rename: the run clears away one half while `mv` renames the
other. These last three were so in `warm.sh` itself, and `tools/lib/warm_test.sh` has a case for each.

Not modelled: whoever removes `target`, and a run whose `rm` fails. The release is in `WarmDependencies`.

## What `LiveLook` claims

- `RedMeansBroken`: a look is red only over pages that are not as their own commit says.
- `BrokenIsTold`: broken pages that stay live turn a run on `main` red in the end: their look, or CI or the deploy of a
  commit after them, which is fixed first and whose own deploy is looked at.

`LiveLookMC.must-fail.cfg` looks with the newest `main`, as run 51214482691 did over a site that was fine.
`LiveLookMC.must-fail-always.cfg` also looks after a Deploy run that let its build go. `LiveLookMC.must-fail-fails.cfg`
counts a look under which a newer deploy switched the site, and `LiveLookMC.must-fail-succeeded.cfg` one that saw the pages
of a deploy that failed and was put back. In `LiveLookMC.must-fail-cancels.cfg` each look ends the one that runs, as the
workflow's concurrency group did: an older deploy's look that starts late ends the one at what is live, then leaves its own
answer to it.

Taken from GitHub: Deploy runs go one at a time, and a run's number grows with its start. Taken as given: an older commit
never goes out after a newer one (`not-older.sh`). Not modelled: a person who runs a workflow again.

## What `ReleaseRuns` claims

- `OneAtATime`: two runs never make one version at once.
- `BuildsNothingThatIsOut`: a run whose version is out refuses before it builds, unless it is a run's failed jobs run again.
- `NoneIsEnded`: no run ends one that is going.
- `WaitsForItsOwnVersion`: a run waits only for one of its own version, and no rehearsal waits or is waited for.
- `Ends`: a run that waits goes on, or a newer one takes its place.
- `OutUnlessAllFailed`: a version somebody released is out in the end, unless each run for it failed or was replaced by one
  that failed. So a run that waited for one that failed goes on and may publish.

`ReleaseRunsMC.must-fail.cfg` has no group, as `release.yml` had none. In `ReleaseRunsMC.must-fail-cancels.cfg` a second run
ends the first. `ReleaseRunsMC.must-fail-wide.cfg` has one group for every version, and
`ReleaseRunsMC.must-fail-rehearsals.cfg` puts a version's rehearsals in its group. `cargo xtask check` refuses each of the
four in `release.yml`.

Taken from GitHub: what it does with a concurrency group, and that `gh release create` refuses a version that is out. That
is all that stops the failed jobs of an older run, run again after another run published: they build, and publish nothing.

## What `ReleaseSection` claims

- `NothingLost`: a branch somebody else made under that name is never pushed over.
- `OnlyTheSection`: no pull request is opened from a branch that changes anything but the section.
- `StartedOnce`: `needs-qa` never goes on after an agent moved the pull request on.
- `HandedOver`: in the end the factory has the pull request, whichever calls were gone midway, unless the branch is
  somebody's own.

`ReleaseSectionMC.must-fail-forces.cfg` forces its push. `ReleaseSectionMC.must-fail-trusting.cfg` does not look at what the
branch changes. `ReleaseSectionMC.must-fail-again.cfg` does not read which labels the pull request had.

Taken from GitHub: it opens no second pull request from one branch while one is open. Taken for given: a call puts its label
on within the minutes an agent needs to move a pull request on. Not modelled: somebody who pushes to the branch after it was
looked at, and a pull request closed while a call is under way.

## What `ReleaseServers` claims

- `OneOfTwoIsToBeClosed`: of two open pull requests that change the same lines, an answer or a text named one as to be
  closed once both callers have their answer.
- `OneStays`: the one to keep is never named: the newest way back, and without one the first that goes forward. So the
  answers never close them all.

`ReleaseServersMC.must-fail-once.cfg` looks only before it opens: two calls at once open two, and nothing names either.
`ReleaseServersMC.must-fail-others.cfg` has each call close what is not its own: a way back is closed too.

Taken from GitHub: a list of the open pull requests has every one that was opened before it was asked for, and a later pull
request has a higher number. Several calls for one branch are `ReleaseSection`'s. Not modelled: one that is merged or closed
meanwhile. The merger does not read the answers: whoever called closes what they name.

## What `ReleaseFinish` claims

- `DoneIsTold`: a call that ends with "all are there" is right: every issue has the comment.
- `StaysTold`: an issue that got the comment keeps one. Two calls never delete both.
- `OnlyAtOnce`: a call writes on no issue that had the comment when it looked again. So calls one after another, also after
  one that broke off, write none twice. A second one takes two calls within the round trip between the look and the writing.
- `OneAtMost`: a call writes a second comment on one issue at most, and stops there.
- `NoneSpare`: a second comment stays only when its call was gone before it could delete it.
- `AllTold`: in the end every issue has the comment, whichever calls were gone midway, if somebody calls again.

`ReleaseFinishMC.must-fail-blind.cfg` does not look again before it writes, and `ReleaseFinishMC.must-fail-trusting.cfg` not
after it wrote: two calls that keep step, a second for each issue, then write two on every one.
`ReleaseFinishMC.must-fail-any.cfg` deletes its own when there is another, whichever was first.
`ReleaseFinishMC.must-fail-stays.cfg` goes on after it deleted its own.

Taken from GitHub: a list of an issue's comments has every one that was written before it was asked for, and a later comment
has a higher number. Not modelled: somebody who deletes a comment or opens an issue again meanwhile, and a deletion GitHub
refuses: the call then names the comment to delete.

## What `ReleaseBranch` claims

- `LeftAlone`: a branch that is there is never changed by a call, whoever made it and whenever.
- `WhatItNamed`: the branch a call answered 0 with has a section, and is still the one it named.
- `Opened`: in the end every call has named the one section, whichever calls were gone midway, unless somebody's own
  branch has none.

`ReleaseBranchMC.must-fail-follows.cfg` pushes as git does by itself: a branch somebody opened at the commit to release, a
moment after the call looked, moves under them. So the script's push may only make the branch (`--force-with-lease` that
names no commit). `ReleaseBranchMC.must-fail-forces.cfg` forces its push. `ReleaseBranchMC.must-fail-trusting.cfg` answers
with any branch of that name.

Tried with git 2.43: that push is refused when the branch is there, also at the pushed commit's own parent. Not modelled:
what is pushed to the branch once it has its section, as the recordings of a walk.

## What `MainDeploys` claims

It has the queues as they are since decision 0264, which `xtask/src/workflows_queues.rs` holds the workflows to: CI on
`main` lets the run that is going end and keeps the newest push waiting, every commit's build is a queue of its own, and a
Deploy run with nothing to deploy takes no place in the deploys' queue.

- `RunsWhatPassed`: weft.sh runs only a commit that CI passed and that was built.
- `NeverBack`: weft.sh never goes back to an older commit, also when a person runs an older commit's CI again.
- `StartedCiEnds`: on `main`, no push ends a CI run that has started.
- `PassedGoesLive`: once CI passed on a commit, that one or a newer one goes live, also while pushes go on for ever and
  when newer commits fail CI.
- `NewestIsLive`: when pushes stop, the newest commit CI passed is live, and stays.

`MainDeploysMC.must-fail-cancels.cfg`, `MainDeploysMC.must-fail-builds.cfg` and `MainDeploysMC.must-fail-queue.cfg` are the
three workflows as they were before it: a push cancels the CI run that is going; it cancels the build of a
commit CI passed; and the Deploy run of a CI run that failed takes the place of a deploy that waits, then deploys nothing.
`MainDeploysAgainMC.must-fail-older.cfg` deploys without a look at what is live.

`MainDeploysMC.must-fail-supersede.cfg` lets a Deploy run end the one that is going. When pushes that CI passes come faster
than a build ends, nothing ever goes live, and only pushes that never stop show it: a commit that a newer one CI passed
stands in for is forgotten, so three commits at once are enough for any number of pushes.

Two things the last two claims do not promise. A build that fails of itself, though CI passed: its Deploy run is red, a
deploy whose place it took while that one waited is gone too, and both go live with the next commit that does. And a person
who runs an older commit's CI again: that run or its deploy may take the place of a newer one that waits, so
`MainDeploysAgainMC` holds only what must never happen.

Taken from GitHub: a CI run that ends starts a Deploy run in seconds, in the order CI runs end, also one that was cancelled
before it began. Taken as given: every run ends, and a deploy that has its build goes live. Not modelled: a push of nothing
but documents that neither CI nor the build runs for, a deploy or a build started by hand, and what `install.sh` does on the
server, with its rollback.

## What `MacRuns` claims

- `NewestIsAnswered`: once the pushes stop, a Mac ended a run of the newest one, or an issue says that no Mac came.
- `StartedRunEnds` and `RunsEnd`: no push ends a run that is going, so runs end also while pushes never stop.
- `NeverOlder`: what is asked for never checks older code than the run whose place it takes.
- `CountHolds` and `ToldOnlyThen`: no count goes over six, and the issue is written only after six runs in a row that no
  Mac took.
- `RedIsTold`: every run that a Mac took and that failed is told.

`MacRunsMC.must-fail-old.cfg` asks for its own commit again, as GitHub's "run again" does, and takes the place of a push that
came after the look. `MacRunsMC.must-fail-forgets.cfg` starts each run at 1: no Mac ever comes, and nobody hears of it. In
`MacRunsMC.must-fail-cancels.cfg` pushes come faster than a run ends, and each ends the one before it.

`MacRunsBlindMC` asks without looking for a newer run, and every claim holds: a push just after the look brings the same. The
look saves no Mac either, since one run waits with or without it. It is there for the push that came while the run was going:
that keeps its own six tries, and no issue says that no Mac came while its run waits. A push just after the look may have
as few as one try left.

Not promised: while pushes never stop and no Mac ever comes, each run may find a newer one, and then nobody is told.

Taken as given, and not tried at GitHub: a push has its run at once, and a run that is asked for is there at once, with the
commit `main` has then. Were it made later of the commit from before, it could take the place of a newer push. Also taken as
given: every run ends, GitHub answers its last job, and nothing is held back by `stop-all`. Not modelled, as rare: a person
who stops a run, or starts one by hand, which counts as 1.

## What `ScenarioClouds` claims

- `OnlyItsOwn`: a scenario's account never holds a server the autoscaler added, whenever its pass falls and however long
  the pass takes.
- `NotBlamed`: no scenario fails because a pass finished a server the scenarios asked to be removed, whether the pass
  fell between the two steps of the removal or wrote so only once the next scenario had begun.
- `Ends`: a scenario does not wait for the autoscaler.

`ScenarioCloudsMC.must-fail.cfg` turns the account off a call after it is connected, and a pass falls between the two.
`ScenarioCloudsMC.must-fail-kept.cfg` has the test server call in first and leaves the account after the scenario: a pass
reads it once the server is quiet, and adds its server to the next scenario's account.
`ScenarioCloudsMC.must-fail-counted.cfg` fails a scenario for anything the autoscaler did, a server it finished too, as CI
did. `ScenarioCloudsMC.must-fail-forgotten.cfg` has each scenario know only the servers it removed itself: a pass that
writes late fails the next one.

Taken as given: a pass's two reads, of the account and of the servers, are less than half a minute apart. The end of each
scenario holds the steps to `OnlyItsOwn`: it fails if the activity log says the autoscaler did anything since it began but
finish such a server (`web/dashboard/tests/scenario-clouds.test.ts` holds it to both). Since each scenario has a control
plane of its own (`web/dashboard/tests/anew.mjs`), nothing here reaches the next one: the model allows more than happens.

## What `PreviewComment` claims

- `SaysTheNewest`: once nobody is writing, the comment says the deployment as it is, with its picture once that has come.
- `EachEnds`: everyone who writes comes to an end. Each further write needs a change of the deployment to go with it, so
  the loop has no number of times at which it stops, and needs none.

`PreviewCommentMC.must-fail.cfg` writes once: who read the deployment before its picture came is held up at GitHub and
writes last. `PreviewCommentMC.must-fail-twice.cfg` looks again but writes twice at most: the second write is overtaken in
turn.

Taken as given: GitHub takes a write before it answers it, and answers. One that times out and is taken later, or a writer
that is stopped or refused before it looks again, leaves the comment as it was until the branch is next told of. Not
modelled: two first comments added at the same moment, which decision 0032 accepts.

## What `FirstCall` claims

- `OnceAServer`: however many calls arrive at once, one at most says that the server connected.
- `OnlyItsTeams`: it is said for the team the server is, never by a call that was turned away.
- `AnotherTeamsWritesNothing`, `StaysItsTeams`: a call that names another team's server writes nothing, and a server that
  has a team stays that team's.
- `SaidInTheEnd`: every call is answered, and a server that called is said to have connected, unless the event was lost or
  its team had buried it before.

`FirstCallMC.must-fail-twosteps.cfg` is the heartbeat until #1062: it looked for the server among its team's and then wrote,
so two first calls that both found none both said so. One statement that asks what was there as it began is the same: the
store answers from the write itself. `FirstCallMC.must-fail-unasked.cfg` says so before it is known whose the server is.

Taken as given: a server's record is never deleted, only retired. The server store's contract holds both stores to it, and
`a_call_that_waited_for_the_first_ones_write_is_not_the_first_too` holds a first write open while another call waits for it.

## What `TeamActive` claims

- `AtMostOneADay`: however many control planes look, stop and start again, no two events of a team carry one day.
- `HeardOf`: a team that is active and stays so is heard of that day, unless the control plane that took the day stopped
  before it sent, could not send, or took it just before midnight.

`TeamActiveMC.must-fail-memory.cfg` keeps what was sent in the process: another control plane, or the same one started
again, sends the day once more. `TeamActiveMC.must-fail-twosteps.cfg` looks whether the day is taken and then writes that
it is: two see it free and both send. `TeamActiveMC.must-fail-late.cfg` sends whatever it took: an event carries the time it
is sent, so one taken just before midnight falls on the new day, which then has two.

Taken as given: one clock for all control planes, and that no midnight falls between the last look at the clock and the
stamp on the event, which nothing is waited for between.

## What `TestPorts` claims

- `NeverShared`: no port is picked by two copies that run at the same time, also when both begin at the same block.
- `NeverRefused`: what a copy tests finds each port it was given free: of the other copy, its marks and its looks, and of the
  programs its own tests start.
- `NobodyRunsOut`: with just enough blocks for both, neither runs out of them.
- `PicksAll`: a copy that is not ended first has all its ports in the end.

A port is let go of before the program it is for binds it, so the pick alone keeps nobody away. The first number of a block
is its mark, which stays bound until the copy ends; the system lets go of it however that happens. One mark for a block, as a
socket kept for each port came near the 256 files a Mac allows a program.
`TestPortsMC.must-fail-unmarked.cfg` is the test until #1091, whose copies took each other's ports.
`TestPortsMC.must-fail-early.cfg` lets go of the mark with the first port, and is no better.
`TestPortsMC.must-fail-anywhere.cfg` lets a block begin at any number: two copies then have a mark each, and a port in common.
`TestPortsMC.must-fail-together.cfg` picks ports while other tests start programs: one that does not run yet still has the
port that was looked at, and it is refused.

Not modelled: other programs, which take none of these numbers unless a person has them do so; what a killed copy started and
left running, which may hold a port of its for a moment more; and a port that a test itself listens on, which a program
started meanwhile has too, as no test binds a port again after letting go of it.

## What `OutageEvents` claims

- `QueuedOnce`: however many control planes look, and whatever became of its delivery, an outage's event is queued once for
  a webhook.
- `WithinMost`: no more deliveries wait for a webhook than may.
- `OnlyWhoListens`: a webhook that never listened during an outage is not told of it.
- `QueuedInTheEnd`: an outage is queued for a webhook that goes on listening, though the store failed, a control plane
  stopped or there was no room at first.

The one read says only what to ask for: `enqueue` decides. `OutageEventsMC.must-fail-trusting.cfg` queues what the read
found, and two that read at once both do. `OutageEventsMC.must-fail-roomy.cfg` does not ask again whether there is room.
`OutageEventsMC.must-fail-waiting.cfg` looks only at deliveries that wait, and sends an event again once it was sent.
`OutageEventsMC.must-fail-deaf.cfg` reads for webhooks that are off. `OutageEventsMC.must-fail-once.cfg` has the first look
alone ask, and a store that fails then loses the event for good.

Not modelled: the hour after which an outage is no longer asked about, and an endpoint's oldest ended deliveries being
forgotten past a hundred ("What is left" in decision 0236); a webhook that is removed, whose deliveries go with it; and
more than one webhook, since nothing of one is read for another (the store's contract holds that).

## What `WebhookLease` claims

- `OnePostAtOnce`: no two control planes POST one delivery at the same time.
- `OnlyTheHolderKeeps`: how a POST ended is kept only by whoever holds the claim.
- `EveryDeliveryEnds`: a delivery whose endpoint takes it in the end is kept as sent, whatever stopped or waited before.

The wait for a place has no limit, so the lease may run out in it. `WebhookLeaseMC.must-fail-late.cfg` POSTs all the same,
beside whoever claimed the delivery since. `WebhookLeaseMC.must-fail-to-the-last.cfg` POSTs with exactly a POST's time left:
the lease and the POST end together, and another POST can begin in that moment. `WebhookLeaseMC.must-fail-anyones.cfg` keeps
an end whoever brings it, and one that came late undoes the end of a newer claim. `WebhookLeaseMC.must-fail-once.cfg` hands
nobody a claim whose lease ran out, and what a stopped control plane had is never sent.

Not claimed: that an endpoint gets a delivery once. A control plane that stops after the POST, or waits out its lease before
the end is kept, leaves it to be sent again under the same `webhook-id`. Not modelled: clocks that differ between control
planes, a process that stands still between its look at the clock and the POST, the time between two tries, the day after
which a delivery is given up, and a webhook removed or turned off.
