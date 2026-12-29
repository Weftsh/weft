# 2050: A service's Postgres is dumped by a role of its own, and nothing a linked app may set stops that or a restore

Date: 2026-12-29. Status: accepted. Adds to 0214.

## Question

Every linked app signs in as `weft`, which owns the database and is no superuser. The issue had the dump made as `weft` too.
Postgres lets `weft` change settings of its own role and database, and hide a table's rows from its owner. Each of these then
stopped the next dump or restore. Who dumps, and what may an app that was taken over leave behind?

## Decision

**A role of its own dumps: `weft_dump`.** It is no superuser, has no password (so only the container's own socket lets it in)
and reads every row: `BYPASSRLS`, in `weft` and in `pg_read_all_data`. A table with `FORCE ROW LEVEL SECURITY`, the usual way
to keep an app's own customers apart, could not be dumped as `weft` at all.

- **Not `pg_dump --enable-row-security`**: it leaves out the rows a policy hides, and says nothing.
- **Not as `postgres`**: what is in the database is the app's, and a superuser that reads it is one fault in `pg_dump` away
  from running programs in the container.
- **The restore stays `weft`'s**, so that all it runs from a dump runs with the app's own rights.

**No setting of the app reaches the session that dumps or the one that restores.** Postgres looks for a setting first at the
role in that database, then at the role, then at the database. So the server's own value of every setting a user may set is
put one step before all that `weft` can write: on the role `weft_dump`, once, at the first start; and on `weft` in the new,
empty database for as long as it is filled. The server names the settings itself (`pg_settings`), so a newer major's are in
it too. The app's own are not wiped: many set a `search_path` on the role.

- **Not a list of the settings that do harm** in `PGOPTIONS`. That was tried first. A sweep of 614 values gave the list, and
  it still lacked `idle_session_timeout`, which ends a dump or a restore on a busy machine only, `client_encoding`, which
  stops a dump only when a letter in the data is outside it, and `array_nulls`, with which a NULL in an array came back as
  the text `NULL` and nothing said so. What one try does not show, the next app finds.
- `role` is named, as Postgres shows it in no list. `session_authorization` is not either, and does no harm: Postgres refuses
  it to these roles and goes on.

**What is no setting is ended or cleared by name**: `IS_TEMPLATE`, a transaction left open with a change to the database, and
a large object the app has taken from itself, which `weft_dump` reads with `lo_compat_privileges`.

`tests_marketplace_service.rs` in `weft-adapter-postgres` has the app set every setting it may, and holds that neither
session has one of them.

## What stays as it is

- An app can still shut everyone but a superuser out of its database (`ALLOW_CONNECTIONS false`, `CONNECTION LIMIT 0`), itself
  too. The backup then fails and says so. A restore works, and ends it.
- A materialized view over a table with a forced policy is filled again with the rows `weft` sees, as its own refresh does.
- An app that keeps a table locked holds a dump up for as long, as it would any reader. What runs the dump gives it an end.
- An app that is signed in during a restore can still get in its way, by ending its session or taking every connection. What
  runs the restore keeps the app out meanwhile.
