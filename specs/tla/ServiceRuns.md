# `ServiceRuns.tla`

## What it models

How a marketplace service starts, is deleted and loses its server (decision 2051): one server and its services. The control
plane looks for a server, writes a service's row, deletes it, remembers what the server still has to remove, forgets that on
the server's word, and may retire the server. The agent is told what to run and what was deleted. It makes a service's
folder, has the runtime start and stop its container, writes down that it listened or was given up, and removes it. Any word
the agent ever said may be heard late, twice or never. At any point the agent stops, and the next one knows only what is on
the disk and what runs, while a start the last one asked for still comes; a container ends; an answer is lost, is old, or
leaves out any of what it should name; the server is silent and comes back. The agent's side is held to it by
`bins/agent/src/services/running_tests.rs`: a start, with the agent stopped after each step of it; and by
`restarting_tests.rs` beside it: a start again, with the service ending and the agent stopped at each step, and giving a
service up; and by `stopping_tests.rs`: stopping one that is not named, and removing one that is named as deleted, with the
agent stopped after each step and a start that comes late. Backups and restores are `ServiceOps`; how a service that runs is
started again on a new password or image is `ServiceTurns`

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServiceRunsMC` (572,714 of them: two services, and one thing that
goes wrong at any point) for what must never happen, and of `ServiceRunsAgainMC` (26,892: one service, an answer that may
be read in two steps, and everything that goes wrong any number of times) for that and for what must happen in the end. Five naive versions must break: data removed
because its service is not named, a row forgotten at the delete, a report that writes a row that is gone, a server
retired between the look and the placing, and an answer that names a service both to run and to remove

## What `ServiceRuns` claims

- `OneOnAFolder`: there are never two containers on one data folder.
- `KeepsDataOfWhatIsKept`: nothing is removed of the data of a service the control plane keeps, whatever the agent was told,
  and when.
- `ToldNothingItChangesNothing`: an agent that was told nothing yet starts, stops and removes nothing.
- `DeletedStaysDeleted`: no word on a deleted service brings its row back.
- `ForgottenIsGone`: a deleted service is forgotten only once its server, unless that is retired, has neither its container
  nor its data, and gets neither again.
- `NoneOnARetiredServer`: no service is on a retired server, and none is remembered as one it has to remove.
- `SaidAsWritten`: one said to run has "listened" written in its folder, so no agent gives it up; one said to have failed has
  that written, so none starts it again.
- `RunsOrHasFailed`: once nothing goes wrong any more, a service that is kept listens and is said to run, or is said to have
  failed and has no container.
- `DeletedIsForgotten`: from then on a deleted one leaves its server whole and is forgotten, also when the server was away as
  it was deleted, or the server is retired.

`must-fail-unnamed` removes the data of what the agent is not told to run: one that has just started was told nothing, and
the database goes. `must-fail-forgets` keeps nothing at a delete, so no server is ever told to remove it.
`must-fail-writes` writes the row a report is on, there or not: a late "running" makes a deleted service again.
`must-fail-looked` places a service on the server it found, without a second look: it was retired meanwhile.
`must-fail-order` reads what a server is to run before what was deleted: a service deleted in between is in both lists, and
the agent says "removed" and makes it again.

What it asks of the code, each a rule whose loss breaks a claim:

- A delete remembers every service that has a server, whatever its status and whether or not an answer named it yet: its
  server may have asked a moment before. One without a server leaves nothing to remember.
- An answer's two lists are read in one step, or what was deleted first. Then one deleted in between is in neither, which
  stops it, and the next answer names it.
- A word names a service by its id and says which server's it is, and counts only where that service is on that server.
- The runtime's start leaves a container that is there, and does nothing where there is no folder.
- The runtime takes one call at a time for each service, and a look at whether it runs is one: it waits for a start under
  way, also one an earlier agent asked for. Otherwise the agent finds nothing, says "removed", and the container appears
  after that. The runtime service's `Processes` waits for no start, and its `Stop` does: so the agent has a service that is
  to go stopped again where the model has it look.
- The agent's steps on one service run one after another, each judged on what it was told last. So a fetch under way when the
  delete arrives makes no folder after "removed".
  A stop is one step in the model and may take a minute on a server: a delete heard meanwhile is still to be done after it.
- The agent looks at what runs once more after the folder is gone, and only then says "removed".
- It writes down that a service listened before it says that it runs.

The model has the turns of the runtime and of the agent built in: a start is one step in it, and so is each thing the agent
does. With either one split in two, and nothing that waits, `ForgottenIsGone` breaks.

Taken as given: one agent runs at a time; a silent server comes back or is retired; an agent asks until it was told what is
kept now; an answer may leave out what it should name, and never names as deleted what is not; an id is never used again;
and a service that has listened once listens again after a start. One that never does is given up.

The routes are held to `DeletedStaysDeleted` and `ForgottenIsGone` by `bins/control-plane/src/http/agent_services_tests.rs`,
and to the order of the two reads by `database_trips_agents_services_tests.rs` beside it, on Postgres.
`weft_testkit::marketplace_gone_contract!` holds both stores to `DeletedStaysDeleted`, `ForgottenIsGone`,
`KeepsDataOfWhatIsKept` and `NoneOnARetiredServer`, and `tests_marketplace_gone.rs` puts a delete beside a retirement on
Postgres, each of them first once. `weft_testkit::server_services_contract!` holds both to the other half of
`NoneOnARetiredServer`, that a server is not retired while a service is on it, and `tests_marketplace_gone.rs` puts a placing
beside a retirement too (`must-fail-looked`).

Not modelled: a second server, whose word on this one's services changes nothing (the same contract holds that); a
draining server; a password that no longer opens; how long the agent waits between two starts; the disk floor, which is
`DiskFloor`'s.
