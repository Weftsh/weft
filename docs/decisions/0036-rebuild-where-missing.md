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
  each round, decision 0039; a folder's deploy, which has no commit): visitors keep what was rolled back from.
  Everything else in the table is as the control plane says at once: who may open the app, its firewall, its revoked
  links, and every app that is routed no more. What is said to the control plane (the builds it lacks, how far a move
  has got) goes by the table as it was sent. A production's spread whose next revision another of its servers runs sends
  its visitors there, as before (decision 0178), except while a job holds its own build up.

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
