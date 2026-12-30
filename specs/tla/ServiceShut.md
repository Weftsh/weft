# `ServiceShut.tla`

## What it models

What a linked app may do to the database of one service, or to the role `weft` all linked projects share, and what undoes
it (decision 2379; `KEEP_PASSWORD` and `RESTORE` in `crates/domain/src/marketplace/postgres.rs`). The app shuts the database
in two ways, one that a restore lifts and one that it carries over, or sets one of two settings, as often as it likes, at
once or in a transaction it leaves open. It is unlinked at any moment, and the session it has goes on. Another project
signs in and out, and has the settings there were when its session began, a moment before Postgres lists it. The loop
beside Postgres looks what is wrong, ends the sessions there are where it wrote before, undoes what it found, and ends the
sessions again where a setting was among it. A restore opens the database, reads the dump, shuts the database, and puts
the new one in its place. It may be killed at any of these steps, with the statement that shuts the database still to
come. Between any two steps the app may act, a try may be cut off, before or after it was committed, and the service may stop

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServiceShutMC` (446,518 of them: one try cut off, one stop, two
restores, and no bound on what the app does). Eight broken versions must break: a loop that asks for no lock, one that only
asks whether a restore runs, one that goes by a mark, one that takes an app's session for a restore, one that ends sessions
only before it writes, one that ends only those Postgres lists, one that forgets what it was about to take away, and one
that ends them in every try

## What `ServiceShut` claims

- `NobodyInBeforeItIsInPlace`: from when a restore has shut the database until the new one is in its place, it stays shut and
  no other project is in.
- `NothingSetBackDuringARestore`: no try is under way while a restore is.
- `EndsNoneForNothing`: the loop ends sessions only where an app, or a restore that was killed, did something to the
  database or the role.
- `WholeOnceTheAppIsGone`: once the app is unlinked, nothing it did is left and no session has a setting of its, and that
  stays so, whatever it left running and whatever became of a restore.
- `WholeOnceTheAppIsQuiet`: so it is with the app still linked, once it begins and commits no change more.

`ServiceShutMC.must-fail-opens.cfg` asks for no lock, and opens the database a restore has shut.
`ServiceShutMC.must-fail-asks.cfg` looks for a restore as a try begins and holds nothing: one begins after that, and has the
database opened under it. `ServiceShutMC.must-fail-marks.cfg` goes by a mark a restore takes away at its end: a killed one
leaves it, and nothing is ever undone again. `ServiceShutMC.must-fail-named.cfg` takes an app's session for a restore: one
that never ends keeps everything as the app left it. `ServiceShutMC.must-fail-before.cfg` ends the sessions before it takes
a setting away: another project comes back in between and keeps it. `ServiceShutMC.must-fail-listed.cfg` ends those that
Postgres lists: one that has read the setting and is not listed yet keeps it. `ServiceShutMC.must-fail-forgets.cfg` does not
know after a first try that was cut off, once committed, that a setting was there: nothing is wrong any more, and the
sessions that have it go on. `ServiceShutMC.must-fail-blames.cfg` ends sessions in the first try after a start as well.

Taken as given: the kernel lets a lock on a file go with the last process that has it; Postgres lists a session, or shows
its lock on the database, from before it reads its settings; a session that is told to end does; what runs a restore lets no
app in anew meanwhile. Not modelled: how long anything takes, the password (`ServicePassword.tla`), a setting that the app
takes away itself while another project's session has it, a second command beside a restore, of which the agent runs one at
a time (`ServiceOps.tla`), and what the app does in the database itself.
