# 0112: The migration lint

Date: 2026-12-07. Status: accepted.

## Question

The PRD's "Quality gates" ask for a migration lint, and this repo's rules say migrations "expand, then contract". A
rollout runs two releases of the control plane against one database for a while (the old one still serving while
the new one starts, or a rollback to the old one), so a migration that drops, renames or narrows something the old
release reads or writes breaks it mid-rollout. And sqlx keeps a checksum of every migration a database has run and
refuses to start against one whose file has changed since. What does the lint hold, and where does it run?

## Decision

- **A migration only widens what the release before it may do**, unless it says it is a contract step. `cargo xtask
  check` (`xtask/src/migrations.rs`) reads every file in `crates/adapters/postgres/migrations` and refuses a
  statement that:
  - drops a table, view, type or schema, or a column;
  - renames anything;
  - changes a column's type;
  - makes a column required (`SET NOT NULL`), or adds one that is required with no default;
  - empties a table (`TRUNCATE`);
  - adds a constraint to an existing table (one that replaces a constraint of the same name the migration dropped,
    or that comes with the columns it constrains, is allowed: the repo's own migrations widen checks that way);
  - makes rows unique on an existing table's existing columns.

  Such a statement belongs in a later migration that says `-- contract: <the release that stopped needing it>`.
  The lint cannot tell whether that release is out everywhere; the comment makes whoever writes it say so, and a
  reviewer reads it.
- **A migration says first what it is for**: its first line is a `--` comment.
- **Migrations are numbered `NNNN_words.sql` from 0001**, with none missing and none twice.
- **Each is listed in `migrate.rs` under its file's own number and words** (changed 22 December 2026). A migration
  runs when its number is past the highest applied, so one renamed to 0090 and still listed as 114 would have kept
  migrations 90 to 113 from ever running. The control plane's own tests said so, in CI; the lint does in seconds.
- **A migration the base has is never edited or removed.** `cargo xtask affected` and CI (which run the gates on
  what changed since a base) refuse a migration that is changed or gone since that base, before any gate runs.
- **Migrations from before the lint are not edited to suit it**: they are in databases already. The one it would
  refuse, 0022's unique index on project names, is listed in the lint with why it was safe (every release before it
  already refused a second project of the same name).

## Consequences

- The static checks take no longer: they read 60 small files.
- A contract migration is a deliberate, visible step, never a side effect of a feature's migration.

## Where it stands

Built. The lint's tests try each refused statement, the widening patterns the repo uses, the contract comment, the
numbering and the edit check, and hold the repo's own migrations to it; taking 0022's entry out makes that test
fail on its unique index. By hand, an edited `0003_revision_warnings.sql` stopped `cargo xtask affected` at once:
"is edited, but origin/main has it".
