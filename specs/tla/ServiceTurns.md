# `ServiceTurns.tla`

## What it models

How a marketplace service that runs takes a new password or a newer image on the data it has (issue 2488, decision 2051). A
service has a turn, 0 at first. Whoever changes its password or image read the turn before, and the change raises it in the
step that writes it; two people may have read the same one. The control plane begins and ends backups and restores, deletes
the service, and is itself released, which changes the rest of an answer: a command, a file, a limit. The agent hears all of
it in one answer. For a turn higher than the one written beside the data it fetches the image, has the runtime stop the
service, puts the image in place, writes the turn down and starts the service. At any point the agent stops, and the next
one knows only what is on the disk and what runs, while a start or a stop the last one asked for still comes; the container
ends; an answer is any there ever was, and so is a word of the agent; the image is long in coming, or can never be had. The
agent may be one from before the turn, until a newer one takes its place. How a service is placed, first started and removed
is `ServiceRuns`; its backups are `ServiceOps`

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServiceTurnsMC` (930,678 of them: two changes, one backup or
restore, one release, a delete, and one thing that goes wrong, each at any point) for what must never happen, and of
`ServiceTurnsEndMC` (441,228: the same without the release, with two things that go wrong, and with images that can never be
had) for that too and for what must happen in the end. Held once by hand: the first with two things that go wrong
(3,771,164). Ten broken versions must break: one that stops first and fetches then, one that starts again whenever its answer
differs, one that keeps the turn in memory alone, one that takes what runs to be the newest, one that goes by a look where it
has to ask for a stop, one that leaves an ended service down while the newer image cannot be had, a change that does not look
at what it read, one beside a backup, a word that does not name its turn, and a late word that counts

## What `ServiceTurns` claims

- `OneOnTheData`: there are never two containers on the data.
- `KeepsItsData`: the data goes only once the service was deleted.
- `StartsOnAWholeImage`: nothing starts on an image that is half in place, or on another than it was asked for.
- `StopsWithTheImageHere`: the service is not stopped for a turn before the whole image of it is on the disk.
- `KeepsAnImage`: from then on a whole image is there at every moment, in place or beside it, wherever the agent stops.
- `ExchangesNoneThatRuns`: no image is exchanged under a container.
- `RaisedAlone`: no turn is raised while a backup or a restore is in hand, or for a deleted service.
- `NoChangeIsLost`: a change is made on what was there as it was written, so the newest turn has every change.
- `CutsNoWorkShort`: one that runs is not stopped for a turn while the agent was told of a backup or a restore, or one's
  command runs.
- `StopsOnlyForTheTurn`: one that runs is stopped only for a higher turn than it was started for. So a release restarts none,
  an answer with a lower turn stops none, and no turn stops it twice.
- `NeverOnAnOlderImage`: it is never started on an older image than that of a turn it was started for.
- `SaidToRunOnWhatItRan`, `SaysWhatRuns`: one said to run on a turn has that turn's image and password, or newer.
- `HeardNeverFalls`: an older word that comes late changes nothing: the turn the service is said to run on never goes down.
- `DeletedIsNotStarted`: once a server was told of the delete, no agent asks for a start.
- `RunsOnTheNewest`: once nothing goes wrong any more and the agent knows of turns, the service runs on the newest turn and is
  said to, unless the image of that turn can never be had.
- `RunsAgain`: from then on it runs, also where that image can never be had: one that ended is started on the image there is.
  Only an agent from before the turn can leave no whole image at all, and then there is nothing to start.
- `DeletedIsGone`: from then on a deleted one has no container and no data, for good, with an older agent too.

`must-fail-first` stops the service and has nothing to start it on if the image cannot be had. `must-fail-differs` stops
every database at a release of Weft. `must-fail-memory` has the next agent find turn 0 and stop a service that runs on the
newest. `ServiceTurnsEndMC.must-fail-trusts` has it take what runs for the newest: the old password then stays for good.
`must-fail-looked` finds no container and exchanges the image at once: a start that an earlier agent left comes on half of
it. `must-fail-unread` writes over a change its asker never saw. `must-fail-busy` raises the turn beside a backup.
`must-fail-unnamed` hears "it runs" and takes it to be of the turn there is by then. `must-fail-late` takes the word that
comes last. `ServiceTurnsEndMC.must-fail-waits` waits for an image that never comes, with the database down.

What it asks of the code, each a rule whose loss breaks a claim:

- A change is one step under the service's row: it is refused where the turn is not the one its asker read, where a backup
  or a restore is in hand, and where the service is deleted. It writes the password or image and raises the turn.
- The image is fetched beside the one in use, whole, with a mark that says so and whose it is, **before** the stop. It takes
  its place in one step that brings the mark along. Today's `install` (`bins/agent/src/services/image.rs`) removes the old
  one and writes `image.json` last: an agent stopped in between has no whole image and must fetch again, with the service down.
- An agent told of a higher turn that finds a whole image beside a place that has none stops the service and puts it there
  before it fetches another, also where it is not the newest image. An older agent may have taken the image from under
  a container that runs. With another change since, the next agent may neither fetch over the only whole image nor, going by
  the newest alone, stop the service: it would wait for good. `ServiceTurnsEndMC` found this.
- The agent has the runtime **stop** the service before it exchanges the image or writes the turn, also where a look found no
  container. `Processes` waits for no start, and `Stop` does (`ServiceRuns.md`).
- The turn is written beside the data after the stop and before the start, and only with that turn's image in place.
- It stops one that runs only where the answer has a higher turn than what is written, names no backup or restore, and no
  command runs. An agent that starts ends what is left of a command first, as `ServiceOps` has it. One that began at the
  control plane and that the agent has not heard of waits, as any does, until the service runs again.
- Where the newer image cannot be had, also after the last try (`TRIES`, `bins/agent/src/services/image.rs`), one that ended
  starts on the image that is there with the newest password, and what is written stays. Its word then names the older turn.
- An answer older than what is written starts nothing either. It would start on the old password, with the newest turn written,
  and no answer would ever change that.
- **The server's word has to name the turn that is written, before anything says that a service runs on its newest password
  or image.** No word has one today. One without it, as every older agent's, says that the service runs and not on what: a
  late "running" is otherwise read as of a turn it never had (`must-fail-unnamed`). A higher turn that was heard stays
  (`must-fail-late`). Until a word names it, no answer of the control plane may say that a change has reached the program.

Taken as given: what `ServiceRuns.md` takes as given of the runtime and of one agent at a time; a turn never goes down, also
where the control plane's database is put back from a backup; no answer from before a delete comes after one that named it;
backups do not follow each other without a pause, or the turn waits for good; a server does not go back to an agent from
before the turn.

An agent from before the turn goes by the image alone. It never stops a service for one, and says no turn. Where the container
has ended it looks once, fetches, and exchanges the image with no second look. So a start that an earlier agent left may
bring the service up on the old image meanwhile, and the image goes from under it: `ExchangesNoneThatRuns` and `KeepsAnImage`
are therefore claimed of an agent that knows of turns. The model takes it that such a start has come by the time the image is
fetched. The data is untouched, and the next agent starts the service again for the turn.

Not modelled: whether the service listens, and one that never does; a start again that the runtime makes because a start
asked for earlier comes late and differs; a password that no longer opens; the disk floor (`DiskFloor`); an answer that leaves
the service out (`ServiceRuns`).
