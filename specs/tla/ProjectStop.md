# `ProjectStop.tla`

## What it models

A team stops an app and starts it again (decision 1829, epic #1828; the code follows in its issues). People stop, start and
deploy in any order. A stop is a fact on the project: its number, the deploy that is to start the app, and the servers that
have not said yet that nothing of it runs. Every routing table is worked out from it. Two servers read their tables, end
what no table routes, and send a word that names the stop, each as late as it likes. Meanwhile a build waits in the queue,
is handed to any server of the team, compiles for as long as it likes and is started before any table names it
(`bins/agent/src/building.rs`), or its lease runs out and another server is handed it too; a command cron starts by a table
of its own and runs to its end whatever the next one says (`bins/agent/src/crons.rs`), the app moves (decision 0071), or its
server is out of reach for a while and the app is started on the other (decision 0177). So a server the app has left may
still run something of it.

## What was checked

**Yes**, every CI run that touches it:

- `ProjectStopMC`: what must never happen. Every state (3,785,797) of two servers, two stops, one deploy, a cron, and one
  move or one server out of reach.
- `ProjectStopEndsMC`: what must happen in the end, too. Every state (26,577) of the same with no deploy.
- `ProjectStopDeploysMC`: two deploys on one server and one stop. Every state (34,618), with what they start in the end.

Eighteen broken versions must fail, each with one rule wrong (below).

## What `ProjectStop` claims

- `StoppedIsTrue`: once no server is waited for, which is when the project says "stopped", no server compiles a build of the
  app or runs a process or a command cron of it. It leaves out two things: a deploy that a person asked for since the stop,
  and a `weft run`, which works while the app is stopped (choice 8 of the decision) and which the model does not have.
- `StopStops`: whoever says stop, the app is stopped, and no deploy asked for before that is to start it.
- `StartedOnPurpose`: only a person's start, or a deploy that a person asked for since anybody last said stop, starts it. The
  deploy does so once it is live, so the version that was stopped does not come back first.
- `NoOtherGoesLive`: a deploy asked for before a stop never goes live after it, also not once the app is started again, so a
  start brings back what ran. While the app is stopped, only the deploy that is to start it goes live.
- `OldNotHandedOut`: the build of such a deploy is handed to no server, if it still waits.
- `OldEnds`: such a deploy ends, whatever came of its build, and can say so.
- `LiveWasStarted`: production points only at what was started and stood its check.
- `NotTurnedAway`: the deploy that is to start the app is never refused because the app is stopped.
- `OwnWord`: a server is waited for until its word about this very stop is there.
- `EndsEverywhere` and `SaysSo`: a stopped app ends on every server, and then the project says so.
- `RunsAgain`: started, it runs again where it is placed.
- `DeployStarts`: the newest deploy asked for while it is stopped goes live and starts it, unless its build fails.

Each rule below has a version that gets it wrong, and must fail.

**What goes live**: the control plane alone says so. A deploy keeps the number of the last stop as its request read it. If
that number has moved, or the app is stopped and another deploy is to start it, its build is not handed out, and does not go
live

- `ProjectStopMC.must-fail-unchecked.cfg` takes the report of a build and does not compare. The server's looks do not help:
  the stop comes after both, or the server has not read of it yet.
- `ProjectStopMC.must-fail-handed.cfg` does not compare as it hands a build out. The app is stopped and started again, and
  the server's table bars nothing any more.

**What a server does with a build**: it looks at its table as it begins to compile, and again before it starts the result. A
build of a stopped app ends there, unless it is of the deploy that is to start the app. This is what keeps "stopped" true

- `ProjectStopMC.must-fail-queued.cfg` was the first design: a server builds what it was handed. A build that was queued as
  the app was stopped compiles after "stopped" is said.
- `ProjectStopMC.must-fail-once.cfg` looks as the build is handed out, not as it begins. The stop comes in between.
- `ProjectStopMC.must-fail-unasked.cfg` goes by the table the server has, and asks for none as it is handed a build. That one
  may be from before the deploy was noted, and the deploy that is to start the app is refused.
- `ProjectStopDeploysMC.must-fail-queued-first.cfg` queues a deploy's build before it notes the deploy, with the same end.

**What a server may say, and when**

- `ProjectStopMC.must-fail-old-table.cfg` answers by a table that names no stop: a server the app is moving to runs nothing
  yet, says so, and starts the app by that table a moment later.
- `ProjectStopMC.must-fail-compiling.cfg` answers while a build compiles.
- `ProjectStopMC.must-fail-building.cfg` answers while a build is about to start, and `ProjectStopMC.must-fail-cron.cfg`
  while a cron is: it has read a table from before the stop on a thread of its own, and runs after "stopped" is said.
- `ProjectStopMC.must-fail-house.cfg` answers while what the table before routed is about to be started: a worker that
  crashed, or a frozen app that a visitor came for.
- `ProjectStopMC.must-fail-unnumbered.cfg` counts any word: one about the first stop, late, counts for the second.

**Which servers are asked**: every server of the team

- `ProjectStopMC.must-fail-placed.cfg` asks only the one the app is placed on: the other of a move runs it still.
- `ProjectStopMC.must-fail-named.cfg` was the first design. It asks the servers the app is placed on or moving between, and
  each whose last word names it. A move ends, the server it left sends a word that lists only what its table routes, and the
  cron it started before runs on: nobody asks that server.

**Which deploy starts it**

- `ProjectStopMC.must-fail-any.cfg` lets any deploy that goes live start it, one from before the stop too.
- `ProjectStopMC.must-fail-late-note.cfg` reads the number of the stop as the deploy is noted, not as it is asked for. One
  asked for while the app ran is noted after the stop and starts it.
- `ProjectStopMC.must-fail-same-stop.cfg` keeps the number when a stopped app is stopped again. A deploy asked for in between
  and noted after starts it. So the number moves with every stop; who, when and `waits` stay if no deploy was noted.
- `ProjectStopDeploysMC.must-fail-older-note.cfg` lets an older deploy take a newer one's place where two requests note the
  wrong way round. The newer is refused, and where the older's build fails nothing starts the app.

## What is taken as given

- The number is compared in the write that moves production, not read before it: a stop could come in between. Today that
  write compares the alias alone (`go_live_if_newest`, `crates/application/src/deployments.rs`). That a build ended ready is
  kept in a write before it; a stop between the two is one before `Report`.
- A server's table never goes back to an older one: whoever reads it writes it under one lock
  (`bins/agent/src/table.rs`).
- A server knows what it builds and runs, also after its agent started again. An agent that cannot tell says nothing.
- A deploy that is asked for is noted. Where the control plane stops between the two, the person gets no answer, the deploy
  starts nothing, and they ask again.

Not modelled: a server removed from the team, which is waited for no more; previews, which a server runs, starts and ends as
it does production; a rollback, which changes what production points at and starts nothing; and a server that
lacks the build of what it is to run (`AppsWhileBuilding.tla`).

## How the agent keeps to it

`bins/agent/src/stopped.rs`, held by the tests beside it, which name the broken versions they stand for.

- The answer goes by the stops in the table that the last pass over the apps took over, not by the newest table read. A pass
  begins once the one before has ended, so nothing is left of an older one that could start a crashed worker.
- A build, a cron and a wake each say that they are under way, and then look whether the app is stopped. The answer reads the
  stops first, and then who is under way. Whoever it does not find looks later, at the same table or a newer one. So the two
  need no lock in common, and no answer waits for another app that is slow to start.
- A build that its table bars asks for a newer one before it is refused. One that its table lets go on asks for none: with an
  older table it may begin where `Take` would have it end, and it ends at its next look, or after its check.
- A cron's run is recorded before it starts, and its processes carry the record's name. An agent that started again finds
  them by it.
