//! The migration lint (decision 0112): the control plane's migrations expand, then contract. A release's migration
//! leaves everything the release before it reads and writes as it was, because both run against one database while
//! a rollout is under way; what the old release needed goes in a later migration that says, in a `-- contract:`
//! comment, which release stopped needing it. And a migration `main` already has is never edited or removed:
//! every database that ran it keeps its checksum, and sqlx refuses to start against one whose file changed.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::scan::strip_sql_comments;

/// Where the control plane's migrations are.
pub(crate) const DIR: &str = "crates/adapters/postgres/migrations";

/// The last migration of those numbered one after the other, which all took the next number. It stays what it is.
const LAST_IN_A_ROW: u32 = 135;
/// Where the numbers of issues begin for a migration. One between the two is somebody who went on counting.
const FIRST_OF_AN_ISSUE: u32 = 200;

const TAKES: &str = "a new migration takes the number of its issue, or of its pull request (decision 0112), so that two \
                     open pull requests never take the same one";

/// Migrations written before this lint that it would refuse, each with why it was safe. They are in databases
/// already, so they are never edited to say so themselves.
const BEFORE_THE_LINT: &[(&str, &str)] = &[(
    "0022_teams.sql",
    "project names were already unique: every release before it refused a second project of the same name",
)];

const AT: &str = "migrations expand, then contract: keep what the release before reads and writes, and change it in a \
                  later migration that says `-- contract: <the release that stopped needing it>`";

/// Words with which a statement passes whatever is there, and does something else where that differs.
const EITHER_WAY: [&str; 3] = ["IF EXISTS", "IF NOT EXISTS", "CREATE OR REPLACE"];

/// What is wrong with the migrations in `DIR`: their names and numbers, a first line that says why, and any
/// statement that narrows what the release before may do, outside a contract migration.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let entries = match std::fs::read_dir(root.join(DIR)) {
        Ok(entries) => entries,
        Err(error) => return vec![format!("{DIR} cannot be read: {error}")],
    };
    let mut files = Vec::new();
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        match std::fs::read_to_string(entry.path()) {
            Ok(text) => files.push((name, text)),
            Err(error) => found.push(format!("{DIR}/{name} cannot be read: {error}")),
        }
    }
    files.sort();
    found.extend(numbering(&files.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), LAST_IN_A_ROW));
    for (name, text) in &files {
        found.extend(problems(name, text).into_iter().map(|problem| format!("{DIR}/{name}: {problem}")));
    }
    found
}

/// The migrations `base` has that were changed or removed since, each as a problem.
pub(crate) fn edited(root: &Path, base: &str) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .args(["diff", "--name-status", "--no-renames", base, "--", DIR])
        .current_dir(root)
        .output()
        .map_err(|error| format!("git diff could not run: {error}"))?;
    if !output.status.success() {
        return Err(format!("git diff {base} failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().filter_map(|line| edit(line, base)).collect())
}

/// A line of `git diff --name-status` as a problem, when it edits or removes a migration `base` has.
pub(crate) fn edit(line: &str, base: &str) -> Option<String> {
    let (status, path) = line.split_once('\t')?;
    let done = match status {
        "M" => "edited",
        "D" => "removed",
        _ => return None,
    };
    Some(format!(
        "{path} is {done}, but {base} has it: databases that ran it keep its checksum and the control plane will not \
         start against them; put the change in a new migration"
    ))
}

/// Names are `NNNN_words.sql`, each number there once: every one from 0001 to `last`, and past it those of issues and
/// pull requests, in which any may be missing.
pub(crate) fn numbering(names: &[&str], last: u32) -> Vec<String> {
    let mut problems = Vec::new();
    let mut numbers = BTreeSet::new();
    for name in names {
        let Some(number) = number(name) else {
            problems.push(format!(
                "{DIR}/{name} is not named `NNNN_words.sql` (four digits, then lower-case words joined by `_`)"
            ));
            continue;
        };
        if !numbers.insert(number) {
            problems.push(format!("{DIR}/{name}: migration {number:04} is there twice: {TAKES}"));
        } else if number == 0 || (number > last && number < FIRST_OF_AN_ISSUE) {
            problems.push(format!(
                "{DIR}/{name}: {number:04} goes on counting, and {last:04} was the last to: {TAKES}"
            ));
        }
    }
    problems.extend((1..=last).filter(|number| !numbers.contains(number)).map(|number| {
        format!("{DIR}: migration {number:04} is missing: 0001 to {last:04} are numbered in a row, one each")
    }));
    problems
}

fn number(name: &str) -> Option<u32> {
    let stem = name.strip_suffix(".sql")?;
    let (digits, words) = stem.split_once('_')?;
    let words_ok =
        !words.is_empty() && words.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    (digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit()) && words_ok)
        .then(|| digits.parse().ok())?
}

/// What is wrong with one migration: no comment first to say why, a statement past the numbers in a row that passes
/// whatever is there, or one that narrows what the release before may do while the migration says no `-- contract:`.
pub(crate) fn problems(name: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    if !text
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.trim_start().starts_with("--"))
    {
        found.push("its first line is a `--` comment that says what it is for and why".to_owned());
    }
    let statements = statements(text);
    if number(name).is_some_and(|number| number > LAST_IN_A_ROW) {
        found.extend(statements.iter().filter_map(|statement| either_way(statement)));
    }
    let contract = text
        .lines()
        .any(|line| line.trim_start().strip_prefix("-- contract:").is_some_and(|why| !why.trim().is_empty()));
    if contract || BEFORE_THE_LINT.iter().any(|(known, _)| *known == name) {
        return found;
    }
    let made = Made::from(&statements);
    for statement in &statements {
        if let Some(why) = narrows(statement, &made) {
            found.push(format!("`{}` {why}: {AT}", shown(statement)));
        }
    }
    found
}

