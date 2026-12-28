//! What `docs/threat-model.md` names is there: each test that tries an attack, each scenario, each file, and what a
//! file is said to have. The document says what holds each threat; a test renamed or removed under it would leave it
//! promising what nobody tries. (A fix in the review of December 2026 replaced a test the document went on naming, and
//! #1806 moved three limits away from the files it placed them in.)

use std::collections::BTreeSet;
use std::path::Path;

const DOCUMENT: &str = "docs/threat-model.md";
/// The kinds of file the document names: a word ending in one of these is a path.
const PATHS: [&str; 10] = [".rs", ".feature", ".ts", ".tsx", ".sh", ".yml", ".mjs", ".toml", ".json", ".tla"];
/// The table column that names tests, counted from the text before the first bar.
const TESTS: usize = 3;
const BEFORE_A_SCENARIO: &str = ".feature`, \"";
/// Between a name in the code and the file that has it.
const PLACED_IN: &str = "` in `";

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let Ok(document) = std::fs::read_to_string(root.join(DOCUMENT)) else {
        return vec![format!("{DOCUMENT} cannot be read")];
    };
    let read = |file: &String| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    let mut tests = BTreeSet::new();
    let mut scenarios = Vec::new();
    for file in files {
        if file.ends_with(".rs") {
            tests.extend(functions(&read(file)));
        } else if file.ends_with(".feature") {
            scenarios.push((file.clone(), read(file)));
        }
    }
    problems(&document, files, &tests, &scenarios, read)
}

fn problems(
    document: &str,
    files: &[String],
    tests: &BTreeSet<String>,
    scenarios: &[(String, String)],
    read: impl Fn(&String) -> String,
) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, line) in document.lines().enumerate() {
        let mut say = |what: String| problems.push(format!("{DOCUMENT}:{}: {what}", at + 1));
        for path in quoted(line).filter(|word| is_path(word)) {
            if !files.iter().any(|file| names(file, path)) {
                say(format!("names `{path}`, which is not in the repository"));
            }
        }
        for (feature, scenario) in scenarios_named(line) {
            let mut said = scenarios.iter().filter(|(file, _)| names(file, feature));
            if !said.any(|(_, text)| text.contains(scenario)) {
                say(format!("names the scenario \"{scenario}\", which {feature} does not have"));
            }
        }
        for (name, path) in names_placed(line) {
            let mut placed = files.iter().filter(|file| names(file, path)).peekable();
            if placed.peek().is_some() && !placed.any(|file| has(&read(file), name)) {
                say(format!(
                    "names `{name}` in {path}, which does not have it: name what holds the threat now"
                ));
            }
        }
        let column = line.split(" | ").nth(TESTS - 1).filter(|_| line.starts_with("| "));
        for test in column.into_iter().flat_map(quoted).filter(|word| is_function(word)) {
            if !tests.contains(test) {
                say(format!("names the test `{test}`, which no file has: name the one that tries it now"));
            }
        }
    }
    problems
}

/// Whether `file` is what `path` names: the whole path, or its end from a folder on.
fn names(file: &str, path: &str) -> bool {
    file.strip_suffix(path).is_some_and(|before| before.is_empty() || before.ends_with('/'))
}

fn quoted(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2)
}

fn is_path(word: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "./-_".contains(c);
    word.chars().all(plain) && PATHS.iter().any(|end| word.ends_with(end) && word.len() > end.len())
}

/// A test's name: words of small letters and digits joined by underscores, three of them or more.
fn is_function(word: &str) -> bool {
    word.split('_').count() > 2
        && word.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Each scenario the document names as `` `x.feature`, "Its name" ``, with its file.
fn scenarios_named(line: &str) -> impl Iterator<Item = (&str, &str)> {
    line.match_indices(BEFORE_A_SCENARIO).filter_map(move |(at, mark)| {
        let start = line.get(..at)?.rfind('`')? + 1;
        let feature = line.get(start..at + ".feature".len())?;
        Some((feature, line.get(at + mark.len()..)?.split('"').next()?))
    })
}

/// Each name in the code the document places in a file, as `` `Waits::REAL` in `waits.rs` ``, with that file.
fn names_placed(line: &str) -> impl Iterator<Item = (&str, &str)> {
    line.match_indices(PLACED_IN).filter_map(move |(at, mark)| {
        let name = line.get(..at)?.rsplit('`').next()?;
        let path = line.get(at + mark.len()..)?.split('`').next()?;
        let of_a_name = |c: char| is_of_a_word(c) || c == ':';
        (!name.is_empty() && name.chars().all(of_a_name) && is_path(path)).then_some((name, path))
    })
}

/// Whether `text` has every word of `name` (`Waits::REAL` is two), each as a whole word.
fn has(text: &str, name: &str) -> bool {
    name.split("::").all(|word| text.split(|c| !is_of_a_word(c)).any(|other| other == word))
}

fn is_of_a_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The name of every function a file of Rust has.
fn functions(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split("fn ").skip(1).map(|after| after.chars().take_while(|c| is_of_a_word(*c)).collect())
}

#[cfg(test)]
#[path = "threat_model_tests.rs"]
mod tests;
