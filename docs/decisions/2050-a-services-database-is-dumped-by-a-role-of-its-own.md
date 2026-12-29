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

**Both commands set, or end, what `weft` may have changed**: `local_preload_libraries`, `default_transaction_read_only`, `role`,
`IS_TEMPLATE`, and a transaction left open with a change to the database. The app's own settings are not wiped: many set a
`search_path` on the role.

**How the list was found**: each setting `pg_settings` calls `user` or `backend`, at its ends or each of its words, set on the
role and then on the database, 614 in all, with a dump and a restore after each, on Postgres 16. A newer major gets the
same try before it is in the catalog. `tests_marketplace_service.rs` in `weft-adapter-postgres` holds those that mattered.

## What stays as it is

- An app can still shut everyone but a superuser out of its database (`ALLOW_CONNECTIONS false`, `CONNECTION LIMIT 0`), itself
  too. The backup then fails and says so. A restore works, and ends it.
- A materialized view over a table with a forced policy is filled again with the rows `weft` sees, as its own refresh does.
