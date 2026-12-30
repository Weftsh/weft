# `ServicePassword.tla`

## What it models

The password of the role `weft` in the Postgres of one service (decision 2377; `START` and `KEEP_PASSWORD` in
`crates/domain/src/marketplace/postgres.rs`), which every linked project signs in as. A linked app changes it or takes it
away, at once or in a transaction it leaves open and later commits or undoes, and is unlinked at any moment, which ends its
sessions. Beside Postgres a loop looks whether Postgres still keeps what the loop wrote last, writes the password of
`DATABASE_URL` where it does not, and reads what is kept then. Between any two of those steps the app may act, the try may
fail, or fail after it was committed, and the service may stop, after which the loop knows nothing of what it wrote

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServicePasswordMC` (1,704 of them: three changes by the app, two
tries that fail by themselves, two stops). Four broken versions must break: setting it back at a start alone, reading what
is kept after the transaction ended, no other try after one that failed, and a failure that Postgres hears of

## What `ServicePassword` claims

- `LeadsInOnceTheAppIsGone`: once the app is unlinked, the password in `DATABASE_URL` leads in again, and goes on doing so.
- `LeadsInOnceTheAppIsQuiet`: so it does with the app still linked, once it changes nothing more and has no transaction open.
- `OnlyTheAppTakesItAway`: once the app is gone, the password only ever becomes the one in `DATABASE_URL`.
- `KnowsOnlyItsOwn`: the loop never takes a password of the app's for the one it wrote.
- `NoTryEndsPostgres`: no try, failed or not, makes Postgres start anew.

`ServicePasswordMC.must-fail-start.cfg` writes at a start alone: a change after it stays. `ServicePasswordMC.must-fail-later.cfg`
reads what Postgres keeps once its transaction has ended: a change of the app's in between is remembered as its own, and is
never set back. `ServicePasswordMC.must-fail-ends.cfg` has no other try after one that failed: the app holds the role's row
until the try gives up, and is then unlinked. `ServicePasswordMC.must-fail-exits.cfg` ends the loop with the error of a try,
which Postgres, its parent, takes for a crash.

Taken as given: Postgres lets one transaction at a time change the role's row, and one that waited fails where the other was
committed; a try is not refused for ever once the app is gone. Not modelled: how long anything takes (a look every 30 seconds
and a try of 10 at most, held by a test in `weft-domain`), and a second linked app, which does nothing the first cannot.
