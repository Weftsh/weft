# `ServiceOps.tla`

## What it models

Backups and restores of one marketplace service (decision 0214; `crates/domain/src/marketplace/work.rs`, both stores):
people beginning them at any point, each with a number of its own and an end, the service's server reading what it is
asked to run, running it and saying how it ended, the word arriving late or never, the server dying at any point, and
work past its end being over. The steps a service takes equal the domain's table (a conformance test)

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServiceOpsMC` (1,628 of them: three backups or restores in
any order), with every one of them ending. Four naive versions must break: beginning one wherever the service stands, a
server's word that does not say which work it is of, work with no end but that word, and a server that goes on past the
end it was told

## What `ServiceOps` claims

- `NoneReadsHalf`: no backup reads the database while it is part what it was and part what is being restored, so none is
  kept as good that holds half of each.
- `OneAtATime`: a service's server runs one backup or restore on it at a time.
- `RunningIsWhole`: a service said to run, or to be backed up, holds a whole database.
- `PendingIsInHand`: a backup's record is pending only while its work is in hand, so none stays so for good.
- `StepsInTable`: the control plane takes no step but `Transitions`', which equals `crates/domain/src/marketplace/status.rs`'s.
- `WorkEnds`: every backup and restore is over at some point, whatever becomes of its server.

`ServiceOpsMC.must-fail-unruled.cfg` is what the foundation shipped (a status written over whichever was there): a second
backup takes the place of the first, whose record stays pending for good. In `ServiceOpsMC.must-fail-unnamed.cfg` a
server says "it is done" and not what is, and a word on work that is over ends the work in hand.
`ServiceOpsMC.must-fail-endless.cfg` waits for the server's word alone: it dies, and the service is `backing_up` for good.
`ServiceOpsMC.must-fail-outlives.cfg` has the server go on past the end it was told, and the next restore writes beside the
last: the server's side of the bargain, which the runtime that is to run these must keep. Not modelled: what the server
reads of its bucket, whose dumps it checks against the digest the record holds, and deleting the service, which ends all
of it.