fn shown(statement: &str) -> String {
    statement.chars().take(90).collect()
}

/// What is wrong with a statement that passes whether or not what it names is there.
fn either_way(statement: &str) -> Option<String> {
    let words: Vec<&str> =
        statement.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|word| !word.is_empty()).collect();
    let line = format!(" {} ", words.join(" "));
    let said = EITHER_WAY.iter().find(|said| line.contains(&format!(" {said} ")))?;
    Some(format!(
        "`{}` says `{said}`: a live database runs migrations in the order they were merged and an empty one in the order \
         of their numbers, so a statement that passes whatever is there can leave the two with other schemas and fail no \
         test. Say it without, so that it fails where they differ (decision 0112)",
        shown(statement)
    ))
}

/// The statements of a migration, comments taken out, each on one line in upper case.
fn statements(text: &str) -> Vec<String> {
    strip_sql_comments(text)
        .split(';')
        .map(|statement| statement.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase())
        .filter(|statement| !statement.is_empty())
        .collect()
}

/// What a migration makes for itself: tables it creates, columns it adds, and constraints it drops (to add again).
#[derive(Default)]
struct Made {
    tables: BTreeSet<String>,
    columns: BTreeSet<String>,
    dropped_constraints: BTreeSet<String>,
}

impl Made {
    fn from(statements: &[String]) -> Self {
        let mut made = Self::default();
        for statement in statements {
            if let Some(table) = after(statement, "CREATE TABLE ") {
                made.tables.insert(table);
            }
            made.columns.extend(all_after(statement, "ADD COLUMN "));
            made.dropped_constraints.extend(all_after(statement, "DROP CONSTRAINT "));
        }
        made
    }
}

/// Why a statement narrows what the release before may do, if it does.
fn narrows(statement: &str, made: &Made) -> Option<&'static str> {
    const DROPS: [&str; 5] =
        ["DROP TABLE ", "DROP VIEW ", "DROP MATERIALIZED VIEW ", "DROP TYPE ", "DROP SCHEMA "];
    if DROPS.iter().any(|drop| statement.starts_with(drop)) {
        return Some("drops what the release before reads");
    }
    if statement.contains(" DROP COLUMN ") {
        return Some("drops a column the release before reads");
    }
    if statement.contains(" RENAME ") {
        return Some("renames what the release before names");
    }
    if statement.contains(" SET DATA TYPE ")
        || (statement.contains(" ALTER COLUMN ") && statement.contains(" TYPE "))
    {
        return Some("changes a column's type under the release before");
    }
    if statement.contains(" SET NOT NULL") {
        return Some("makes a column required that the release before may leave empty");
    }
    if statement.starts_with("TRUNCATE ") {
        return Some("empties a table the release before reads");
    }
    if clauses(statement, "ADD COLUMN ")
        .any(|clause| clause.contains(" NOT NULL") && !clause.contains(" DEFAULT "))
    {
        return Some("adds a required column with no default, which the release before's inserts leave out");
    }
    let adds_columns = statement.contains(" ADD COLUMN ");
    if !adds_columns
        && all_after(statement, "ADD CONSTRAINT ").iter().any(|name| !made.dropped_constraints.contains(name))
    {
        return Some("adds a constraint that the release before's writes may break");
    }
    if statement.starts_with("CREATE UNIQUE INDEX ") {
        let table = after(statement, " ON ")?;
        let columns = statement.split_once(" ON ")?.1.split_once('(')?.1.split_once(')')?.0.to_owned();
        let all_new = columns.split(',').all(|column| made.columns.contains(column.trim()));
        if !made.tables.contains(&table) && !all_new {
            return Some("makes rows unique that the release before may write twice");
        }
    }
    None
}

/// The name after `word`, skipping `IF NOT EXISTS` and `IF EXISTS`.
fn after(statement: &str, word: &str) -> Option<String> {
    let rest = statement.split_once(word)?.1;
    let rest =
        rest.strip_prefix("IF NOT EXISTS ").or_else(|| rest.strip_prefix("IF EXISTS ")).unwrap_or(rest);
    let name: String =
        rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.').collect();
    (!name.is_empty()).then_some(name)
}

fn all_after(statement: &str, word: &str) -> Vec<String> {
    statement.match_indices(word).filter_map(|(at, _)| after(statement.get(at..)?, word)).collect()
}

/// Each `word` clause of a statement, up to the next comma outside brackets.
fn clauses<'a>(statement: &'a str, word: &'a str) -> impl Iterator<Item = String> + 'a {
    statement.match_indices(word).map(move |(at, _)| {
        let mut depth = 0_i32;
        statement
            .get(at..)
            .unwrap_or("")
            .chars()
            .take_while(|c| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    ',' if depth == 0 => return false,
                    _ => {}
                }
                true
            })
            .collect::<String>()
            + " "
    })
}

#[cfg(test)]
#[path = "migrations_tests.rs"]
mod tests;
