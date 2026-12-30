# 2379: A service's Postgres undoes what a linked app did to keep the others out

Date: 2026-12-30. Status: accepted. Adds to 2050 and 2377.

## Question

`weft`, as whom all linked projects sign in, owns `neondb` and may change settings of its own role. One app can so refuse
every sign-in (`ALLOW_CONNECTIONS false`, `CONNECTION LIMIT 0`, `REVOKE CONNECT`, a library to load that is not there), or let
all in and spoil what they do (`default_transaction_read_only`, `statement_timeout = 1`). It stays after an unlink and a
restart. What undoes it, and which of an app's settings are its own to keep?

## Decision

**The loop that sets the password back (2377) undoes these too**, at each start and within a minute, in the same transaction.
The database takes connections, without a limit, and `weft` may connect.

- **Every setting goes but eleven**, of the role, of the database, and of the role in the database. `search_path` stays, and
  the ten that a restore leaves to the app (2050), which only say how a value is written. **Not a list of settings that do
  harm**: the first one lacked `idle_session_timeout`, as the one of 2050 did. So a harmless one, `work_mem` say, goes as
  well: an app sets it in its own sessions, where it reaches no other project.
- **A setting is taken out of `pg_db_role_setting` itself, not with `RESET`**: Postgres lets `weft` set
  `transaction_read_only` and `transaction_isolation` and then refuses to reset them. One refusal undoes the transaction, so
  one such setting, harmless by itself, would keep the password and all else as the app left it, at every try. **Not a list
  of those to leave out**: the next one Postgres refuses would be missing from it.
- **Any connection limit goes**, not 0 alone: a limit of 1 keeps the others out as well.
- **Where a setting was taken away, the sessions of `weft` end after it**, as each keeps the settings it began with. So does
  one that is only just starting, which Postgres does not list yet: it is found by the lock it has on its database. What
  the loop is about to take away it says before it does, so that a try cut off in between is not forgotten.
- **A try that finds nothing wrong writes nothing and ends no session.** One that fails, or waits for a transaction an app
  left open, is tried again as for the password.
- **Nothing is undone while a restore runs.** It shuts the old database to put the new one in its place. The restore and each
  try lock one file, `weft-first-start-done` in the data folder: a try that does not get the lock is none, and a restore
  waits for the try. The kernel unlocks it with the last process of a restore, so a killed one leaves nothing in the way.
  - **Not a lock in Postgres, nor the name of a session**: an app can take most locks and any name. **Not a mark in a file**:
    a killed restore would leave it. **Not a look at `neondb_new`**: a killed restore leaves that too.

## How it is kept

`specs/tla/ServiceShut.tla`; `crates/adapters/postgres/src/tests_marketplace_shut.rs`, which runs `start.sh` and the restore on
a real Postgres.

## What this leaves

- An app that is still linked can do it again and again, and each time the others' sessions may end. Unlink it.
- A `search_path` that points nowhere stays: a project that names no schema then finds no table. It can set its own.
- A session that began while a setting was there, which the app then took away by itself, keeps it until it ends.
- Nothing says yet whose a session is that is only just starting. A backup that signs in at that very moment ends too, and
  fails and says so.
- The rights to make schemas and temporary tables in the database stay as the app left them: each project, as the owner, can
  give them back.
- A database that an app dropped, and what it does to what is in the database, which all linked projects share.
