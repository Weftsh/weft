# `ServiceOps.tla`

## What it models

Backups and restores of one marketplace service (decision 0214; `crates/domain/src/marketplace/work.rs`, both stores):
people beginning them at any point, each with a number of its own and an end, the service's server reading what it is
asked to run, running it and saying how it ended, the word arriving late or never, its agent dying at any point while the
command goes on, the next agent stopping that (`bins/agent/src/services/work.rs`), a restore's dump fetched before its
command begins, and what a restore that did not end well left being removed (`bins/agent/src/services/restoring.rs`), work past its end being over, and work
that the control plane cannot hand out, or not again, which it ends by itself while the server may run it
(`crates/application/src/marketplace_backups.rs`, `work_to_run`). A service's schedule, which names every minute: two control planes that look for what is
due and take its turn at once or minutes later, a person asking meanwhile, minutes in which nobody looks, and the schedule
changed at any point (`MarketplaceService::take_turn`, both stores). A service that reads its backup only as it starts
(`Anew`, `RestoreBy::StartAnew`): its restore stops it and starts it on a second folder, which takes the first one's place in
two steps once the service listens, with the agent dying at any point (`bins/agent/src/services/starting_anew.rs`):
these steps are in `ServiceFolders.tla`. What is claimed of all of it is in `ServiceOpsClaims.tla`. A person asking at any point for the service to be
deleted, which begins one last backup where a backup may begin (`NewWork::LastBackup`), and an older release of the control
plane beside this one, which ends or begins work and knows of no mark that a delete waits. The steps a service takes
equal the domain's table (a conformance test)

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServiceOpsMC` (225,657 of them: three backups or restores in
any order, in one minute), of `ServiceOpsScheduleMC` (64,716: two of them, over two minutes), and of `ServiceOpsTidyMC`
(15,412: two of them, with an agent that gets to stop and remove what it is to), and of `ServiceOpsLastMC` (47,514: two of
them, any of them the last before a delete; three of them, 1,084,703 states, held once by hand), with every one of them
ending and what is due having its turn. So is every state of `ServiceOpsAnewMC` (24,355: two of them, on a service that
starts anew from its backup). Fifteen naive versions must break: beginning one wherever the service stands, a server's word
that does not say which work it is of, work with no end but that word, a server that goes on past the end it was told, a
look that keeps no mark of the last minute, an agent that keeps in memory alone what it began, one that does not stop
what the one before it left, one that says a backup is done as its command ends, one that begins what it is told beside
what it is asked for no more, a restore that begins its command although its end came while it fetched the dump, one
whose leavings nobody removes, a last backup that deletes the service however it ended, a delete that takes a backup under
way for the last one, a mark that does not say which work it is of, and a restore that removes the old folder before the new
one has its place

## What `ServiceOps` claims

- `NoneReadsHalf`: no backup reads the database while it is part what it was and part what is being restored, so none is
  kept as good that holds half of each.
- `OneAtATime`: a service's server runs one backup or restore on it at a time.
- `RunsOnce`: what a server is asked to run it begins once, however often its agent starts again.
- `FailedIsOver`: once a server said that a backup or a restore failed, nothing of it runs there.
- `CompleteIsKept`: a backup is complete only where its whole dump is in the bucket.
- `RunningIsWhole`: a service said to run, or to be backed up, holds a whole database.
- `PendingIsInHand`: a backup's record is pending only while its work is in hand, so none stays so for good.
- `OneInAMinute`: the schedule begins one backup in a minute at most, whoever looks, and so one for all the minutes nobody
  looked in.
- `CountsFromTheChange`: a schedule that was changed begins nothing for a minute up to the change.
- `BeginsWhatIsDue`, `DueHasItsTurn`: what is due has its turn at some point, and is passed over only where the service does
  not run or has a backup or a restore in hand.
- `HalfGoes`: what a restore that did not end well left beside the database is gone at some point. Checked in
  `ServiceOpsTidyMC` alone, as what it takes for granted makes every other claim of the end cost more.
- `GoneIsBackedUp`: a service that is gone by its last backup has that backup complete, and it began after the delete was
  asked for. This and the four below are checked in `ServiceOpsLastMC` alone.
- `GoneByItsLast`: no other backup deletes a service by its end.
- `GoesOnceComplete`: a last backup that this release keeps as complete deletes the service in that step. An older release
  that hears of it leaves the service there.
- `MarkGoesWithItsWork`: only an older release leaves the mark of a last backup that is over.
- `DeleteEnds`: whoever asked for a delete has a service that is gone, or one that is there and waits no more for it.
- `OneIsWhole`: wherever the agent dies, the names of the folders alone say which holds the data, and that one is there and
  whole. This and the three below are checked in `ServiceOpsAnewMC` alone.
- `OnOneFolder`: the service never runs on both folders, nor on the old one while that is aside.
- `SaidAsItIs`: such a restore is said to be done where its folder took the place, and to have failed where the service has
  the data it had, also by an agent that finds what the one before it did.
- `RunsOnItsData`: whatever became of the restore and its agent, the service runs on one folder again at some point.
- `StepsInTable`: the control plane takes no step but `Transitions`', which equals `crates/domain/src/marketplace/status.rs`'s.
- `WorkEnds`: every backup and restore is over at some point, whatever becomes of its server.

`ServiceOpsMC.must-fail-unruled.cfg` is what the foundation shipped (a status written over whichever was there): a second
backup takes the place of the first, whose record stays pending for good. In `ServiceOpsMC.must-fail-unnamed.cfg` a
server says "it is done" and not what is, and a word on work that is over ends the work in hand.
`ServiceOpsMC.must-fail-endless.cfg` waits for the server's word alone: it dies, and the service is `backing_up` for good.
`ServiceOpsMC.must-fail-outlives.cfg` has the server go on past the end it was told, and the next restore writes beside the
last: the server's side of the bargain, which `crates/adapters/runc/src/service_commands.rs` keeps (decision 2063) and its
tests hold it to.
`ServiceOpsMC.must-fail-forgets.cfg` is an agent that restarted and begins the same backup again: it writes which one it begins
in the service's folder first. In `ServiceOpsMC.must-fail-leaves.cfg` it says that the backup failed while its command still
runs, and in `ServiceOpsMC.must-fail-hasty.cfg` a backup is complete and the bucket never took its dump. The agent's tests of
all three, and of the end, are in `bins/agent/src/services/work_tests.rs`. A backup whose end was not heard before the agent
restarted is said to have failed (`Admit`), also where its dump is in the bucket.
`GiveUp` is the control plane's own step: the bucket's key opens no more, or the backup's record does not say its size and
SHA-256, so the work ends as failed with why. The server may have been told of it before that and run it by now.
`ServiceOpsMC.must-fail-beside.cfg` is an agent that then begins the next beside it: it stops the first before
(`a_command_whose_work_is_no_longer_asked_for_is_stopped_before_the_next_begins`), and its word on that one comes too late.
In `ServiceOpsMC.must-fail-late.cfg` a restore's end comes while its dump is on its way, which nothing stops, and then its
command runs beside the next work's: `Command` in `work.rs` is where the two agree that it never begins
(`a_restore_whose_end_came_while_its_dump_was_on_its_way_never_begins`). In `ServiceOpsTidyMC.must-fail-untidied.cfg` what it left
stays (`bins/agent/src/services/restoring_tests.rs`). That the new data takes the old one's place in one step is the
template's own promise (`RestoreBy::Run`), which its tests hold on a real Postgres.
`ServiceOpsScheduleMC.must-fail-unmarked.cfg` goes by the clock alone: a backup over within its minute is begun again by the other
control plane.
In `ServiceOpsLastMC.must-fail-any-end.cfg` a last backup that failed deletes the service. In
`ServiceOpsLastMC.must-fail-adopts.cfg` a delete takes the backup under way for its last, which may have read the database
before the last thing was written to it. In `ServiceOpsLastMC.must-fail-lingers.cfg` the mark only says that a delete waits:
an older release ends the last backup and leaves the mark, and the next backup deletes the service. So the mark names its
work, `ServiceWork::last` is part of that work in the code, and a store that reads a mark of other work reads none
(`a_mark_an_older_release_left_behind_deletes_nothing`).
In `ServiceOpsAnewMC.must-fail-removes.cfg` the old folder is removed right before the new one gets its name, as an image's
filesystem is replaced, and an agent that dies in between leaves no `data`. The next one would go on with an empty one
(`the_old_folder_is_put_aside_and_not_removed_before_the_new_one_has_its_place`). Nothing in the runtime ends such a restore
whose agent died: the service runs on the new folder, with nobody sent to it, until the next agent stops it, so `Lapse` leaves
it there.
Not modelled: a schedule that names some minutes and not others, which asks for less; what the server
reads of its bucket, whose dumps it checks against the digest the record holds, and a delete with no last backup, which ends
all of it in one step, as `ServiceRuns` has it with what the service's server removes then.
