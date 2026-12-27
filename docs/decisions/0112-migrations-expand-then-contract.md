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
- **A new migration takes the number of its issue**, or of its pull request when there is no issue (changed 25 December
  2026): `0317_processor_kinds.sql`. GitHub gives each number once, so two open pull requests never want the same one.
  Each used to take the next number after `main`'s last, and #432, #436 and #438, open at once, all took 0115.
  - One change has one migration file.
  - 0001 to 0135 were numbered in a row and keep their names. The lint refuses one of them missing, a number that is
    there twice, and one from 0136 to 0199, so that nobody goes on counting.
  - **A start runs every migration the database does not have**, lowest number first, under one lock and in one
    transaction. It used to run those above the highest applied, and would have skipped 0299 for good where 0317 ran
    first.
  - So a live database runs them in the order they were merged, and an empty one in the order of their numbers. A
    migration that needs another with a higher number fails every Postgres test on its branch, as those begin with an
    empty database. It then takes its pull request's number, which is higher.
  - That test sees nothing where a statement passes whatever is there. `DROP INDEX IF EXISTS x`, merged after the
    migration with a higher number that makes `x`, does nothing in an empty database and drops it in a live one. So the
    lint refuses `IF EXISTS`, `IF NOT EXISTS` and `CREATE OR REPLACE` past 0135, in a contract migration too.
  - Two that each replace the same constraint would leave the one that ran last, and each passes alone. So the merger
    (`tools/factory/merge.py`) merges no pull request with a new migration while `main` has one that its CI did not see:
    it merges `main` in first, and CI runs the two together. Whoever does that keeps what the first allows.
- **Nobody lists them** (changed 25 December 2026): `crates/adapters/postgres/build.rs` makes the list from the files,
  so a file that is there runs, under its own number.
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
numbering, the conditional statements and the edit check, and hold the repo's own migrations to it; taking 0022's
entry out makes that test fail on its unique index. By hand, an edited `0003_revision_warnings.sql` stopped `cargo
xtask affected` at once: "is edited, but origin/main has it".
