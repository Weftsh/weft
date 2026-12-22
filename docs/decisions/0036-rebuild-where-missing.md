# 0036: A server builds again what it lacks

Date: 2026-12-02. Status: accepted; its job key amended by decision 0039.

## Question

An app runs on the server it is placed on, which builds it (decision 0024), and builds live only on that
server's disk. End-to-end flow 14 found that a server coming back with a new data folder (a disk replaced, a
server reinstalled) still had apps placed on it and served them nothing: 503 until someone deployed again, with
nothing saying why. Moving an app to another server, which level 2 of autoscaling needs (decision 0035), meets
the same gap: the target has no build. How does a server get a build it lacks, and which code is it?

## Decision

- **A deployment keeps the commit it was built from.** `weft deploy` of a branch builds its tip, and until now
  nobody wrote down which commit that was. `Source::fetch` now says which commit it checked out, the agent
  reports it with the build, and the revision keeps it. It is kept only when the deploy named none, only a full
  commit id, and never changed once known.
- **The agent says what it lacks.** With every request for work it sends the routed revisions it has no build
  for, at most fifty at a time, and the id of its data folder. The id is made with the folder, so a folder
  made anew has a new one.
- **The control plane queues a rebuild for that server alone.** It is a build job with a rebuild part: the
  server and the folder. It is queued only for a ready revision with a known commit, whose app is placed on
  that server. It builds from that commit, so the server serves the same code even after the branch has moved
  on. Only that server may take it, and it places nothing.
- **A rebuild changes nothing about the deployment.** Its report, whatever it says, and its lease running
  out, leave the revision and production as they were. The job is keyed by revision, server and folder, so
  asking again from the same folder is the same job, and a folder lost again is answered again.
- **Until it is built, what was served is served** (Changed 22 December 2026). Production rolled back to a revision
  whose build this server had removed answered 503 from the moment the server read its routing table until the build
  was made again. The table the agent writes for its router and its apps now names, for such an app, the revision it
  named before, as long as that one's build is here (`bins/agent/src/unbuilt.rs`): the processes, the crons and the
  files are its own until the job that builds the other has ended, and a line in the project's log says so. Everything
  else in the table is as the control plane says at once: who may open the app, its firewall, its revoked links, and
  every app that is routed no more. What is said to the control plane (the builds it lacks, how far a move has got)
  goes by the table as it was sent. A production's spread whose next revision another of its servers runs sends its
  visitors there, as before (decision 0178), except while a job holds its own build up.

Changed 21 December 2026: a deployment runs as what it was made as and, while production serves it, as production
(`Revision::runs_as`), so a promoted preview is built again wherever production is placed, moves to, spreads to or
fails over to, with the variables it was made with (decision 0065). It was judged by what it was made as alone, and
production's server was refused the build for ever: production answered 503 until someone rolled back. And promoting a
preview in a project that never built production places production: with the previews, whose server has the build, if it
fits there, else where a production deploy would go. `specs/tla/Promotion.tla` models both.

Changed 21 December 2026: a rebuild does not run the deployment's release command. It ran where the deployment was first
built, and a deployment is built again only once that succeeded. It ran again on every server that lacked the build, for
a move, a failover or a rollback: an older deployment's migrations ran against what a newer one had left, and one that
refuses to run twice kept the app from starting on the server it moved to. A deploy a build server built ahead
(decision 0094) whose build the app's server then cannot take from the bucket is built there without it too. What a
release command writes into its build folder is therefore on the server that first built it alone, as it is with
spreads (decision 0178).

Changed 22 December 2026: while production's server builds the deployment production was pointed at, it goes on serving
the one it served before. It stopped serving that one at once and answered 503, "This app is not ready on this server
yet", until the build ended: minutes for a preview promoted from another server, and for a rollback to a deployment
whose build the disk floor had removed; and for good where the build failed.

- **The agent holds it, not the control plane.** Production points at the new deployment at once, as before. The agent
  writes the `routes.json` its router reads: where it has no build of what the control plane's table names for
  production, it names the deployment that file named before, if its build is still there (`bins/agent/src/unbuilt.rs`,
  and `standing_in.rs` for what production waits for). Everything here that runs by the table follows it: the older
  deployment's processes, crons, workers and background jobs (each delivered with that deployment's own key), and none
  of the new one's. Moving the alias only once the server says it has the build would have needed a second pointer on
  every reader of the first, and a rule for a promote, a rollback and a new build that arrive meanwhile.
- **Only the deployment is held.** The table written is the newest one: who may see it, its firewall, its domains, and
  whether it is served at all. A project made private, taken down or deleted is so at once, also while a job runs, when
  the agent holds no claim that would say so: it then reads the table every two seconds (`bins/agent/src/claimed.rs`).
- **It moves over as a deploy does.** The new build's web processes start and answer first, as many replicas as serve
  production then; the table names them; and the older deployment's processes are let go of by the router and stopped.
  Its workers stop before the new one's start, so two deployments' workers never run at once as production's.
- **A build that fails is said.** The agent tells the control plane which deployment it serves in the other's place and
  why the build failed, with what it says of its apps (decision 0097). `weft deployments list` and the dashboard say it
  on the deployment production points at, `weft promote` says where to look, and the activity log has a line for the
  first failure. It is built again as any missing build is, within ten minutes.
- **An answer claims no more than production's server said.** `weft rollback` and `weft promote` answered "now serves"
  the moment production pointed there, also where the server was about to build the deployment again, which the control
  plane does not know: a server removes builds to keep room on its disk, and production may have moved since. It says
  "now serves" only where the server's own word, three minutes old at most, is that it serves that deployment. Where the
  server said nothing of it, the answer names the server (`switching`) and says that it moves over at once if it still
  has the build, and builds it again first if not; the dashboard reads the list again three seconds later, as it does
  after promoting a preview built on another server. Asking the server before answering would hold the answer until its
  next call, for a build that is nearly always there.
- **Both ways between releases.** An older agent does as it did, and an older control plane passes over what it does not
  know. A server moving an app away holds nothing new, one it is moving to serves nothing before it arrives, and a
  spread leaves its visitors to a server that runs the new deployment, as before (decision 0178); while none does, it
  goes on serving the older one too, and is listed as `catching up`.

A server whose build is there switches at once, as before. What is left: a call that the older deployment makes to an
app on *another* server is refused there until production has moved over, as that server's table names the new one.
`specs/tla/Promotion.tla` holds what must never happen, with the version before as `must-fail-gap`.

## Why

- The server already knows what it should serve (its routing table) and what it has (its disk). Asking on the
  call it already makes costs nothing, and needs no new connection or schedule.
- Building from the kept commit is what makes the rebuild the same deployment. Building the branch's tip would
  quietly deploy whatever was pushed since, under the old deployment's name.
- `specs/tla/Placement.tla`'s `BuiltWherePlaced` still holds: a rebuild is only for the server the app is
  placed on.

## What this leaves for later

- Restoring a build from the bucket instead of building it again, when one is there (PRD, "Move an app
  between servers"), which also covers a deploy from a folder that has no commit.
- Moving a live app to another server. Its builds would get there this way, but its address would have to
  move too, and that needs managed DNS or routing between servers (PRD, "Self-hosted entry points").
- Revisions deployed before commits were kept have none: such a revision is not rebuilt, and deploying it
  again fixes that.

## Changed 21 December 2026: only a sealed build is restored

A server takes a build from the bucket only where the control plane sealed it (decision 0227), and builds the
revision again from its commit otherwise, saying so in its log.
