# 0094: Builds run on build servers, and the app's server takes them from the team's bucket

Date: 2026-12-06. Status: accepted.

## Question

The PRD, "App lifecycle": "A team adds any number of servers and labels them (prod, preview, build)." "Builds can
target a build server so production servers stay calm."

Decision 0024 accepted the `build` label and read it nowhere: a build runs on the server its app is placed on,
because that server runs what it builds. It left "builds on a `build` server whose output the serving server takes
from the bucket" for later. The bucket path exists already: every build is kept in the team's bucket when it has
one, and a server that lacks a build takes it from there before building it again (decisions 0036 and 0072). Which
builds go to a build server, how does the app's server get the result, and what happens when the build server fails,
goes away or is never there?

## Decision

- **Who builds.** A build is made on the server its app is placed on when that server carries the `build` label, as
  every server does until its team labels it. It is made on a build server when three things hold as the app's
  server asks for it: the app's server does not carry `build`, the team has its own bucket, and one of the team's
  other servers is online, active, labelled `build` and has an agent that builds for other servers. Otherwise the
  app's server builds it itself, as before. So a team gets build servers by labelling them `build` and its other
  servers `prod` or `preview` (or both), and connecting a bucket. Placement never puts an app on a server that
  carries only `build`.
- **A prebuild beside the deploy's job.** The deploy's job stays where it was: queued for the app, claimed only by
  the app's server, and it ends the deployment (`specs/tla/Placement.tla`). When a build server can take it, a
  prebuild job is queued beside it, once, under the revision's key (`prebuild:<revision>`). Any server of the team
  may queue it as it asks for work, and only an online build server may claim it, and only while the deploy's job
  is still waiting. The build server clones, checks the project's rules (a push its rules skip is skipped there),
  builds, and keeps the build in the team's bucket before it reports. It runs nothing: the app is not routed to it.
- **The app's server takes it.** While the prebuild is queued or running, the deploy's job waits. Once the prebuild
  is done, the app's server claims its job and takes the build from the bucket ("took the build from the team's
  bucket: nothing was cloned or built"), with the warnings the build server found, smoke-tests a preview as it would
  one built there, and only then reports it ready. A deployment is ready only once the server that runs it has its
  build. If the upload to the bucket failed, the app's server builds it itself.
- **A prebuild that fails ends the deploy.** A build that fails on a build server fails the deployment then and there,
  with the build server's reason and its name, and a push its rules skip is skipped then and there: the app's
  server never builds what a build server already failed or skipped. Its deploy job, left waiting, is closed the next
  time the app's server asks, with no work. A build server that goes quiet loses its lease, and the prebuild is
  tried again until its last attempt; after that the deployment fails, saying the build server stopped responding.
- **No build server, no wait.** When no build server is online as the app's server asks, the app's server takes its
  job and builds it, even if a prebuild is still queued: a deploy never waits on a server that is away. A prebuild
  whose deploy job was taken is never claimed.
- **Seen by the agent.** The agent says, each time it calls, that it builds for other servers; the control plane
  keeps it with the server (migration 0055), and only such agents count as build servers or are handed a prebuild,
  so an older agent never takes one and runs the app it built.

`specs/tla/BuildServers.tla` models the deploy's job, the prebuild, two build servers that go offline and come back,
the bucket and an upload that fails. It checks that a deployment is ready only once its server has the build, that
the app's server builds from source only when no build server was online or the bucket did not get the build, that a
build server never builds a revision whose server has taken its job, and that every deploy ends. Its `must-fail`
configs keep the naive versions: ready when the prebuild is done, the app's server not waiting for it, building again
after it failed, waiting for it with no build server online, and claiming it late.

## Why

- **The deploy's job keeps its meaning.** It is claimed by the app's server and ends the deployment, so placement,
  the deploy pipeline, rebuilds, moves and runs (decisions 0024, 0036, 0071, 0083) are unchanged; a prebuild is extra
  work that may or may not happen, and the app's server already restores from the bucket before it builds.
