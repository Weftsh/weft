//! Every column the control plane keeps bytes in is one a change of `WEFT_SECRET_KEY` seals again, or is known to hold
//! nothing sealed. A sealed column the change does not know of (decision 0176) is found out too late: `weft secret-key
//! status` says nothing is left, the operator drops the old key, and what the column holds opens for nobody. Migration
//! 0089 had added two.

use std::collections::BTreeSet;
use std::path::Path;

use crate::scan::strip_sql_comments;

/// Where every sealed column is read a page at a time and written again: `SealedValues` on Postgres.
const RESEALS: &str = "crates/adapters/postgres/src/sealed.rs";

/// Columns of bytes that hold nothing sealed, each with why.
const PLAIN: &[(&str, &str, &str)] =
    &[("uploads", "archive", "a folder on its way to its build, held only for a team with no bucket (0096)")];

pub(super) fn shape(root: &Path) -> Vec<String> {
    let dir = root.join(crate::migrations::DIR);
    let mut names: Vec<_> =
        std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).collect();
    names.sort();
    let migrations: Vec<String> =
        names.iter().filter_map(|path| std::fs::read_to_string(path).ok()).collect();
    unknown(&migrations.join("\n"), &std::fs::read_to_string(root.join(RESEALS)).unwrap_or_default())
}

/// Each column of bytes `migrations` leaves in the database that `reseals` neither reads nor writes again, and `PLAIN`
/// does not name.
fn unknown(migrations: &str, reseals: &str) -> Vec<String> {
    let reseals = reseals.split_whitespace().collect::<Vec<_>>().join(" ");
    columns_of_bytes(migrations)
        .into_iter()
        .filter(|(table, column)| !PLAIN.iter().any(|(t, c, _)| t == table && c == column))
        .filter(|(table, column)| {
            let written = reseals.contains(&format!("UPDATE {table} SET {column} = "));
            !(written && reseals.contains(&format!("FROM {table} ")))
        })
        .map(|(table, column)| {
            format!(
                "{table}.{column} holds bytes a change of WEFT_SECRET_KEY does not seal again, so once the old key is \
                 gone nobody opens them: give them a `SealedKind` and a page and a reseal in {RESEALS} (decision \
                 0176), or, if nothing in it is ever sealed, say why in xtask/src/security/sealed_columns.rs"
            )
        })
        .collect()
}

/// The `bytea` columns of the tables no later statement drops, as (table, column).
fn columns_of_bytes(migrations: &str) -> BTreeSet<(String, String)> {
    let mut found: BTreeSet<(String, String)> = BTreeSet::new();
    for statement in strip_sql_comments(migrations).to_ascii_lowercase().split(';') {
        let words: Vec<&str> = statement
            .split(|c: char| c.is_whitespace() || c == '(' || c == ',' || c == ')')
            .filter(|word| !word.is_empty() && !["if", "not", "exists", "only", "column"].contains(word))
            .collect();
        let table =
            |at: usize| words.get(at).map(|name| name.trim_matches('"').to_owned()).unwrap_or_default();
        let named = table(2);
        match words.get(..2) {
            Some(["drop", "table"]) => found.retain(|(table, _)| *table != named),
            Some(["create" | "alter", "table"]) => {
                let dropped = |column: &str| words.windows(2).any(|pair| *pair == ["drop", column]);
                found.retain(|(table, column)| *table != named || !dropped(column));
                let columns = words.windows(2).filter_map(|pair| match pair {
                    [column, "bytea"] => Some((named.clone(), column.trim_matches('"').to_owned())),
                    _ => None,
                });
                found.extend(columns);
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Migration 0089's two columns, as `main` had them, beside one the change of the key knew of.
    const MIGRATIONS: &str = "CREATE TABLE env_vars (\n    name text, -- its bytea; none\n    sealed bytea NOT NULL\n);\n\
        CREATE TABLE marketplace_services (\n    id text PRIMARY KEY,\n    sealed_password bytea NOT NULL,\n    detail text\n);\n\
        CREATE TABLE marketplace_backup_config (service text, sealed_secret bytea NOT NULL);\n\
        CREATE TABLE uploads (archive bytea);";
    const RESEALS: &str = "\"SELECT name, sealed FROM env_vars \\\n         ORDER BY name\" \"UPDATE env_vars SET sealed = $5 WHERE\"";

    #[test]
    fn refuses_a_column_of_bytes_a_change_of_the_key_does_not_seal_again() {
        let found = unknown(MIGRATIONS, RESEALS);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].starts_with("marketplace_backup_config.sealed_secret "), "{found:?}");
        assert!(found[1].starts_with("marketplace_services.sealed_password "), "{found:?}");
        // Read but never written again is not sealed again.
        let read = format!("{RESEALS} \"SELECT id, sealed_password FROM marketplace_services WHERE\"");
        assert_eq!(unknown(MIGRATIONS, &read).len(), 2);
        let both = format!("{read} \"UPDATE marketplace_services SET sealed_password = $3 WHERE\"");
        assert_eq!(unknown(MIGRATIONS, &both).len(), 1);
    }

    #[test]
    fn reads_an_added_column_and_forgets_a_dropped_one() {
        let added = "ALTER TABLE teams ADD COLUMN IF NOT EXISTS sealed_note bytea;";
        assert_eq!(unknown(added, "").len(), 1);
        let after_a_string = "CREATE TABLE teams (note text DEFAULT '--', sealed_note bytea);";
        assert_eq!(unknown(after_a_string, "").len(), 1);
        for dropped in ["DROP TABLE IF EXISTS teams;", "ALTER TABLE teams DROP COLUMN IF EXISTS sealed_note;"]
        {
            assert_eq!(unknown(&format!("{added}\n{dropped}"), ""), Vec::<String>::new(), "{dropped}");
        }
    }
}
