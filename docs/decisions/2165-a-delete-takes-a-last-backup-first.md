# 2165: Deleting a service takes a last backup first

Date: 2026-12-30. Status: accepted. Changes point 4 of 2051 and what 0214 says of deleting.

## Question

A delete removed a service's data at once and left the backups there were. What was written since the newest of them was
gone, by one command, by one call of an agent, or by a button. When does a database that somebody deletes really go?

## Decision

**Once one last backup of it is complete, and not at all if that backup fails.** It is so for whoever asks: the CLI, the API,
MCP and the dashboard all call `marketplace.delete`.

- **The delete begins the backup and answers 202**, `deleted` false, with `last_backup`: its id, its bucket and its object.
  Until it is complete the service runs on with its links, its variables and its data, and says that it waits.
- **The word of the service's own server that the backup is complete deletes the service**, in the step that keeps the
  backup as complete, and no other word does. Then its variables go, its projects are deployed again, and its server is told
  to remove it.
- **If it fails, takes longer than it may (six hours), or cannot be handed out**, as its bucket's key no longer opens, the
  service stays, and `weft marketplace show` says why. Whoever still wants it gone asks again.
- **Only a backup that begins after the delete was asked for counts.** One under way may have read the database before the
  last thing was written, so a delete is refused during any other backup or a restore.
- **Asked again meanwhile, it answers with the same backup.** That goes on as it was first asked for: a later
  `--no-redeploy` changes nothing.
- **`--without-backup` deletes at once**, also while a last backup is under way, and says what is lost. It is the only way
  to delete a service that has run and cannot be backed up: it has no bucket, is stopped or failed, or its server is offline.
- **A service that never ran is deleted at once.** The store judges that as it deletes, so one that started a moment
  before is backed up, or refused.
- **The activity log has two entries**: that the last backup was begun, by whoever asked, and what became of the service, by
  Weft. A project that could not be deployed again then has one too, with why (0109): no request is there to answer.
- **What apps write while the backup is made may not be in it.** They reach the service until it is gone. The operation's
  summary says so.

A control plane that stops loses none of this: all of it is in the database, and another goes on. One that stops right after
the service went may lose the deploys, as after any change of a variable.

## How it is kept

`specs/tla/ServiceOps.tla` (`ServiceOpsLastMC`): `GoneIsBackedUp`, `GoneByItsLast` and `DeleteEnds`. The stores' tests hold
the step that deletes, those in `marketplace_last_backup_tests.rs` each step from the request to either end, and those in
`agent_services_last_backup_tests.rs` the routes.

## Not chosen

- **Waiting for the backup in the request**: it may take hours, and a connection that breaks would leave nobody knowing.
- **Taking the newest backup, if it is recent**: how recent is enough is not Weft's to say of somebody's database.
- **Shutting the apps out while the last backup is made**: a backup that fails would have stopped them for nothing. Who wants
  nothing lost stops the apps first.
- **Deleting it when the backup failed often enough**: the reason it fails is a reason to keep the data.
- **A command that calls the delete off**: the service is still there for an unlink, a backup or a restore once the last
  backup has ended, and nobody has asked for one.
- **Keeping the data for some days after the delete**: 2051 has why.