- **Ready means servable.** Making the deployment ready when the build server finished would route production to a
  server that does not have the build yet; the model's `must-fail-ready` config finds it.
- **Production stays calm when a build fails**, which is when builds most often run long: a failing build runs once,
  on the build server.
- **The bucket carries it.** The control plane never carries a build (PRD, "Operating model"); without a bucket there
  is nowhere to hand it over, so a team with no bucket builds where its apps run, as before, and the label alone
  changes nothing.

## Consequences

- `weft servers label srv_b build` with a bucket connected sends every build of apps on servers without `build` to
  srv_b. The deployment's log has the build server's output and then the app's server taking it.
- The bucket holds every build made on a build server, as it already holds every build made anywhere.
- A preview's smoke test runs on the server that runs it, after it took the build.
- `weft run` (decision 0083) still runs on the app's server, in a copy of the build it took.

## Changed 21 December 2026: the build server's build is sealed

The control plane seals what a build server keeps for the server that runs it, by the prebuild job it holds
(decision 0227). Something else put at the build's key meanwhile is not taken: the app's server builds the revision
itself, as when the upload failed. `BuildServers.tla` has another server write there at any time (`must-fail-unchecked`).

## Changed 23 December 2026: an idle server builds for one that is at work

A server works one job at a time, so a deploy waits while its app's server is at work on another job, also when another
of the team's servers has nothing to do. This is the rule for that (`may_build_for_busy`, `helping.rs`), and
`BuildServers.tla` checks it.

- **When.** A deploy waits, its app's server is at work, and the team has a bucket. Another server that carries `build`,
  is idle and asks for work is given a prebuild of that deploy, and hands the build over in the bucket. The app's server
  may carry `build` itself. Then the idle server comes to it only when there is no other job for it, and only when both
  have said their kind of processor and it is the same: the app's server would build the deploy itself in the end, so
  a guess is not worth a build that may not run there. For an app's server without `build`, the kinds are not known to differ, as below.
- **When the app's server is free again** and carries `build`:
  - It leaves the deploy alone while a server holds the prebuild, and takes the build from the bucket once it is done.
  - A prebuild that is only queued, or whose builder went quiet, it does not wait for: it takes its job, the prebuild is
    closed, and it builds the revision itself. That holds after the prebuild's last attempt too, so the deploy does
    not fail because a builder stopped responding.
  - A prebuild whose build failed still fails the deploy, and is not built again.
- **One deploy of an app at a time, the older one first**, whichever labels the app's server carries. A newer deploy of
  the same app and environment is not built ahead while an older one is still `building`, and not taken by the app's
  server while an older one waits. A server that hands its builds over leaves the newer one alone meanwhile. One server
  built them one after the other; on two servers side by side their `release:` commands (migrations) would overlap, as
  they could with two build servers until now. A builder that went quiet no longer counts as building.
- **A deployment and its job may disagree**, being two records written one after the other, so whose turn it is
  (`turns.rs`) asks both, and a deploy's turn is first, later or over. An older one counts only as long as the queue holds
  its build: it waits, runs, or ended with its deployment still to be told (`JobQueue::unended`).
  - A deployment left `building` with no build in the queue, by a control plane that stopped between making the two, is
    ended by nothing, so it holds nothing back.
  - A build queued again because its end was not heard of may wait while the late report makes its deployment ready. Its
    turn is over, whatever became of its prebuild: the app's server closes the job, and the newer deploy goes on. Only
    while a server is still at work on it does it keep its turn, since its `release:` command may be running.
- **The `release:` command runs on the server that builds**, as it does on a build server. So a team that chose no build
  server may see its migrations run on its other server while the app's own is at work, and a database that lets in only
  the app's server has to let in the others too, or the deploy fails and names the server it was built on. That is meant:
  the command belongs to the build, before anything of it is live, and an app may already move or fail over to another of
  its team's servers, so what it needs should be reachable from those. A team that does not want it labels its servers
  without `build`: one without it never builds for others, and if none carries it each builds its own.
- **An app that is not placed yet is left out.** The build has to fit the processor of the server that will run it, and
  without a server nobody knows which that is. Such an app is placed on an idle server with room instead.

