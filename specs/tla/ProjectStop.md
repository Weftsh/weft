# `ProjectStop.tla`

## What it models

A team stops an app and starts it again (decision 1829, epic #1828; the code follows in its issues). People stop, start and
deploy in any order. A stop is a fact on the project: its number, the deploy that is to start the app, and the servers that
have not said yet that nothing of it runs. Every routing table is worked out from it. Two servers read their tables, end
what no table routes, and send a word that names the stop, each as late as it likes. Meanwhile builds end late and are
started before any table names them (`bins/agent/src/building.rs`), a command cron starts by a table of its own and runs to
its end whatever the next one says (`bins/agent/src/crons.rs`), the app moves (decision 0071), or its server is out of reach
for a while and the app is started on the other (decision 0177). So a server the app has left may still run something of it.

## What was checked

**Yes**, every CI run that touches it:

- `ProjectStopMC`: what must never happen. Every state (1,659,153) of two servers, two stops, one deploy, a cron, and one
  move or one server out of reach.
- `ProjectStopEndsMC`: what must happen in the end, too. Every state (15,567) of the same with no deploy.
- `ProjectStopDeploysMC`: two deploys on one server and one stop. Every state (58,200), with what they start in the end.

Eleven broken versions must fail, each with one rule wrong (below).

## What `ProjectStop` claims

- `StoppedIsTrue`: once no server is waited for, which is when the project says "stopped", no server runs a process or a
  command cron of the app. It leaves out two things: the build of a deploy that a person asked for since the stop, and a
  `weft run`, which works while the app is stopped (choice 8 of the decision) and which the model does not have.
- `StopStops`: whoever says stop, the app is stopped, and no deploy asked for before that is to start it.
- `StartedOnPurpose`: only a person's start, or a deploy that a person asked for since anybody last said stop, starts it. The
  deploy does so once it is live, so the version that was stopped does not come back first.
- `OwnWord`: a server is waited for until its word about this very stop is there.
- `EndsEverywhere` and `SaysSo`: a stopped app ends on every server, and then the project says so.
- `RunsAgain`: started, it runs again where it is placed.
- `DeployStarts`: the newest deploy asked for while it is stopped starts it once it is live.

**What a server may say, and when**

- `ProjectStopMC.must-fail-old-table.cfg` answers by a table that names no stop: a server the app is moving to runs nothing
  yet, says so, and starts the app by that table a moment later.
- `ProjectStopMC.must-fail-building.cfg` answers while a build is about to start, and `ProjectStopMC.must-fail-cron.cfg`
  while a cron is: it has read a table from before the stop on a thread of its own, and runs after "stopped" is said.
- `ProjectStopMC.must-fail-unnumbered.cfg` counts any word: one about the first stop, late, counts for the second.

**Which servers are asked**: every server of the team

- `ProjectStopMC.must-fail-placed.cfg` asks only the one the app is placed on: the other of a move runs it still.
- `ProjectStopMC.must-fail-named.cfg` was the first design. It asks the servers the app is placed on or moving between, and
  each whose last word names it. A move ends, the server it left sends a word that lists only what its table routes, and the
  cron it started before runs on: nobody asks that server.

**Which deploy starts it**

- `ProjectStopMC.must-fail-any.cfg` lets any deploy that goes live start it, one from before the stop too.
- `ProjectStopMC.must-fail-late-note.cfg` notes a deploy for whatever stop there is by then. One asked for while the app ran
  is noted after the stop and starts it. So the note carries the number of the stop that its request read.
- `ProjectStopMC.must-fail-same-stop.cfg` keeps the number when a stopped app is stopped again. A deploy asked for in between
  and noted after starts it. So the number moves with every stop; who, when and `waits` stay if no deploy was noted.
- `ProjectStopDeploysMC.must-fail-older-note.cfg` lets an older deploy take a newer one's place where two requests note the
  wrong way round. The newer goes live and starts nothing, and the older never goes live (decision 0040).
- `ProjectStopDeploysMC.must-fail-unlooked.cfg` does not look, after it has noted a deploy, whether that one is live already.

## What is taken as given

- A server's table never goes back to an older one: whoever reads it writes it under one lock
  (`bins/agent/src/table.rs`).
- House-keeping and the answer take turns. Today one lock (`keeping`) holds house-keeping, and words are sent without it:
  an answer has to take it, or it could be given while a crashed worker is about to be started.
- A server knows what it runs, also after its agent started again. An agent that cannot tell says nothing.
- A deploy that is asked for is noted. Where the control plane stops between the two, the person gets no answer, the deploy
  starts nothing, and they ask again.

Not modelled: a server removed from the team, which is waited for no more; previews, which a server runs, starts and ends as
it does production; a rollback, which changes what production points at and starts nothing; and a server that
lacks the build of what it is to run (`AppsWhileBuilding.tla`).
