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
  whose build this server had removed answered 503 from the moment the server read its routing table until the build was
  made again. The table the agent writes for its router and its apps now names, for such an app, the revision it named
  before, as long as that one's build is here (`bins/agent/src/unbuilt.rs`): the processes, the crons and the files are
  its own until the job that builds the other has ended, and a line in the project's log says so. So such a rollback
  takes effect once that build is there, and never while it cannot be made (a commit that is gone, a build that fails
  each round, decision 0039; a folder's deploy, which has no commit, where the bucket lacks its build): visitors keep what was rolled back from.
  Everything else in the table is as the control plane says at once: who may open the app, its firewall, its revoked
  links, and every app that is routed no more. What is said to the control plane (the builds it lacks, how far a move
  has got) goes by the table as it was sent. A production's spread whose next revision another of its servers runs sends
  its visitors there, as before (decision 0178), except while a job holds its own build up.

Changed 21 December 2026: a deployment runs as what it was made as and, while production serves it, as production
(`Revision::runs_as`), so a promoted preview is built again wherever production is placed, moves to, spreads to or
fails over to, with the variables it was made with (decision 0065). It was judged by what it was made as alone, and
production's server was refused the build for ever: production answered 503 until someone rolled back. And promoting a
preview in a project that never built production places production: with the previews, whose server has the build, if it
fits there, else where a production deploy would go. `specs/tla/Promotion.tla` models both.

One case waits for the server's own release: production moving off a server that its previews, which run the same
revision, stay on. An agent up to 0.1.11 takes both for one app, and would hold production's visitors for a stop that never
comes. While such a server (or a router on it of such a release) is the one left, the target is not given the build, so
production goes on answering where it is and the move is called off at its deadline. A later release parts the two
(decision 0071), and the move goes on.

Changed 23 December 2026: a revision deployed from a folder has no commit. Where its team has a bucket, a server that
lacks it is given the job all the same, and takes the build from the bucket or refuses it: it never clones the branch
(decision 0096).

Changed 22 December 2026: a preview deployed from a folder has no commit, so no server is asked to build it again, with
a bucket or without one (with one, it is since 23 December). Promoted where production is placed nowhere, it takes production to the previews' server, which
has its build, whatever that server is labelled for and however full it is; it could be placed where a production deploy
would go, which answered 503 until a rollback. Where production is placed on another server already, a promote moves no
app, and that server goes on serving the deployment it served before, for good: the guide says to deploy the folder to
production.

Changed 21 December 2026: a rebuild does not run the deployment's release command. It ran where the deployment was first
built, and a deployment is built again only once that succeeded. It ran again on every server that lacked the build, for
a move, a failover or a rollback: an older deployment's migrations ran against what a newer one had left, and one that
refuses to run twice kept the app from starting on the server it moved to. A deploy a build server built ahead
(decision 0094) whose build the app's server then cannot take from the bucket is built there without it too. What a
release command writes into its build folder is therefore on the server that first built it alone, as it is with
spreads (decision 0178).

## Why

- The server already knows what it should serve (its routing table) and what it has (its disk). Asking on the
  call it already makes costs nothing, and needs no new connection or schedule.
- Building from the kept commit is what makes the rebuild the same deployment. Building the branch's tip would
  quietly deploy whatever was pushed since, under the old deployment's name.
- `specs/tla/Placement.tla`'s `BuiltWherePlaced` still holds: a rebuild is only for the server the app is
  placed on.

## What this leaves for later

- Restoring a build from the bucket instead of building it again, when one is there (PRD, "Move an app
  between servers"), which also covers a deploy from a folder that has no commit. Both are done: decisions 0046 and 0096.
- Moving a live app to another server. Its builds would get there this way, but its address would have to
  move too, and that needs managed DNS or routing between servers (PRD, "Self-hosted entry points").
- Revisions deployed before commits were kept have none: such a revision is not rebuilt, and deploying it
  again fixes that.

## Changed 21 December 2026: only a sealed build is restored

A server takes a build from the bucket only where the control plane sealed it (decision 0227), and builds the
revision again from its commit otherwise, saying so in its log.
