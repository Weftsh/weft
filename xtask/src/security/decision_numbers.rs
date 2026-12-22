//! Each decision has a number of its own, and each decision the repository cites is there. Two that share one leave
//! every "decision 0216" naming either, so a rule can be read as the wrong one. (0194 and 0216 were each taken twice in
//! December 2026, by pull requests open at once.)

use std::collections::BTreeMap;
use std::path::Path;

const FOLDER: &str = "docs/decisions/";
/// The files that cite decisions: words people read, and code.
const READ: [&str; 12] =
    [".rs", ".md", ".ts", ".tsx", ".mjs", ".astro", ".css", ".sh", ".yml", ".toml", ".tla", ".feature"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let read = |file: &String| (file.clone(), std::fs::read_to_string(root.join(file)).unwrap_or_default());
    let texts: Vec<_> =
        files.iter().filter(|file| READ.iter().any(|end| file.ends_with(end))).map(read).collect();
    problems(&texts)
}

fn problems(texts: &[(String, String)]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut taken: BTreeMap<&str, &str> = BTreeMap::new();
    for (file, text) in texts {
        let Some(name) = file.strip_prefix(FOLDER) else { continue };
        let Some(number) = number_of(name) else {
            problems.push(format!("{file}: name it by its number, four digits, a dash and its title"));
            continue;
        };
        if let Some(other) = taken.insert(number, name) {
            problems.push(format!(
                "{file}: {number} is {other}'s already: give the later of the two the next number free, and change \
                 what cites it"
            ));
        }
        if !text.starts_with(&format!("# {number}")) {
            problems.push(format!("{file}: its first line does not open with `# {number}`"));
        }
    }
    for (file, text) in texts {
        let missing = cited(text).into_iter().filter(|(_, number)| !taken.contains_key(number.as_str()));
        problems.extend(missing.map(|(line, number)| {
            format!("{file}:{line}: cites decision {number}, which {FOLDER} does not have")
        }));
    }
    problems
}

/// The number a decision's file is named by.
fn number_of(name: &str) -> Option<&str> {
    let (number, title) = name.strip_suffix(".md")?.split_once('-')?;
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (is_number(number) && !title.is_empty() && title.chars().all(plain)).then_some(number)
}

fn is_number(word: &str) -> bool {
    word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit())
}

/// Each number `text` cites, with its line: the one after "decision", or those after "decisions" up to the first word
/// that is no part of a list, as in "decisions 0077, 0078 and 0204".
fn cited(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut listing = false;
    for (at, line) in text.lines().enumerate() {
        for word in line.split_whitespace() {
            let plain = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if matches!(plain, "decision" | "decisions" | "Decision" | "Decisions") {
                listing = true;
            } else if listing && is_number(plain) {
                found.push((at + 1, plain.to_owned()));
                listing = !word.ends_with([')', '.', ':', ';']);
            } else if !matches!(plain, "" | "and" | "or") {
                listing = false;
            }
        }
    }
    found
}

#[cfg(test)]
#[path = "decision_numbers_tests.rs"]
mod tests;