**Why the build goes to the idle server, and not the app.** A move stops and starts what visitors use, only to have a build
begin sooner. And without a bucket the new server would have to build the app once more anyway, since nothing carries over
what the old one built.

**What stays as it was.** No bucket means no hand-over: the deploy waits for its own server. A server without `build` never
builds for others. An app's server without `build` goes on as before: it waits for a prebuild that is queued or running
while a build server is online, builds the deploy itself when none is, and fails it when the last attempt went quiet.

Seven broken versions fail: `must-fail-both` (the app's server comes back and builds at once, though another is building
the revision), `must-fail-queued` (it waits for a prebuild that is only queued, while every other server is at work or
away), `must-fail-newer` (it leaves the older deploy to its builder and builds the newer one meanwhile),
`must-fail-overlap` (an older deploy counts only while its job waits, so the newer one is built ahead while the app's
server builds the older), and in `BuildServersSlipsMC`, where a deployment and its job disagree, `must-fail-lost` (one
`building` with no job counts), `must-fail-over` (a server that hands its builds over holds the job of a deployment that
has ended) and `must-fail-kept` (one kept ready no longer counts, though a server is at work on it still).

## Changed 23 December 2026: the queue hands out one of the two

Two servers may ask in the same moment, one for the deploy's job and the other for its prebuild. Both read what waits
before they claimed, so each could be given its own. Now the queue decides as it hands a job out (`JobQueue::claim`):

- **A prebuild** is given to build only while its deploy's own job waits: queued, or with its lease run out and attempts
  left.
- **A deploy's own job** is not given while a server holds a live lease on its prebuild. That is so whoever holds it, also a
  server that is offline or builds for others no more, and whether or not the team's bucket is still connected. So "no
  build server, no wait" above has one exception: a deploy waits for a lease that is still live, half a minute at most
  once its holder is quiet. `BuildServers.tla` let the app's server start at once there (`must-fail-away` keeps that
  version), and then two servers built one revision.
- **The server that is refused** is given the next job it may take, or nothing.
- **Ending a job that waits is apart from claiming it** (`JobQueue::close`): a prebuild nobody needs, and a deploy the
  team's plan holds back, end at once whatever stands beside them.

On Postgres the two jobs are two rows. A claim of either locks the deploy's row first and then its prebuild's, and waits
for a lock rather than passing it by: the second of two reads what the first took, and neither waits for the other in a
circle. A project's deletion takes the rows in the same order.

## Changed 23 December 2026: a build is handed only to a server that can run it

A build may hold programs compiled for the processor it was made on, such as Node's native modules. A team may have
servers of both kinds, `x86_64` and `aarch64`, and nothing told the control plane which was which.

- **Each agent says its processor's kind** every time it calls, and the control plane keeps it with the server (migration
  0116). A kind it does not know is taken as not said.
- **Two servers are known to differ** when both have said their kind and the kinds are not the same
  (`known_to_differ`). A server whose agent has not said, as one of a release before this, differs from none: everything
  works for it as before.
- **A build server known to differ from the app's server does not count as one for that app.** Whether a prebuild is
  queued, who may claim it and whether the deploy's job waits all ask one function (`may_build_for`), so the app's server
  never waits for a prebuild nobody may take. With no build server left for it, it builds the deploy itself. In
  `BuildServers.tla` the build servers are those that may build for the app's server.
- **The autoscaler takes no app to a server known to differ** from the one it runs on: not when it relieves a busy
  server, by a move or a spread, and not when it drains one to remove it. If the only room is on such a server, the
  server is kept, or its drain stops, and `weft activity` says why. While a server Weft made stands quiet and its kind
  alone keeps a busy server's apps off it, no other is added for that busy server: Weft would make one more of the same.
  Such a server may stay busy, so the autoscaler looks at every busy server, not only the first: the others are relieved,
  or a server is added for them, and spreads still end.
- **Not covered**: a person's drain, a failover and a promote choose as before, and a server that lacks a build still
  takes the one kept in the bucket, whatever made it.
