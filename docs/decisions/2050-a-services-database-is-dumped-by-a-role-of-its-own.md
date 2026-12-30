# 2050: A service's Postgres is dumped by a role of its own, and a restore changes only its data

Date: 2026-12-29. Status: accepted. Adds to 0214.

## Question

Every linked app signs in as `weft`, which owns the database and is no superuser. Postgres lets it change settings of its own
role and database, and hide a table's rows from its owner. Each then stopped a dump or a restore, or was lost in one. Who
dumps, what may an app that was taken over leave behind, and what is the same after a restore?

## Decision

**A role of its own dumps: `weft_dump`.** No superuser, no password (only the container's own socket lets it in), and it reads
every row: `BYPASSRLS`, in `weft` and `pg_read_all_data`. `weft` cannot dump a table with `FORCE ROW LEVEL SECURITY`.

- **Not `--enable-row-security`**, which leaves out hidden rows and says nothing. **Not as `postgres`**: a superuser that
  reads the app's data is one fault in `pg_dump` away from running programs. **The restore stays `weft`'s**, so that all it
  runs from a dump has the app's own rights.

**No setting of the app that changes how data is read reaches a dump or a restore.** Postgres looks first at the role in that
database, then at the role, then at the database. So the server's own value of every setting a user may set (`pg_settings`
names them) is put first: on `weft_dump`, once; and on `weft` in the new database while it is filled.

- **Not a list of settings that do harm.** A sweep of 614 values gave one, and it still lacked `idle_session_timeout`,
  `client_encoding` and `array_nulls`, with which a NULL in an array came back as the text `NULL`.
- `role` is named, as it is in no list. `session_authorization` does no harm.
- **Ten are left to the app in a restore**, as they only say how a value is written: `DateStyle`, `TimeZone` and those beside
  them in the script. A dump holds no rows of a materialized view: the restore fills it, and with the server's time zone a
  day in it was another day. `lc_monetary` is not one of them, as a sum of money is read by it.
- **Materialized views are filled last, in a session of their own**: a setting may name what only the dump brings.

**After a restore the database differs from before only in its data.** What Postgres keeps beside a database is in no dump, so
the swap carries it over from the old one: its settings, connection limit, `IS_TEMPLATE`, comment and rights. The list is
whole as it is Postgres's own, what `pg_dump --create` writes of a database, and a test compares that before and after.

- **Not the settings as the dump's time had them**: a restore is for data. **Not the settings alone**: the rights would have
  been the next loss. Their rows are moved in the catalog, as Postgres has no function that writes one as a statement.

`IS_TEMPLATE`, a transaction left open, and a large object the app took from itself are dealt with by name. All of it is held
by `tests_marketplace_service.rs` in `weft-adapter-postgres`.

## What stays as it is

- An app can shut itself and `weft_dump` out of its database. The backup then fails and says so, until the service opens it
  again, within a minute (decision 2379). A restore works: it ends `ALLOW_CONNECTIONS false`, which looks like what a killed
  restore leaves, and carries `CONNECTION LIMIT 0` and every setting over. The service undoes those once it has ended.
- A database that the app dropped comes back with none of what was kept beside it.
- `money` as text in a materialized view has the server's currency until the app refreshes it.
- A materialized view over a forced policy gets the rows `weft` sees, as in its own refresh.
- An app that keeps a table locked holds a dump up. What runs the dump gives it an end.
- An app signed in during a restore can still get in its way. What runs the restore keeps it out meanwhile.
