//! The migration lint (decision 0112): the control plane's migrations expand, then contract. A release's migration
//! leaves everything the release before it reads and writes as it was, because both run against one database while
//! a rollout is under way; what the old release needed goes in a later migration that says, in a `-- contract:`
//! comment, which release stopped needing it. And a migration `main` already has is never edited or removed:
//! every database that ran it keeps its checksum, and sqlx refuses to start against one whose file changed.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Where the control plane's migrations are.
pub(crate) const DIR: &str = "crates/adapters/postgres/migrations";

/// The list the control plane applies them by.
const LIST: &str = "crates/adapters/postgres/src/migrate.rs";

/// Migrations written before this lint that it would refuse, each with why it was safe. They are in databases
/// already, so they are never edited to say so themselves.
const BEFORE_THE_LINT: &[(&str, &str)] = &[(
    "0022_teams.sql",
    "project names were already unique: every release before it refused a second project of the same name",
)];

const AT: &str = "migrations expand, then contract: keep what the release before reads and writes, and change it in a \
                  later migration that says `-- contract: <the release that stopped needing it>`";

/// What is wrong with the migrations in `DIR`: their names and numbers, how `LIST` lists them, a first line that says
/// why, and any statement that narrows what the release before may do, outside a contract migration.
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
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    found.extend(numbering(&names));
    match std::fs::read_to_string(root.join(LIST)) {
        Ok(list) => found.extend(listing(&list, &names)),
        Err(error) => found.push(format!("{LIST} cannot be read: {error}")),
    }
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

/// Names are `NNNN_words.sql`, numbered from 0001 with none missing and none twice.
pub(crate) fn numbering(names: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut numbers = Vec::new();
    for name in names {
        match number(name) {
            Some(number) => numbers.push(number),
            None => problems.push(format!(
                "{DIR}/{name} is not named `NNNN_words.sql` (four digits, then lower-case words joined by `_`)"
            )),
        }
    }
    numbers.sort_unstable();
    for (at, number) in numbers.iter().enumerate() {
        let expected = u32::try_from(at).unwrap_or(u32::MAX).saturating_add(1);
        if *number != expected {
            problems.push(format!(
                "{DIR}: migration {expected:04} is {}: number them in order, from 0001, one each",
                if *number < expected { "there twice" } else { "missing" }
            ));
            break;
        }
    }
    problems
}

/// `LIST` has each of `names`, in order, under its file's own number and words: `(90, "words", include_str!(".."))`.
/// A migration is applied when its number is past the highest applied so far, so one listed as 114 and named 0090
/// would keep every migration from 90 to 113 from ever running.
pub(crate) fn listing(list: &str, names: &[&str]) -> Vec<String> {
    let code: String = list.lines().map(|line| line.split("//").next().unwrap_or("")).collect();
    let code: String = code.split_whitespace().collect();
    let mut found = Vec::new();
    let mut listed = Vec::new();
    let mut before = "";
    for part in code.split("include_str!(\"../migrations/") {
        // What follows the last entry's `include_str!(`: its file, then the start of the next entry.
        if let Some((file, next)) = part.split_once('"').filter(|_| !before.is_empty()) {
            let entry = before.rsplit_once('(').map_or(before, |(_, entry)| entry);
            let (number, words) = entry.split_once(',').unwrap_or((entry, ""));
            let words = words.trim_matches([',', '"']);
            if format!("{number:0>4}_{words}.sql") != file {
                found.push(format!(
                    "{LIST} lists {file} as {number}, \"{words}\": give it its file's own number and words, or \
                     the migrations between are never applied"
                ));
            }
            listed.push(file.to_owned());
            before = next;
        } else {
            before = part;
        }
    }
    if listed != names {
        let missing = names.iter().find(|name| !listed.iter().any(|file| file == *name));
        found.push(match missing {
            Some(name) => format!("{LIST} does not list {name}, so it is never applied"),
            None => format!("{LIST} does not list the migrations in order, each once"),
        });
    }
    found
}

fn number(name: &str) -> Option<u32> {
    let stem = name.strip_suffix(".sql")?;
    let (digits, words) = stem.split_once('_')?;
    let words_ok =
        !words.is_empty() && words.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    (digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit()) && words_ok)
        .then(|| digits.parse().ok())?
}

/// What is wrong with one migration: no comment first to say why, or a statement that narrows what the release
/// before may do while the migration says no `-- contract:`.
pub(crate) fn problems(name: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    if !text
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.trim_start().starts_with("--"))
    {
        found.push("its first line is a `--` comment that says what it is for and why".to_owned());
    }
    let contract = text
        .lines()
        .any(|line| line.trim_start().strip_prefix("-- contract:").is_some_and(|why| !why.trim().is_empty()));
    if contract || BEFORE_THE_LINT.iter().any(|(known, _)| *known == name) {
        return found;
    }
    let statements = statements(text);
    let made = Made::from(&statements);
    for statement in &statements {
        if let Some(why) = narrows(statement, &made) {
            let shown: String = statement.chars().take(90).collect();
            found.push(format!("`{shown}` {why}: {AT}"));
        }
    }
    found
}

/// The statements of a migration, comments taken out, each on one line in upper case.
fn statements(text: &str) -> Vec<String> {
    let bare: String =
        text.lines().map(|line| line.split("--").next().unwrap_or("")).collect::<Vec<_>>().join(" ");
    bare.split(';')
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
