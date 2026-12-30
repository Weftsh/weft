# `ServicePassword.tla`

## What it models

The password of the role `weft` in the Postgres of one service (decision 2377; `START` and `KEEP_PASSWORD` in
`crates/domain/src/marketplace/postgres.rs`), which every linked project signs in as. A linked app changes it or takes
it away as often as it likes, at once or in a transaction it leaves open and later commits or undoes, or never ends. It
is unlinked at any moment: it then opens no new session, and the one it has goes on, as Postgres does with a statement
whose client is gone. Beside Postgres a loop looks whether Postgres still keeps what the loop wrote last. Where it does
not, it ends the app's session, writes the password of `DATABASE_URL`, and reads what is kept then. Its first try after
a start ends no session, and the next one does only where the app was in that one's way. Between any two of those steps the app may act, the try may fail, or fail after it was
committed, and the service may stop, after which the loop knows nothing of what it wrote

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServicePasswordMC` (2,484 of them: two tries that fail by
themselves, two stops, and no bound on what the app does). Seven broken versions must break: setting it back at a start
alone, reading what is kept after the transaction ended, no other try after one that failed, a failure that Postgres
hears of, ending no session, not remembering that the app was in the way of the first try after a start, and holding
every failure against the app

## What `ServicePassword` claims

- `LeadsInOnceTheAppIsGone`: once the app is unlinked, the password in `DATABASE_URL` leads in again, and goes on doing so,
  whatever the app left running.
- `LeadsInOnceTheAppIsQuiet`: so it does with the app still linked, once it begins and commits no change more, also with a
  transaction left open.
- `OnlyTheAppTakesItAway`: while the app has no session, the password only ever becomes the one in `DATABASE_URL`.
- `KnowsOnlyItsOwn`: the loop never takes a password of the app's for the one it wrote.
- `EndsNoneForNothing`: the loop ends sessions only where the app changed the password, or began to, since the service
  started or the loop last wrote.
- `NoTryEndsPostgres`: no try, failed or not, makes Postgres start anew.

`ServicePasswordMC.must-fail-start.cfg` writes at a start alone: a change after it stays.
`ServicePasswordMC.must-fail-later.cfg` reads what Postgres keeps once its transaction has ended: a change of the app's
in between is remembered as its own, and is never set back. `ServicePasswordMC.must-fail-ends.cfg` has no other try
after one that failed. `ServicePasswordMC.must-fail-exits.cfg` ends the loop with the error of a try, which Postgres,
its parent, takes for a crash. `ServicePasswordMC.must-fail-spares.cfg` ends no session: an app that was unlinked goes
on changing the password, or holds the role's row for ever. `ServicePasswordMC.must-fail-forgets.cfg` takes each try for
the first after a start until one succeeds: an app that took the row before the first is never ended.
`ServicePasswordMC.must-fail-blames.cfg` takes a try that was cut off for one an app was in the way of: the next one ends
sessions though no app did anything, as it did where the first start's own server was stopped under it.

Taken as given: Postgres lets one transaction at a time change the role's row, and one that waited fails where the other
was committed; a session that is told to end does; a try is not refused for ever once the app is gone. Not modelled: how
long anything takes (a look every 30 seconds and a try of 10 at most, held by a test in `weft-domain`), a second linked
app, which does nothing the first cannot, a restore, during which the loop
makes no try (`ServiceShut.tla`), and what an app
left in the database itself (decision 2377).
